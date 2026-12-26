// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {
struct NectarlinkDecodedNv12
{
    const uint8_t* y;
    const uint8_t* uv;
    int width;
    int height;
    int stride_y;
    int stride_uv;
    bool bt601;
    bool full_range;
};

void* nectarlink_video_decoder_create(bool hevc, char* error, size_t capacity);
void nectarlink_video_decoder_destroy(void* decoder);
// After a successful switch, resume from a keyframe. False means all candidates failed.
bool nectarlink_video_decoder_next_device(void* decoder, char* error, size_t capacity);
const char* nectarlink_video_decoder_backend(const void* decoder);
int nectarlink_video_decoder_send(void* decoder, const uint8_t* bytes, size_t length,
                                 char* error, size_t capacity);
// The returned planes remain valid until receive, flush, or next_device is called again.
int nectarlink_video_decoder_receive(void* decoder, NectarlinkDecodedNv12* frame,
                                    char* error, size_t capacity);
void nectarlink_video_decoder_flush(void* decoder);

// A decoded picture of a video file: NV12, or with `wide` P010 (10 bits at the
// top of 16). `matrix` and `transfer` are H.273's numbers.
struct NectarlinkPlayedPicture
{
    const uint8_t* y;
    const uint8_t* uv;
    int width;
    int height;
    int stride_y;
    int stride_uv;
    bool wide;
    bool full_range;
    int matrix;
    int transfer;
    int64_t time_us;
};

// A decoder for a video file ("h264", "hevc" or "av1"), which may hold pictures
// back to put them in order. Destroy, next_device, backend and flush are the
// decoder functions above.
void* nectarlink_video_player_create(const char* codec, char* error, size_t capacity);
// No bytes: there are no more. Returns 0, 1 when it's full (receive first), or -1.
int nectarlink_video_player_send(void* player, const uint8_t* bytes, size_t length, int64_t time_us,
                                 char* error, size_t capacity);
// Returns 1 with a picture, 0 when it needs more, 2 at the end, or -1. The
// planes remain valid until receive, flush, or next_device is called again.
int nectarlink_video_player_receive(void* player, NectarlinkPlayedPicture* picture,
                                    char* error, size_t capacity);

void* nectarlink_video_encoder_create(bool hevc, int width, int height, int fps, int bitrate,
                                     char* error, size_t capacity);
void nectarlink_video_encoder_destroy(void* encoder);
bool nectarlink_video_encoder_next_device(void* encoder, char* error, size_t capacity);
const char* nectarlink_video_encoder_backend(const void* encoder);
// Drain available output before sending another frame. Returns zero on success, negative on failure.
int nectarlink_video_encoder_send(void* encoder, const uint8_t* nv12, size_t length, int64_t time_us,
                                  char* error, size_t capacity);
// Packet storage belongs to the encoder and remains valid until the next receive call.
int nectarlink_video_encoder_receive(void* encoder, const uint8_t** bytes, size_t* length, bool* keyframe,
                                     char* error, size_t capacity);
void nectarlink_video_encoder_request_keyframe(void* encoder);
bool nectarlink_video_encoder_set_bitrate(void* encoder, int bitrate);

void* nectarlink_video_aac_encoder_create(int sample_rate, int channels, char* error, size_t capacity);
void nectarlink_video_aac_encoder_destroy(void* encoder);
// Pass nullptr or zero frames to flush remaining samples and signal end-of-stream.
int nectarlink_video_aac_encoder_send(void* encoder, const int16_t* pcm, size_t frames,
                                      char* error, size_t capacity);
// Packet storage belongs to the encoder and remains valid until the next receive call.
int nectarlink_video_aac_encoder_receive(void* encoder, const uint8_t** bytes, size_t* length,
                                         char* error, size_t capacity);

void* nectarlink_video_aac_decoder_create(char* error, size_t capacity);
void nectarlink_video_aac_decoder_destroy(void* decoder);
// Pass nullptr or zero length to signal end-of-stream.
int nectarlink_video_aac_decoder_send(void* decoder, const uint8_t* bytes, size_t length,
                                      char* error, size_t capacity);
// Sample storage belongs to the decoder and remains valid until the next receive call.
int nectarlink_video_aac_decoder_receive(void* decoder, const int16_t** pcm, size_t* frames,
                                         int* sample_rate, int* channels, char* error, size_t capacity);
}
