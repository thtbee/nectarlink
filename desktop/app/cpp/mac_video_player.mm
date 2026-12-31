// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// A phone's video on macOS (#1716): AVPlayer reads the file through a resource
// loader that asks Rust for each part, plays its sound, and hands the pictures
// back as BGRA, HDR already made SDR. Rust's side is mac/video_source.rs.
//
// The player is steered on the main queue, as AVPlayer wants. Pictures and
// news come from a queue of its own, woken by a timer that rests while
// nothing plays, so copying a picture never holds up the window.

#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <Foundation/Foundation.h>
#import <QuartzCore/QuartzCore.h>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstring>

extern "C" {
// What the player does. Matches mac/video_source.rs.
enum : int32_t {
    NLVideoOpening = 0,
    NLVideoWaiting = 1,
    NLVideoPlaying = 2,
    NLVideoPaused = 3,
    NLVideoEnded = 4,
    NLVideoFailed = 5,
};

struct NLVideoNews {
    int32_t phase;
    int32_t turns;
    int32_t width;
    int32_t height;
    int64_t position_us;
    int64_t duration_us;
    bool has_sound;
};

struct NLVideoCalls {
    void *context;
    // Reads into the buffer and returns how much, less than asked for only at
    // the end, or -1. Waits as long as it takes. Any thread.
    int64_t (*read)(void *context, uint64_t offset, uint8_t *buffer, uint64_t length);
    void (*picture)(void *context, const uint8_t *bgra, uint32_t width, uint32_t height, uint64_t stride);
    void (*news)(void *context, NLVideoNews news);
    // Why it failed, for the log.
    void (*said)(void *context, const char *what);
    // Nothing is called after this.
    void (*done)(void *context);
};
}

namespace {
// The longest side of a picture: each goes through memory to the window.
constexpr double kLongestSide = 1920;
// How much of the video is kept ahead.
constexpr double kAheadSeconds = 20;
constexpr NSUInteger kPiece = 256 * 1024;
// Ticks without a change after which the timer rests.
constexpr int kRestAfter = 120;
// How long the picture of a jump is looked for, in seconds. There may be none, at the very end.
constexpr double kPictureWithin = 10;

double seconds(CMTime time)
{
    return CMTIME_IS_NUMERIC(time) ? CMTimeGetSeconds(time) : 0;
}

// Quarter turns clockwise in a track's transform.
int quarterTurns(CGAffineTransform t)
{
    const auto sign = [](CGFloat v) { return v > 0.5 ? 1 : v < -0.5 ? -1 : 0; };
    if (sign(t.b) == 1 && sign(t.c) == -1)
        return 1;
    if (sign(t.a) == -1 && sign(t.d) == -1)
        return 2;
    if (sign(t.b) == -1 && sign(t.c) == 1)
        return 3;
    return 0;
}
} // namespace

@interface NLVideo : NSObject <AVAssetResourceLoaderDelegate>
@end

@implementation NLVideo {
    NLVideoCalls _calls;
    uint64_t _size;
    // Where the player is steered, where pictures come from, and where parts
    // of the file are waited for.
    dispatch_queue_t _control, _pictures, _reads;
    dispatch_group_t _reading;
    dispatch_source_t _timer;

    AVURLAsset *_asset;
    AVPlayer *_player;
    AVPlayerItem *_item;
    AVPlayerItemVideoOutput *_output;
    id _endObserver;

    std::atomic_bool _closed, _wantsToPlay, _ended, _failed, _ready;
    // Where a jump goes, in microseconds, until it's there; -1 for none.
    std::atomic<int64_t> _jump;
    std::atomic_int _jumps;
    std::atomic<double> _loadedAhead;
    // Until when the picture of a jump is looked for; 0 once one came.
    std::atomic<double> _pictureBy;
    float _volume;
    int _turns, _width, _height;
    bool _hasSound;
    // On the pictures queue.
    bool _resting;
    bool _saidWhy;
    int _still;
    NLVideoNews _told;
    CFTimeInterval _toldAt;
}

