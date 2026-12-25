// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//
// Sends the webcam's frames to the NectarLink camera extension.
//
// The extension runs as the system's _cmiodalassistants user, so it can't open
// a file this app writes: it has its own App Group container. CoreMediaIO is
// the way in. The extension adds a second ("sink") stream to its device, and a
// client enqueues sample buffers on it (CMIODeviceStartStream plus the buffer
// queue of the stream), which the extension then shows as the camera's picture.

#import <Accelerate/Accelerate.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreMediaIO/CMIOHardware.h>
#import <CoreVideo/CoreVideo.h>
#import <Foundation/Foundation.h>

#include <stdint.h>
#include <string.h>

#include <algorithm>
#include <cstdlib>
#include <chrono>
#include <mutex>
#include <vector>

// Results of nl_vcam_send.
enum {
    NL_VCAM_OK = 0,
    NL_VCAM_NO_DEVICE = 1,  // the camera extension isn't running
    NL_VCAM_NO_SINK = 2,    // the device has no stream to write to (an older extension)
    NL_VCAM_QUEUE = 3,      // CoreMediaIO refused the stream's buffer queue
    NL_VCAM_START = 4,      // ... or starting the stream
    NL_VCAM_BAD_FRAME = 5,
    NL_VCAM_STALLED = 6,    // the extension stopped taking frames; reconnecting
};

// Keep in step with kSinkLongEdge/kSinkShortEdge and the UUIDs in
// desktop/vcam/macos/NectarLinkCamera/CameraProvider.swift. A landscape picture
// goes out as 1920x1080 and a portrait one as 1080x1920, so the camera can
// show either full-frame.
static const int32_t kSinkLongEdge = 1920;
static const int32_t kSinkShortEdge = 1080;
static const Pixel_8888 kSlate = {0x18, 0x13, 0x12, 0xFF}; // #121318 as BGRA, the extension's idle slate
static NSString *const kDeviceUID = @"8E6C3B74-5D4A-4B9E-9A12-7C8F1E2D3A40";
static NSString *const kDeviceName = @"NectarLink Webcam";

using Clock = std::chrono::steady_clock;

static std::mutex g_mutex;
static CMIODeviceID g_device = 0;
static CMIOStreamID g_sink = 0;
static CMSimpleQueueRef g_queue = NULL;
// Index 0: landscape, 1: portrait.
static CVPixelBufferPoolRef g_pool[2] = {NULL, NULL};
static CMVideoFormatDescriptionRef g_format[2] = {NULL, NULL};
static bool g_started = false;
static int g_last_error = NL_VCAM_OK;
// The epoch, not min(): now - min() overflows. Uptime is always beyond the retry gap.
static Clock::time_point g_last_attempt{};
static Clock::time_point g_full_since = Clock::time_point::min();

static bool get_ids(CMIOObjectID object, CMIOObjectPropertySelector selector, std::vector<CMIOObjectID> &out) {
    CMIOObjectPropertyAddress address = {selector, kCMIOObjectPropertyScopeGlobal, kCMIOObjectPropertyElementMain};
    UInt32 size = 0;
    if (CMIOObjectGetPropertyDataSize(object, &address, 0, NULL, &size) != kCMIOHardwareNoError) {
        return false;
    }
    out.resize(size / sizeof(CMIOObjectID));
    UInt32 used = 0;
    if (size == 0) {
        return true;
    }
    if (CMIOObjectGetPropertyData(object, &address, 0, NULL, size, &used, out.data()) != kCMIOHardwareNoError) {
        return false;
    }
    out.resize(used / sizeof(CMIOObjectID));
    return true;
}

static NSString *get_string(CMIOObjectID object, CMIOObjectPropertySelector selector) {
    CMIOObjectPropertyAddress address = {selector, kCMIOObjectPropertyScopeGlobal, kCMIOObjectPropertyElementMain};
    CFStringRef value = NULL;
    UInt32 used = 0;
    if (CMIOObjectGetPropertyData(object, &address, 0, NULL, sizeof(value), &used, &value) != kCMIOHardwareNoError ||
        value == NULL) {
        return nil;
    }
    return CFBridgingRelease(value);
}

