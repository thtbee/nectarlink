// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// The numbers behind NECTARLINK_FRAME_LOG (app_helpers.cpp): frame intervals
// in milliseconds, kept and summed up without Qt so a plain test can check them.
// (std::min) and (std::max) stay clear of windows.h's macros.
#pragma once

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <vector>

namespace nl::frames {

// A frame is long when it took more than one and a half refresh intervals:
// at least one vsync went by without a new picture.
inline double longFrameLimitMs(double refreshHz)
{
    const double hz = refreshHz >= 1.0 ? refreshHz : 60.0;
    return 1.5 * 1000.0 / hz;
}

// Animation steps (animation_pacer.cpp) come from the leading window's frames.
// How long a step that came early waits, or 0 to take it now: `sinceLastMs`
// is the time since the last step, negative when there was none. Half a
// refresh leaves room for frames that bunch up.
inline double stepHoldMs(double refreshHz, double sinceLastMs)
{
    const double refresh = 1000.0 / (refreshHz >= 1.0 ? refreshHz : 60.0);
    if (sinceLastMs < 0.0 || sinceLastMs >= refresh * 0.5)
        return 0.0;
    return refresh - sinceLastMs;
}

// When to step without a frame: two refreshes after the last one was asked
// for, or at Qt's own 16 ms while no window shows.
inline int stepFallbackMs(double refreshHz, bool leading)
{
    if (!leading)
        return 16;
    const double refresh = 1000.0 / (refreshHz >= 1.0 ? refreshHz : 60.0);
    return (std::max)(4, static_cast<int>(std::ceil(refresh * 2.0)));
}

// Nearest rank: the smallest sample with at least `p` of all samples at or
// below it. `sorted` is in ascending order.
inline double percentileOfSorted(const std::vector<float> &sorted, double p)
{
    if (sorted.empty())
        return 0.0;
    const double rank = std::ceil(p * static_cast<double>(sorted.size()));
    std::size_t index = rank < 1.0 ? 0 : static_cast<std::size_t>(rank) - 1;
    index = (std::min)(index, sorted.size() - 1);
    return sorted[index];
}

struct Summary {
    std::size_t frames = 0;
    double p50 = 0.0;
    double p95 = 0.0;
    double p99 = 0.0;
    double longest = 0.0;
    std::size_t longFrames = 0;
};

// Sorts `samples` in place.
inline Summary summarize(std::vector<float> &samples, double refreshHz)
{
    Summary s;
    s.frames = samples.size();
    if (samples.empty())
        return s;
    std::sort(samples.begin(), samples.end());
    s.p50 = percentileOfSorted(samples, 0.50);
    s.p95 = percentileOfSorted(samples, 0.95);
    s.p99 = percentileOfSorted(samples, 0.99);
    s.longest = samples.back();
    const double limit = longFrameLimitMs(refreshHz);
    s.longFrames = static_cast<std::size_t>(
        samples.end() - std::upper_bound(samples.begin(), samples.end(), static_cast<float>(limit)));
    return s;
}

// One switch between the main window's pages: what PageHost.qml said of it and
// the frames presented meanwhile, all in ms from the click. Below zero, it
// didn't come.
struct PageSwitch {
    double build = -1.0; // building the page began (not for one that's kept)
    double built = -1.0;
    double step = -1.0; // the fade's first step
    double end = -1.0;  // and its end
    std::vector<double> frames;
    // Our own work for each of them, without the wait for the screen: laying
    // out, syncing and recording it.
    std::vector<double> work;
};

struct PageSwitchSummary {
    double rail = -1.0;    // the first frame after the click: the rail answers
    double build = 0.0;    // how long building took
    double shown = -1.0;   // the first frame with something of the new page
    double gap = 0.0;      // the longest time without a new frame, click to end
    double longest = 0.0;  // the longest one from the fade's first step on
    std::size_t fadeFrames = 0;
    std::size_t longFrames = 0;
    double work = 0.0;  // the most work for a frame that moves
    double heavy = 0.0; // and for one that doesn't: before the first step, and after the end
};

// The first frame after the end still counts: it's the one that puts the old
// page away.
inline PageSwitchSummary summarizeSwitch(const PageSwitch &s, double refreshHz)
{
    PageSwitchSummary out;
    if (s.build >= 0.0 && s.built >= s.build)
        out.build = s.built - s.build;
    const double limit = longFrameLimitMs(refreshHz);
    double before = 0.0;
    for (std::size_t i = 0; i < s.frames.size(); ++i) {
        const double frame = s.frames[i];
        const double took = frame - before;
        const bool moves = s.step >= 0.0 && frame > s.step && (s.end < 0.0 || frame <= s.end);
        if (i < s.work.size()) {
            double &most = moves ? out.work : out.heavy;
            most = (std::max)(most, s.work[i]);
        }
        if (out.rail < 0.0)
            out.rail = frame;
        out.gap = (std::max)(out.gap, took);
        if (s.step >= 0.0 && frame > s.step) {
            if (out.shown < 0.0)
                out.shown = frame;
            ++out.fadeFrames;
            out.longest = (std::max)(out.longest, took);
            if (took > limit)
                ++out.longFrames;
        }
        before = frame;
        if (s.end >= 0.0 && frame > s.end)
            break;
    }
    return out;
}

// The intervals since the last drain. Full, it keeps the newest and counts
// what it dropped. One writer and one reader, with the caller's lock held.
class Ring
{
public:
    static constexpr std::size_t kCapacity = 2048; // 5 s at 400 Hz