- (instancetype)initWithCalls:(NLVideoCalls)calls size:(uint64_t)size
{
    if ((self = [super init])) {
        _calls = calls;
        _size = size;
        // AVPlayer belongs to the main thread.
        _control = dispatch_get_main_queue();
        _pictures = dispatch_queue_create("app.nectarlink.video.pictures", DISPATCH_QUEUE_SERIAL);
        _reads = dispatch_queue_create("app.nectarlink.video.reads", DISPATCH_QUEUE_CONCURRENT);
        _reading = dispatch_group_create();
        _wantsToPlay = true;
        _jump = -1;
        _told.phase = -1;
        _timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, _pictures);
        __weak NLVideo *weakSelf = self;
        dispatch_source_set_event_handler(_timer, ^{
            [weakSelf tick];
        });
        dispatch_source_set_timer(_timer, DISPATCH_TIME_NOW, NSEC_PER_SEC / 60, NSEC_PER_MSEC);
        dispatch_resume(_timer);
    }
    return self;
}

// ---- Steering, on the control queue ----

- (void)openAt:(int64_t)from volume:(float)volume
{
    _volume = volume;
    if (from > 0 && _jump < 0)
        _jump = from;
    // A scheme of ours: AVFoundation asks the delegate only for those.
    NSURL *url = [NSURL URLWithString:@"nectarlink-video://phone/video.mp4"];
    _asset = [AVURLAsset URLAssetWithURL:url options:nil];
    [_asset.resourceLoader setDelegate:self queue:_reads];
    __weak NLVideo *weakSelf = self;
    [_asset loadValuesAsynchronouslyForKeys:@[ @"tracks", @"duration", @"playable" ]
                          completionHandler:^{
                              NLVideo *me = weakSelf;
                              if (me)
                                  dispatch_async(me->_control, ^{
                                      [me loaded];
                                  });
                          }];
}

