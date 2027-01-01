// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// Plays one file with the Mac's video player and prints what it does, for the
// tests in src/mac/video_source.rs. A program of its own because AVPlayer needs
// a running main loop, which `cargo test` doesn't have.
//
//   test FILE play    from the start to the end
//   test FILE jump    pauses, jumps to half a second, plays on to the end
//   test FILE close   closed while it plays
//   test FILE past    opened at a place after its end, plays from the start

#include "../cpp/mac_video_player.mm"

#include <atomic>
#include <cstdio>
#include <fstream>
#include <iterator>
#include <mutex>
#include <string>
#include <vector>

#include <unistd.h>

namespace {
std::vector<uint8_t> file;
std::string mode;
void *player = nullptr;
std::mutex output;

// What the main loop knows of it.
int phase = -1;
int pictures = 0;
int step = 0;
std::atomic_bool closed{false};

// At once: other threads may still be at work.
[[noreturn]] void leave(int code)
{
    std::fflush(stdout);
    _exit(code);
}

int64_t readFile(void *, uint64_t offset, uint8_t *buffer, uint64_t length)
{
    if (offset >= file.size())
        return 0;
    const uint64_t count = std::min<uint64_t>(length, file.size() - offset);
    memcpy(buffer, file.data() + offset, count);
    return int64_t(count);
}

void gotPicture(void *, const uint8_t *bgra, uint32_t width, uint32_t height, uint64_t stride)
{
    // The colors in the middle of eight parts, four across and two down.
    std::string line = "picture " + std::to_string(width) + " " + std::to_string(height);
    for (double y : {0.25, 0.75}) {
        for (double x : {0.125, 0.375, 0.625, 0.875}) {
            const uint8_t *at = bgra + uint64_t(y * height) * stride + uint64_t(x * width) * 4;
            for (int channel : {2, 1, 0})
                line += " " + std::to_string(at[channel]);
        }
    }
    {
        std::lock_guard guard(output);
        std::puts(line.c_str());
    }
    if (closed) {
        std::puts("a picture after it was closed");
        leave(3);
    }
    dispatch_async(dispatch_get_main_queue(), ^{
        ++pictures;
    });
}

void next(NLVideoNews news)
{
    if (news.phase == NLVideoFailed)
        leave(4);
    if (mode == "play" || mode == "past") {
        if (news.phase == NLVideoEnded)
            leave(0);
        return;
    }
    if (mode == "close") {
        if (news.phase == NLVideoPlaying && step == 0) {
            step = 1;
            nl_mac_video_close(player);
            closed = true;
        }
        return;
    }
    switch (step) {
    case 0:
        if (news.phase == NLVideoPlaying || news.phase == NLVideoWaiting) {
            nl_mac_video_play(player, false);
            step = 1;
        }
        break;
    case 1:
        if (news.phase == NLVideoPaused) {
            pictures = 0;
            nl_mac_video_seek(player, 500000);
            step = 2;
        }
        break;
    case 3:
        if (news.phase == NLVideoEnded)
            leave(0);
        break;
    default:
        break;
    }
}

void gotNews(void *, NLVideoNews news)
{
    {
        std::lock_guard guard(output);
        std::printf("news %d %d %d %d %lld %lld %d\n", news.phase, news.turns, news.width, news.height,
                    news.position_us, news.duration_us, news.has_sound);
    }
    dispatch_async(dispatch_get_main_queue(), ^{
        phase = news.phase;
        next(news);
    });
}

void said(void *, const char *what)
{
    std::lock_guard guard(output);
    std::printf("said %s\n", what);
}

void done(void *)
{
    std::puts("done");
    leave(0);
}
} // namespace

int main(int argc, char **argv)
{
    if (argc != 3)
        return 1;
    std::setvbuf(stdout, nullptr, _IOLBF, 0);
    std::ifstream stream(argv[1], std::ios::binary);
    file.assign(std::istreambuf_iterator<char>(stream), {});
    mode = argv[2];
    const int64_t from = mode == "past" ? 60'000'000 : 0;
    player = nl_mac_video_open({nullptr, readFile, gotPicture, gotNews, said, done}, file.size(), from, 0);

    // The picture at the place it jumped to, still paused.
    dispatch_source_t look = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_main_queue());
    dispatch_source_set_event_handler(look, ^{
        if (step == 2 && pictures > 0 && phase == NLVideoPaused) {
            std::puts("jumped");
            step = 3;
            nl_mac_video_play(player, true);
        }
    });
    dispatch_source_set_timer(look, DISPATCH_TIME_NOW, 50 * NSEC_PER_MSEC, 0);
    dispatch_resume(look);
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 40 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        std::puts("too long");
        leave(2);
    });
    CFRunLoopRun();
}