    void push(float ms)
    {
        samples_[next_] = ms;
        next_ = (next_ + 1) % kCapacity;
        if (count_ < kCapacity)
            ++count_;
        else
            ++dropped_;
    }

    // Moves the samples into `out` (oldest first) and empties the ring.
    // Returns how many were dropped since the last drain.
    std::size_t drain(std::vector<float> &out)
    {
        out.clear();
        out.reserve(count_);
        const std::size_t first = (next_ + kCapacity - count_) % kCapacity;
        for (std::size_t i = 0; i < count_; ++i)
            out.push_back(samples_[(first + i) % kCapacity]);
        const std::size_t dropped = dropped_;
        count_ = 0;
        dropped_ = 0;
        return dropped;
    }

    std::size_t size() const { return count_; }

private:
    std::array<float, kCapacity> samples_ {};
    std::size_t next_ = 0;
    std::size_t count_ = 0;
    std::size_t dropped_ = 0;
};

// A whole run's intervals in 0.1 ms buckets up to `ceilingMs`, so the
// session's percentiles cost a fixed few kilobytes however long it runs.
class Histogram
{
public:
    static constexpr double kBucketMs = 0.1;

    explicit Histogram(double ceilingMs)
        : buckets_(static_cast<std::size_t>(std::ceil((std::max)(ceilingMs, 1.0) / kBucketMs)) + 1, 0)
    {
    }

    void add(double ms)
    {
        const double clamped = (std::max)(ms, 0.0);
        const auto bucket = (std::min)(static_cast<std::size_t>(clamped / kBucketMs), buckets_.size() - 1);
        ++buckets_[bucket];
        ++count_;
        longest_ = (std::max)(longest_, clamped);
    }

    std::uint64_t count() const { return count_; }
    double longest() const { return longest_; }

    // The upper edge of the bucket holding the nearest-rank sample, never
    // above the longest interval seen. The last bucket holds everything past
    // the ceiling, so its edge is the longest.
    double percentile(double p) const
    {
        if (count_ == 0)
            return 0.0;
        const double rank = (std::max)(std::ceil(p * static_cast<double>(count_)), 1.0);
        std::uint64_t seen = 0;
        for (std::size_t i = 0; i + 1 < buckets_.size(); ++i) {
            seen += buckets_[i];
            if (static_cast<double>(seen) >= rank)
                return (std::min)(static_cast<double>(i + 1) * kBucketMs, longest_);
        }
        return longest_;
    }

private:
    std::vector<std::uint32_t> buckets_;
    std::uint64_t count_ = 0;
    double longest_ = 0.0;
};

} // namespace nl::frames