- (void)loaded
{
    if (_closed)
        return;
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    NSArray<AVAssetTrack *> *pictures = [_asset tracksWithMediaType:AVMediaTypeVideo];
    NSArray<AVAssetTrack *> *sound = [_asset tracksWithMediaType:AVMediaTypeAudio];
#pragma clang diagnostic pop
    if ([_asset statusOfValueForKey:@"tracks" error:nil] != AVKeyValueStatusLoaded || !_asset.playable
        || (pictures.count == 0 && sound.count == 0)) {
        _failed = true;
        [self wake];
        return;
    }
    // Tried again after it got shorter on the phone: from its start, not from a place it no longer has.
    const int64_t length = int64_t(seconds(_asset.duration) * 1e6);
    if (length > 0 && _jump >= length)
        _jump = -1;
    _hasSound = sound.count > 0;
    _item = [AVPlayerItem playerItemWithAsset:_asset];
    _item.preferredForwardBufferDuration = kAheadSeconds;
    if (AVAssetTrack *track = pictures.firstObject) {
        const CGSize size = track.naturalSize;
        const double scale = std::min(1.0, kLongestSide / std::max({size.width, size.height, 1.0}));
        _width = std::max(2, int(std::lround(size.width * scale / 2)) * 2);
        _height = std::max(2, int(std::lround(size.height * scale / 2)) * 2);
        _turns = quarterTurns(track.preferredTransform);
        // Naming SDR colors makes AVFoundation turn HDR into them.
        _output = [[AVPlayerItemVideoOutput alloc] initWithOutputSettings:@{
            (id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
            (id)kCVPixelBufferWidthKey : @(_width),
            (id)kCVPixelBufferHeightKey : @(_height),
            AVVideoAllowWideColorKey : @NO,
            AVVideoColorPropertiesKey : @{
                AVVideoColorPrimariesKey : AVVideoColorPrimaries_ITU_R_709_2,
                AVVideoTransferFunctionKey : AVVideoTransferFunction_ITU_R_709_2,
                AVVideoYCbCrMatrixKey : AVVideoYCbCrMatrix_ITU_R_709_2,
            },
        }];
        [_item addOutput:_output];
    }
    _player = [AVPlayer playerWithPlayerItem:_item];
    _player.actionAtItemEnd = AVPlayerActionAtItemEndPause;
    _player.volume = _volume;
    __weak NLVideo *weakSelf = self;
    _endObserver = [NSNotificationCenter.defaultCenter addObserverForName:AVPlayerItemDidPlayToEndTimeNotification
                                                                   object:_item
                                                                    queue:nil
                                                               usingBlock:^(NSNotification *) {
                                                                   NLVideo *me = weakSelf;
                                                                   if (!me)
                                                                       return;
                                                                   me->_ended = true;
                                                                   me->_wantsToPlay = false;
                                                                   [me wake];
                                                               }];
    _ready = true;
    if (_jump >= 0)
        [self jumpTo:_jump];
    if (_wantsToPlay)
        [_player play];
    [self wake];
}

- (void)setPlaying:(BOOL)playing
{
    _wantsToPlay = playing;
    if (playing)
        _ended = false;
    if (playing)
        [_player play];
    else
        [_player pause];
    [self wake];
}

- (void)jumpTo:(int64_t)to
{
    _ended = false;
    _jump = to;
    const int number = ++_jumps;
    _pictureBy = CACurrentMediaTime() + kPictureWithin;
    // Not open yet: it goes there first.
    if (!_ready)
        return;
    __weak NLVideo *weakSelf = self;
    [_player seekToTime:CMTimeMake(to, 1000000)
          toleranceBefore:kCMTimeZero
           toleranceAfter:kCMTimeZero
        completionHandler:^(BOOL) {
            // The last of several jumps says when it's there.
            NLVideo *me = weakSelf;
            if (!me || me->_jumps != number)
                return;
            me->_jump = -1;
            // Always: the picture that came meanwhile may be of the jump before.
            me->_pictureBy = CACurrentMediaTime() + kPictureWithin;
            [me wake];
        }];
    [self wake];
}

- (void)setVolume:(float)volume
{
    _volume = volume;
    _player.volume = volume;
}

// Ends it. Once this returns no picture and no news come any more; `done` is
// called when the last read of the file has ended.
- (void)close
{
    _closed = true;
    dispatch_sync(_pictures, ^{
        dispatch_source_cancel(self->_timer);
    });
    const NLVideoCalls calls = _calls;
    dispatch_group_t reading = _reading;
    dispatch_queue_t reads = _reads;
    dispatch_async(_control, ^{
        if (self->_endObserver)
            [NSNotificationCenter.defaultCenter removeObserver:self->_endObserver];
        self->_endObserver = nil;
        [self->_player pause];
        [self->_player replaceCurrentItemWithPlayerItem:nil];
        [self->_asset.resourceLoader setDelegate:nil queue:nil];
        [self->_asset cancelLoading];
        self->_output = nil;
        self->_item = nil;
        self->_player = nil;
        self->_asset = nil;
        // Behind anything the loader still put on the queue.
        dispatch_barrier_async(reads, ^{
            dispatch_group_notify(reading, reads, ^{
                calls.done(calls.context);
            });
        });
    });
}

// ---- The file, on the reads queue ----

- (BOOL)resourceLoader:(AVAssetResourceLoader *)loader
    shouldWaitForLoadingOfRequestedResource:(AVAssetResourceLoadingRequest *)request
{
    if (_closed)
        return NO;
    dispatch_group_enter(_reading);
    dispatch_async(_reads, ^{
        [self answer:request];
        dispatch_group_leave(self->_reading);
    });
    return YES;
}

- (void)answer:(AVAssetResourceLoadingRequest *)request
{
    if (AVAssetResourceLoadingContentInformationRequest *about = request.contentInformationRequest) {
        uint8_t head[12] = {};
        if (_closed || _calls.read(_calls.context, 0, head, sizeof head) < 0) {
            [self refuse:request];
            return;
        }
        const bool quickTime = memcmp(head + 4, "ftypqt  ", 8) == 0 || memcmp(head + 4, "ftyp", 4) != 0;
        about.contentType = quickTime ? AVFileTypeQuickTimeMovie : AVFileTypeMPEG4;
        about.contentLength = int64_t(_size);
        about.byteRangeAccessSupported = YES;
    }
    if (AVAssetResourceLoadingDataRequest *data = request.dataRequest) {
        const int64_t end = data.requestsAllDataToEndOfResource
            ? int64_t(_size)
            : std::min<int64_t>(data.requestedOffset + data.requestedLength, int64_t(_size));
        while (data.currentOffset < end) {
            @autoreleasepool {
                // It asks for all of the file: what's far ahead waits.
                while (!_closed && !request.isCancelled && _loadedAhead > kAheadSeconds)
                    [NSThread sleepForTimeInterval:0.1];
                if (_closed || request.isCancelled)
                    break;
                // The timer that looks how far ahead this is runs on.
                [self wake];
                const auto length = NSUInteger(std::min<int64_t>(kPiece, end - data.currentOffset));
                NSMutableData *piece = [NSMutableData dataWithLength:length];
                const int64_t read = _calls.read(
                    _calls.context, uint64_t(data.currentOffset), static_cast<uint8_t *>(piece.mutableBytes), length);
                if (read != int64_t(length)) {
                    [self refuse:request];
                    return;
                }
                if (!request.isCancelled)
                    [data respondWithData:piece];
            }
        }
    }
    if (request.isCancelled)
        return;
    if (_closed)
        [self refuse:request];
    else
        [request finishLoading];
}

- (void)refuse:(AVAssetResourceLoadingRequest *)request
{
    if (!request.isCancelled && !request.isFinished)
        [request finishLoadingWithError:[NSError errorWithDomain:NSURLErrorDomain
                                                            code:NSURLErrorNetworkConnectionLost
                                                        userInfo:nil]];
}

// ---- Pictures and news, on the pictures queue ----

// Something changed: the timer runs again if it rested.
- (void)wake
{
    __weak NLVideo *weakSelf = self;
    dispatch_async(_pictures, ^{
        NLVideo *me = weakSelf;
        if (!me || me->_closed)
            return;
        me->_still = 0;
        if (me->_resting) {
            me->_resting = false;
            dispatch_source_set_timer(me->_timer, DISPATCH_TIME_NOW, NSEC_PER_SEC / 60, NSEC_PER_MSEC);
        }
    });
}

- (void)tick
{
    if (_closed)
        return;
    @autoreleasepool {
        if (_ready)
            [self showPicture];
        [self tell];
    }
}

- (void)showPicture
{
    AVPlayerItemVideoOutput *output = _output;
    if (!output)
        return;
    const CMTime at = [output itemTimeForHostTime:CACurrentMediaTime()];
    if (![output hasNewPixelBufferForItemTime:at])
        return;
    CVPixelBufferRef picture = [output copyPixelBufferForItemTime:at itemTimeForDisplay:nil];
    if (!picture)
        return;
    _still = 0;
    _pictureBy = 0;
    if (CVPixelBufferLockBaseAddress(picture, kCVPixelBufferLock_ReadOnly) == kCVReturnSuccess) {
        const auto *rows = static_cast<const uint8_t *>(CVPixelBufferGetBaseAddress(picture));
        if (rows && CVPixelBufferGetPixelFormatType(picture) == kCVPixelFormatType_32BGRA)
            _calls.picture(_calls.context, rows, uint32_t(CVPixelBufferGetWidth(picture)),
                           uint32_t(CVPixelBufferGetHeight(picture)), CVPixelBufferGetBytesPerRow(picture));
        CVPixelBufferUnlockBaseAddress(picture, kCVPixelBufferLock_ReadOnly);
    }
    CVPixelBufferRelease(picture);
}

- (void)tell
{
    // Until it's ready, the main queue still fills these in: asked once, so all of this goes by
    // the same answer.
    const bool ready = _ready;
    AVPlayer *player = ready ? _player : nil;
    AVPlayerItem *item = ready ? _item : nil;
    const double at = ready ? seconds(player.currentTime) : 0;
    double loaded = 0;
    if (ready && _jump < 0) {
        for (NSValue *value in item.loadedTimeRanges) {
            const CMTimeRange range = value.CMTimeRangeValue;
            if (seconds(range.start) <= at + 0.5)
                loaded = std::max(loaded, seconds(CMTimeRangeGetEnd(range)) - at);
        }
    }
    _loadedAhead = loaded;

    NLVideoNews news = {};
    if (ready) {
        news.turns = _turns;
        news.width = _width;
        news.height = _height;
        news.has_sound = _hasSound;
    }
    const int64_t jump = _jump;
    news.duration_us = ready ? int64_t(seconds(item.duration) * 1e6) : 0;
    news.position_us = jump >= 0 ? jump : int64_t(at * 1e6);
    // The player's clock can run on for a moment before it says that the video ended.
    if (jump < 0 && news.duration_us > 0)
        news.position_us = std::min(news.position_us, news.duration_us);
    if (_failed || (ready && (item.status == AVPlayerItemStatusFailed || player.status == AVPlayerStatusFailed)))
        news.phase = NLVideoFailed;
    else if (!ready)
        news.phase = NLVideoOpening;
    else if (_ended)
        news.phase = NLVideoEnded;
    else if (!_wantsToPlay)
        news.phase = NLVideoPaused;
    else if (player.timeControlStatus == AVPlayerTimeControlStatusPlaying && jump < 0)
        news.phase = NLVideoPlaying;
    else
        news.phase = NLVideoWaiting;
    // A player that failed may say 0, and Try again starts at this place.
    if (news.phase == NLVideoFailed && jump < 0)
        news.position_us = _told.position_us;

    if (news.phase == NLVideoFailed && !_saidWhy) {
        _saidWhy = true;
        NSError *error = item.error ?: player.error;
        if (!error)
            [_asset statusOfValueForKey:@"tracks" error:&error];
        const char *what = error.description.UTF8String;
        _calls.said(_calls.context, what ?: "it can't be played");
    }

    const CFTimeInterval now = CACurrentMediaTime();
    const bool changed = news.phase != _told.phase || news.duration_us != _told.duration_us
        || news.width != _told.width;
    const bool moved = news.position_us != _told.position_us;
    if (changed || (moved && now - _toldAt >= 0.1)) {
        _told = news;
        _toldAt = now;
        _still = 0;
        _calls.news(_calls.context, news);
    }
    // Waiting goes on being told, so Rust can say when it takes too long.
    if (news.phase == NLVideoWaiting || news.phase == NLVideoOpening) {
        _still = 0;
        if (now - _toldAt >= 1) {
            _toldAt = now;
            _calls.news(_calls.context, news);
        }
    }
    // Nothing plays: rest until something changes. The picture of a jump comes when it's
    // decoded, and nothing says so.
    if (++_still > kRestAfter && news.phase != NLVideoPlaying && now > _pictureBy) {
        _resting = true;
        dispatch_source_set_timer(_timer, DISPATCH_TIME_FOREVER, DISPATCH_TIME_FOREVER, 0);
    }
}

- (dispatch_queue_t)controlQueue
{
    return _control;
}

@end

extern "C" {

void *nl_mac_video_open(NLVideoCalls calls, uint64_t size, int64_t from_us, float volume)
{
    @autoreleasepool {
        NLVideo *video = [[NLVideo alloc] initWithCalls:calls size:size];
        dispatch_async(video.controlQueue, ^{
            [video openAt:from_us volume:volume];
        });
        return (void *)CFBridgingRetain(video);
    }
}

void nl_mac_video_play(void *handle, bool playing)
{
    NLVideo *video = (__bridge NLVideo *)handle;
    dispatch_async(video.controlQueue, ^{
        [video setPlaying:playing];
    });
}

void nl_mac_video_seek(void *handle, int64_t to_us)
{
    NLVideo *video = (__bridge NLVideo *)handle;
    dispatch_async(video.controlQueue, ^{
        [video jumpTo:to_us];
    });
}

void nl_mac_video_volume(void *handle, float volume)
{
    NLVideo *video = (__bridge NLVideo *)handle;
    dispatch_async(video.controlQueue, ^{
        [video setVolume:volume];
    });
}

// Gives the handle up.
void nl_mac_video_close(void *handle)
{
    NLVideo *video = (NLVideo *)CFBridgingRelease(handle);
    [video close];
}

} // extern "C"
