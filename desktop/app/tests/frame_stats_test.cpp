// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// The frame log's numbers (cpp/frame_stats.h), without Qt:
//   g++ -std=c++17 -Wall -Wextra -Werror -I desktop/app/cpp desktop/app/tests/frame_stats_test.cpp
#include "frame_stats.h"

#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <vector>

namespace {
int failures = 0;

void check(bool ok, const char *what)
{
    if (!ok) {
        std::fprintf(stderr, "FAIL: %s\n", what);
        ++failures;
    }
}

bool near(double a, double b)
{
    return std::fabs(a - b) < 1e-6;
}

void longFrameLimit()
{
    check(near(nl::frames::longFrameLimitMs(60.0), 25.0), "60 Hz: long over 25 ms");
    check(near(nl::frames::longFrameLimitMs(144.0), 1500.0 / 144.0), "144 Hz: long over 10.4 ms");
    // A screen that reports no rate counts as 60 Hz.
    check(near(nl::frames::longFrameLimitMs(0.0), 25.0), "unknown rate: 60 Hz");
}

void percentiles()
{
    std::vector<float> none;
    check(nl::frames::percentileOfSorted(none, 0.5) == 0.0, "no samples: 0");

    std::vector<float> one { 7.0f };
    check(near(nl::frames::percentileOfSorted(one, 0.01), 7.0), "one sample: p1 is it");
    check(near(nl::frames::percentileOfSorted(one, 0.99), 7.0), "one sample: p99 is it");

    std::vector<float> hundred;
    for (int i = 1; i <= 100; ++i)
        hundred.push_back(float(i));
    check(near(nl::frames::percentileOfSorted(hundred, 0.50), 50.0), "1..100: p50 is 50");
    check(near(nl::frames::percentileOfSorted(hundred, 0.95), 95.0), "1..100: p95 is 95");
    check(near(nl::frames::percentileOfSorted(hundred, 0.99), 99.0), "1..100: p99 is 99");
    check(near(nl::frames::percentileOfSorted(hundred, 1.0), 100.0), "1..100: p100 is the max");
}

void summary()
{
    // 144 Hz with three hitches: one at exactly the limit (not long), two over.
    const double limit = nl::frames::longFrameLimitMs(144.0);
    std::vector<float> samples(97, 6.9f);
    samples.push_back(float(limit));
    samples.push_back(14.0f);
    samples.push_back(33.0f);
    std::vector<float> shuffled(samples.rbegin(), samples.rend());
    const nl::frames::Summary s = nl::frames::summarize(shuffled, 144.0);
    check(s.frames == 100, "summary counts every frame");
    check(near(s.p50, 6.9f), "summary p50");
    check(near(s.p95, 6.9f), "summary p95");
    check(near(s.p99, 14.0f), "summary p99");
    check(near(s.longest, 33.0f), "summary max");
    check(s.longFrames == 2, "only frames over the limit are long");

    std::vector<float> empty;
    const nl::frames::Summary e = nl::frames::summarize(empty, 60.0);
    check(e.frames == 0 && e.longest == 0.0 && e.longFrames == 0, "empty summary");
}

void ring()
{
    nl::frames::Ring r;
    std::vector<float> out;
    check(r.drain(out) == 0 && out.empty(), "empty ring drains nothing");

    r.push(1.0f);
    r.push(2.0f);
    r.push(3.0f);
    check(r.drain(out) == 0, "nothing dropped");
    check(out == std::vector<float> { 1.0f, 2.0f, 3.0f }, "oldest first");
    check(r.size() == 0, "drained ring is empty");

    // Over capacity: the newest are kept, the rest counted.
    const std::size_t extra = 5;
    for (std::size_t i = 0; i < nl::frames::Ring::kCapacity + extra; ++i)
        r.push(float(i));
    check(r.drain(out) == extra, "dropped count");
    check(out.size() == nl::frames::Ring::kCapacity, "full ring keeps its capacity");
    check(out.front() == float(extra), "full ring starts at the oldest kept");
    check(out.back() == float(nl::frames::Ring::kCapacity + extra - 1), "full ring ends at the newest");

    // Still in order after wrapping round.
    r.push(10.0f);
    r.push(11.0f);
    check(r.drain(out) == 0 && out == std::vector<float> { 10.0f, 11.0f }, "in order after a wrap");
}

void histogram()
{
    nl::frames::Histogram h(250.0);
    check(h.count() == 0 && h.percentile(0.5) == 0.0, "empty histogram");

    for (int i = 0; i < 99; ++i)
        h.add(6.94);
    h.add(40.0);
    check(h.count() == 100, "histogram count");
    check(near(h.longest(), 40.0), "histogram max is exact");
    // 6.94 falls in the 6.9-7.0 bucket, reported at its upper edge.
    check(std::fabs(h.percentile(0.50) - 7.0) < 1e-9, "histogram p50 at the bucket edge");
    check(std::fabs(h.percentile(0.99) - 7.0) < 1e-9, "histogram p99");
    check(near(h.percentile(1.0), 40.0), "histogram p100 is the max");

    // Never above the longest seen, and past the ceiling into the last bucket.
    nl::frames::Histogram small(10.0);
    small.add(3.0);
    check(near(small.percentile(0.5), 3.0), "bucket edge capped at the max");
    small.add(500.0);
    check(near(small.longest(), 500.0) && near(small.percentile(1.0), 500.0), "past the ceiling");
}

void pageSwitch()
{
    nl::frames::PageSwitch s;
    s.step = 27.5;
    s.end = 48.0;
    // The heavy frame, then the fade at 100 Hz with one frame missed, then
    // the comb going on after it.
    s.frames = { 7.0, 26.0, 36.0, 46.0, 66.0, 99.0 };
    nl::frames::PageSwitchSummary r = nl::frames::summarizeSwitch(s, 100.0);
    check(near(r.rail, 7.0) && near(r.shown, 36.0), "when the click was answered and the page seen");
    check(near(r.gap, 20.0), "the longest time without a frame");
    check(r.fadeFrames == 3 && r.longFrames == 1 && near(r.longest, 20.0), "the fade ends with the frame after it");
    check(near(r.build, 0.0), "a kept page isn't built");
    check(near(r.work, 0.0) && near(r.heavy, 0.0), "no work noted");
    s.work = { 1.0, 12.0, 2.0, 3.0, 9.0, 50.0 };
    r = nl::frames::summarizeSwitch(s, 100.0);
    check(near(r.work, 3.0), "the most work for a frame that moves");
    check(near(r.heavy, 12.0), "the frame before it and the one after its end are apart, the comb's later ones aren't in it");
    s.work.clear();

    s.build = 8.0;
    s.built = 188.0;
    s.frames = { 7.0, 200.0 };
    s.step = 201.0;
    r = nl::frames::summarizeSwitch(s, 100.0);
    check(near(r.build, 180.0) && near(r.gap, 193.0), "a build is a gap, not a pause");
    check(r.fadeFrames == 0 && r.shown < 0.0, "nothing of it was drawn");
}

void steps()
{
    using namespace nl::frames;
    check(stepHoldMs(144.0, -1.0) == 0.0, "the first step waits for nothing");
    check(stepHoldMs(144.0, 6.9) == 0.0, "a step a frame");
    check(stepHoldMs(144.0, 4.0) == 0.0, "frames may bunch up a little");
    check(near(stepHoldMs(100.0, 1.0), 9.0), "a frame that didn't wait for the screen is held back");
    check(near(stepHoldMs(0.0, 0.0), 1000.0 / 60.0), "an unknown rate counts as 60 Hz");
    check(stepFallbackMs(144.0, true) == 14 && stepFallbackMs(60.0, true) == 34, "two refreshes");
    check(stepFallbackMs(1000.0, true) == 4, "never a busy timer");
    check(stepFallbackMs(144.0, false) == 16, "Qt's own step with no window");
}
} // namespace

int main()
{
    steps();
    longFrameLimit();
    percentiles();
    summary();
    ring();
    histogram();
    pageSwitch();
    if (failures > 0) {
        std::fprintf(stderr, "%d frame stats check(s) failed\n", failures);
        return EXIT_FAILURE;
    }
    std::printf("frame stats: all checks passed\n");
    return EXIT_SUCCESS;
}
