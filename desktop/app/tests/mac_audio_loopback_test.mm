// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#include <cassert>
#include "../cpp/mac_audio_loopback.mm"

struct Stop {
    dispatch_semaphore_t entered = dispatch_semaphore_create(0);
    dispatch_semaphore_t release = dispatch_semaphore_create(0);
};

static void holdStop(void *ctx, int32_t, const char *)
{
    auto *stop = static_cast<Stop *>(ctx);
    dispatch_semaphore_signal(stop->entered);
    dispatch_semaphore_wait(stop->release, DISPATCH_TIME_FOREVER);
}

// Exercise the delegate without a capture session or screen recording permission.
int main()
{
    @autoreleasepool {
        if (@available(macOS 13.0, *)) {
            Stop stop;
            auto *delegate = [[NectarLinkAudioStreamDelegate alloc] init];
            delegate.stopCtx = &stop;
            delegate.audioCtx = &stop;
            delegate.onStop = holdStop;
            auto queue = dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0);
            auto done = dispatch_semaphore_create(0);
            dispatch_async(queue, ^{
                [delegate stream:nil didStopWithError:nil];
            });
            dispatch_semaphore_wait(stop.entered, DISPATCH_TIME_FOREVER);
            dispatch_async(queue, ^{
                [delegate invalidate];
                dispatch_semaphore_signal(done);
            });
            const long early = dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC));
            dispatch_semaphore_signal(stop.release);
            assert(early != 0);
            dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
            assert(!delegate.stopCtx && !delegate.audioCtx && !delegate.onStop && !delegate.onAudio);
            [delegate stream:nil didStopWithError:nil];
        }
    }
}