static bool find_device(CMIODeviceID *device) {
    std::vector<CMIOObjectID> devices;
    if (!get_ids(kCMIOObjectSystemObject, kCMIOHardwarePropertyDevices, devices)) {
        return false;
    }
    for (CMIOObjectID candidate : devices) {
        NSString *uid = get_string(candidate, kCMIODevicePropertyDeviceUID);
        NSString *name = get_string(candidate, kCMIOObjectPropertyName);
        if ((uid != nil && [uid caseInsensitiveCompare:kDeviceUID] == NSOrderedSame) ||
            (name != nil && [name isEqualToString:kDeviceName])) {
            *device = candidate;
            return true;
        }
    }
    return false;
}

// The stream the extension reads from. CoreMediaIO calls the stream a camera
// captures from (the one apps open) direction 1; the sink is the one with 0.
static bool find_sink(CMIODeviceID device, CMIOStreamID *sink) {
    std::vector<CMIOObjectID> streams;
    if (!get_ids(device, kCMIODevicePropertyStreams, streams)) {
        return false;
    }
    for (CMIOObjectID stream : streams) {
        CMIOObjectPropertyAddress address = {kCMIOStreamPropertyDirection, kCMIOObjectPropertyScopeGlobal,
                                             kCMIOObjectPropertyElementMain};
        UInt32 direction = 0;
        UInt32 used = 0;
        if (CMIOObjectGetPropertyData(stream, &address, 0, NULL, sizeof(direction), &used, &direction) ==
                kCMIOHardwareNoError &&
            direction == 0) {
            *sink = stream;
            return true;
        }
    }
    // The extension lists its camera stream first and the sink second.
    if (streams.size() == 2) {
        *sink = streams[1];
        return true;
    }
    return false;
}

// What stable_content has settled on, for the frame size it was looking at.
struct Content {
    uint32_t x, y, w, h;
    bool operator==(const Content &o) const { return x == o.x && y == o.y && w == o.w && h == o.h; }
};

static Content g_content = {0, 0, 0, 0};
static Content g_candidate = {0, 0, 0, 0};
static uint32_t g_candidate_frames = 0;
static uint32_t g_content_for_w = 0, g_content_for_h = 0;

static void teardown_locked() {
    if (g_started) {
        CMIODeviceStopStream(g_device, g_sink);
        g_started = false;
    }
    if (g_queue != NULL) {
        CFRelease(g_queue);
        g_queue = NULL;
    }
    for (int i = 0; i < 2; i++) {
        if (g_pool[i] != NULL) {
            CVPixelBufferPoolRelease(g_pool[i]);
            g_pool[i] = NULL;
        }
        if (g_format[i] != NULL) {
            CFRelease(g_format[i]);
            g_format[i] = NULL;
        }
    }
    g_device = 0;
    g_sink = 0;
    g_full_since = Clock::time_point::min();
    // A new stream starts from the whole frame, not the last one's crop.
    g_content_for_w = 0;
    g_content_for_h = 0;
}

static void queue_altered(CMIOStreamID, void *, void *) {}

static int connect_unpooled_locked() {
    if (!find_device(&g_device)) {
        return NL_VCAM_NO_DEVICE;
    }
    if (!find_sink(g_device, &g_sink)) {
        return NL_VCAM_NO_SINK;
    }
    if (CMIOStreamCopyBufferQueue(g_sink, queue_altered, NULL, &g_queue) != kCMIOHardwareNoError || g_queue == NULL) {
        g_queue = NULL;
        return NL_VCAM_QUEUE;
    }
    for (int portrait = 0; portrait < 2; portrait++) {
        NSDictionary *attrs = @{
            (id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
            (id)kCVPixelBufferWidthKey : @(portrait ? kSinkShortEdge : kSinkLongEdge),
            (id)kCVPixelBufferHeightKey : @(portrait ? kSinkLongEdge : kSinkShortEdge),
            (id)kCVPixelBufferIOSurfacePropertiesKey : @{},
        };
        if (CVPixelBufferPoolCreate(kCFAllocatorDefault, NULL, (__bridge CFDictionaryRef)attrs, &g_pool[portrait]) !=
            kCVReturnSuccess) {
            return NL_VCAM_QUEUE;
        }
    }
    if (CMIODeviceStartStream(g_device, g_sink) != kCMIOHardwareNoError) {
        return NL_VCAM_START;
    }
    g_started = true;
    return NL_VCAM_OK;
}

// Runs on the caller's thread, which is a Rust one with no autorelease pool.
static int connect_locked() {
    @autoreleasepool {
        return connect_unpooled_locked();
    }
}

// Aspect-fits the BGRX picture (src_w x src_h pixels of a frame whose rows are
// src_stride bytes apart) into dst_w x dst_h, smoothly, the bars in the idle slate.
static void fit_frame(const uint8_t *src, size_t src_stride, uint32_t src_w, uint32_t src_h, bool mirror,
                      uint8_t *dst, size_t dst_stride, int dst_w, int dst_h) {
    const double scale = std::min((double)dst_w / src_w, (double)dst_h / src_h);
    const int fit_w = std::max(1, std::min(dst_w, (int)(src_w * scale)));
    const int fit_h = std::max(1, std::min(dst_h, (int)(src_h * scale)));
    const int off_x = (dst_w - fit_w) / 2;
    const int off_y = (dst_h - fit_h) / 2;

    const vImage_Buffer whole = {dst, (vImagePixelCount)dst_h, (vImagePixelCount)dst_w, dst_stride};
    if (fit_w < dst_w || fit_h < dst_h) {
        vImageBufferFill_ARGB8888(&whole, kSlate, kvImageNoFlags);
    }
    const vImage_Buffer from = {(void *)src, (vImagePixelCount)src_h, (vImagePixelCount)src_w, src_stride};
    const vImage_Buffer to = {dst + (size_t)off_y * dst_stride + (size_t)off_x * 4, (vImagePixelCount)fit_h,
                              (vImagePixelCount)fit_w, dst_stride};
    // "ARGB" is any four 8-bit channels: here B, G, R, X.
    if (vImageScale_ARGB8888(&from, &to, NULL, kvImageNoFlags) != kvImageNoError) {
        vImageBufferFill_ARGB8888(&whole, kSlate, kvImageNoFlags);
        return;
    }
    for (int y = 0; y < fit_h; y++) {
        uint32_t *row = (uint32_t *)((uint8_t *)to.data + (size_t)y * dst_stride);
        for (int x = 0; x < fit_w; x++) {
            row[x] |= 0xFF000000u;
        }
        if (mirror) {
            std::reverse(row, row + fit_w);
        }
    }
}

// The phone encodes a fixed landscape canvas and letterboxes a portrait
// picture inside it (GlSurfacePipe clears the canvas to a flat dark colour,
// about RGB 18,19,23), so the bars arrive as part of the video. This finds the
// picture between them so the camera can show it alone.
static inline int channel(uint32_t px, int shift) {
    return (int)((px >> shift) & 0xFF);
}

// Whether a pixel is the bar colour `ref`: close to it, and dark. Encoding
// noise moves a flat colour by a few levels; a real scene moves it more.
static inline bool is_bar(uint32_t px, uint32_t ref) {
    for (int shift = 0; shift <= 16; shift += 8) {
        const int v = channel(px, shift);
        if (v > 64 || std::abs(v - channel(ref, shift)) > 6) {
            return false;
        }
    }
    return true;
}

static bool column_is_bar(const uint8_t *src, size_t stride, uint32_t h, uint32_t x, uint32_t ref) {
    const uint32_t step = std::max<uint32_t>(1, h / 64);
    for (uint32_t y = 0; y < h; y += step) {
        if (!is_bar(*(const uint32_t *)(src + (size_t)y * stride + (size_t)x * 4), ref)) {
            return false;
        }
    }
    return is_bar(*(const uint32_t *)(src + (size_t)(h - 1) * stride + (size_t)x * 4), ref);
}

static bool row_is_bar(const uint8_t *src, size_t stride, uint32_t w, uint32_t y, uint32_t ref) {
    const uint32_t step = std::max<uint32_t>(1, w / 64);
    const uint32_t *row = (const uint32_t *)(src + (size_t)y * stride);
    for (uint32_t x = 0; x < w; x += step) {
        if (!is_bar(row[x], ref)) {
            return false;
        }
    }
    return is_bar(row[w - 1], ref);
}

// The picture inside flat dark bars on both sides (or both top and bottom),
// or the whole frame when there aren't any such bars.
static Content detect_content(const uint8_t *src, size_t stride, uint32_t w, uint32_t h) {
    Content whole = {0, 0, w, h};
    if (w < 64 || h < 64) {
        return whole;
    }
    // Each bar is the colour of the frame's edge pixel there.
    const uint32_t left_ref = *(const uint32_t *)(src + (size_t)(h / 2) * stride);
    const uint32_t right_ref = *(const uint32_t *)(src + (size_t)(h / 2) * stride + (size_t)(w - 1) * 4);
    const uint32_t top_ref = *(const uint32_t *)(src + (size_t)(w / 2) * 4);
    const uint32_t bottom_ref = *(const uint32_t *)(src + (size_t)(h - 1) * stride + (size_t)(w / 2) * 4);
    uint32_t left = 0, right = 0, top = 0, bottom = 0;
    while (left < w / 2 && column_is_bar(src, stride, h, left, left_ref)) left++;
    while (right < w / 2 && column_is_bar(src, stride, h, w - 1 - right, right_ref)) right++;
    while (top < h / 2 && row_is_bar(src, stride, w, top, top_ref)) top++;
    while (bottom < h / 2 && row_is_bar(src, stride, w, h - 1 - bottom, bottom_ref)) bottom++;

    // A bar this thin is a dark edge of the scene, not a letterbox.
    const uint32_t min_x = w / 25, min_y = h / 25;
    Content c = whole;
    // Skip the few pixels next to the bars where the encoder smears.
    const uint32_t inset = 4;
    if (left >= min_x && right >= min_x) {
        c.x = left + inset;
        c.w = w - left - right - 2 * inset;
    }
    if (top >= min_y && bottom >= min_y) {
        c.y = top + inset;
        c.h = h - top - bottom - 2 * inset;
    }
    if (c.w < w / 4 || c.h < h / 4 || c.w > w || c.h > h) {
        return whole;
    }
    return c;
}

// The picture to show: the detected one once it has held for half a second, so
// a dark moment in the scene doesn't flicker the crop.
static Content stable_content(const uint8_t *src, size_t stride, uint32_t w, uint32_t h) {
    if (g_content_for_w != w || g_content_for_h != h) {
        g_content_for_w = w;
        g_content_for_h = h;
        g_content = {0, 0, w, h};
        g_candidate = g_content;
        g_candidate_frames = 0;
    }
    const Content seen = detect_content(src, stride, w, h);
    if (seen == g_candidate) {
        if (g_candidate_frames < 1000000) g_candidate_frames++;
    } else {
        g_candidate = seen;
        g_candidate_frames = 1;
    }
    if (g_candidate_frames >= 15) {
        g_content = g_candidate;
    }
    return g_content;
}

extern "C" {

// Pushes one BGRX frame (width * height * 4 bytes, tightly packed) to the
// camera extension, connecting to it first when needed. The picture_* box is
// where the phone put the picture between its letterbox bars (zero size when it
// didn't say). Without one, the bars are looked for in the frame only when
// find_bars is set (the phone's camera, from a phone that doesn't send the box);
// any other picture goes out whole. Returns an NL_VCAM_* code; a failed
// connection is retried at most every two seconds.
int nl_vcam_send(const uint8_t *bgrx, uint32_t width, uint32_t height, bool mirror, bool find_bars,
                 uint32_t picture_x, uint32_t picture_y, uint32_t picture_width, uint32_t picture_height) {
    if (bgrx == NULL || width == 0 || height == 0) {
        return NL_VCAM_BAD_FRAME;
    }
    std::lock_guard<std::mutex> lock(g_mutex);
    const Clock::time_point now = Clock::now();

    if (g_queue == NULL) {
        if (now - g_last_attempt < std::chrono::seconds(2)) {
            return g_last_error;
        }
        g_last_attempt = now;
        g_last_error = connect_locked();
        if (g_last_error != NL_VCAM_OK) {
            teardown_locked();
            return g_last_error;
        }
    }

    const size_t src_stride = (size_t)width * 4;
    Content content;
    if (picture_width > 0 && picture_height > 0 && (uint64_t)picture_x + picture_width <= width &&
        (uint64_t)picture_y + picture_height <= height) {
        content = {picture_x, picture_y, picture_width, picture_height};
    } else if (find_bars) {
        content = stable_content(bgrx, src_stride, width, height);
    } else {
        content = {0, 0, width, height};
    }
    const int portrait = content.h > content.w ? 1 : 0;
    const int out_w = portrait ? kSinkShortEdge : kSinkLongEdge;
    const int out_h = portrait ? kSinkLongEdge : kSinkShortEdge;
    // A picture a few percent off the output's shape (the crop's inset, a
    // 9:19 phone) is trimmed to it instead of leaving slivers of bars.
    const double target = (double)out_w / out_h, shape = (double)content.w / content.h;
    if (shape < target && target / shape <= 1.03) {
        const uint32_t h = (uint32_t)(content.w / target);
        content.y += (content.h - h) / 2;
        content.h = h;
    } else if (shape > target && shape / target <= 1.03) {
        const uint32_t w = (uint32_t)(content.h * target);
        content.x += (content.w - w) / 2;
        content.w = w;
    }
    CVPixelBufferRef pixels = NULL;
    if (CVPixelBufferPoolCreatePixelBuffer(kCFAllocatorDefault, g_pool[portrait], &pixels) != kCVReturnSuccess) {
        return NL_VCAM_OK; // out of buffers: drop this frame
    }
    if (CVPixelBufferLockBaseAddress(pixels, 0) != kCVReturnSuccess) {
        CVPixelBufferRelease(pixels);
        return NL_VCAM_OK; // drop this frame
    }
    uint8_t *dst = (uint8_t *)CVPixelBufferGetBaseAddress(pixels);
    if (dst == NULL) {
        CVPixelBufferUnlockBaseAddress(pixels, 0);
        CVPixelBufferRelease(pixels);
        return NL_VCAM_OK;
    }
    fit_frame(bgrx + (size_t)content.y * src_stride + (size_t)content.x * 4, src_stride, content.w, content.h, mirror,
              dst, CVPixelBufferGetBytesPerRow(pixels), out_w, out_h);
    CVPixelBufferUnlockBaseAddress(pixels, 0);

    if (g_format[portrait] == NULL &&
        CMVideoFormatDescriptionCreateForImageBuffer(kCFAllocatorDefault, pixels, &g_format[portrait]) != noErr) {
        CVPixelBufferRelease(pixels);
        return NL_VCAM_QUEUE;
    }
    CMSampleTimingInfo timing = {CMTimeMake(1, 30), CMClockGetTime(CMClockGetHostTimeClock()), kCMTimeInvalid};
    CMSampleBufferRef sample = NULL;
    OSStatus made = CMSampleBufferCreateReadyWithImageBuffer(kCFAllocatorDefault, pixels, g_format[portrait], &timing, &sample);
    CVPixelBufferRelease(pixels);
    if (made != noErr || sample == NULL) {
        return NL_VCAM_QUEUE;
    }

    // The queue owns the sample once it takes it.
    if (CMSimpleQueueEnqueue(g_queue, sample) == noErr) {
        g_full_since = Clock::time_point::min();
        return NL_VCAM_OK;
    }
    CFRelease(sample);
    if (g_full_since == Clock::time_point::min()) {
        g_full_since = now;
    } else if (now - g_full_since > std::chrono::seconds(3)) {
        // Nobody is taking frames: the extension was restarted or replaced.
        teardown_locked();
        g_last_attempt = Clock::time_point{};
        return NL_VCAM_STALLED;
    }
    return NL_VCAM_OK; // full for now: drop this frame
}

// Stops sending: the extension goes back to its idle slate.
void nl_vcam_stop() {
    std::lock_guard<std::mutex> lock(g_mutex);
    teardown_locked();
    g_last_attempt = Clock::time_point{};
}

} // extern "C"
