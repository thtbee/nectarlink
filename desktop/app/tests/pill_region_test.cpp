// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// The Island's rounded window cut on Windows (cpp/pill_region.h), without Qt:
//   g++ -std=c++17 -Wall -Wextra -Werror -I desktop/app/cpp desktop/app/tests/pill_region_test.cpp
#include "pill_region.h"

#include <cmath>
#include <cstdio>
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

using nl::region::Band;
using nl::region::roundedBands;

// Whether the pixel at (px, py) is in the bands.
bool inside(const std::vector<Band> &bands, int px, int py)
{
    for (const Band &b : bands) {
        if (py >= b.top && py < b.bottom && px >= b.left && px < b.right)
            return true;
    }
    return false;
}

// How far the pixel's centre is outside the rounded rect (negative inside).
double outside(double x, double y, double w, double h, double r, int px, int py)
{
    const double cx = px + 0.5;
    const double cy = py + 0.5;
    const double qx = std::fabs(cx - (x + w / 2.0)) - (w / 2.0 - r);
    const double qy = std::fabs(cy - (y + h / 2.0)) - (h / 2.0 - r);
    const double ox = qx > 0.0 ? qx : 0.0;
    const double oy = qy > 0.0 ? qy : 0.0;
    const double in = qx > qy ? (qx < 0.0 ? qx : 0.0) : (qy < 0.0 ? qy : 0.0);
    return std::sqrt(ox * ox + oy * oy) + in - r;
}

void empty()
{
    check(roundedBands(0, 0, 0, 40, 20, 0.5).empty(), "no width: no pixels");
    check(roundedBands(0, 0, 340, 0, 0, 0.5).empty(), "no height: no pixels");
}

void plainRect()
{
    const std::vector<Band> bands = roundedBands(10, 20, 30, 5, 0, 0);
    check(bands.size() == 1, "a plain rect is one band");
    check(bands.size() == 1 && bands[0] == Band { 20, 25, 10, 40 }, "on whole pixels it's exactly those pixels");
}

// A pixel is in when its centre is in the shape grown by the fringe, at
// the scales Windows offers, for the closed and open pill: the cut keeps the
// whole antialiased edge and nothing past it.
void pillAtScales()
{
    for (double scale : { 1.0, 1.25, 1.5, 1.75 }) {
        for (int open = 0; open < 2; ++open) {
            const double x = (open ? 10.0 : 30.0) * scale;
            const double y = 2.0 * scale;
            const double w = (open ? 380.0 : 340.0) * scale;
            const double h = (open ? 88.0 : 40.0) * scale;
            const double r = h / 2.0;
            const std::vector<Band> bands = roundedBands(x, y, w, h, r, nl::region::kFringe);
            bool exact = true;
            for (int py = -2; py < int(std::ceil(y + h)) + 3; ++py) {
                for (int px = -2; px < int(std::ceil(x + w)) + 3; ++px) {
                    const double d = outside(x, y, w, h, r, px, py);
                    // Far from the boundary the answer must match; a centre
                    // within a hair of it may go either way.
                    if (std::fabs(d - nl::region::kFringe) < 1e-9)
                        continue;
                    if (inside(bands, px, py) != (d < nl::region::kFringe))
                        exact = false;
                }
            }
            check(exact, "pixels within the fringe of the pill, and none further");
            check(inside(bands, int(x + w / 2), int(y + h / 2)), "the pill's middle is in");
            // Stairs a screen pixel apart: neighbouring rows differ by at
            // most what the curve does over a row.
            bool sorted = true;
            for (size_t i = 1; i < bands.size(); ++i)
                sorted = sorted && bands[i].top == bands[i - 1].bottom;
            check(sorted, "bands run down the rows with no gaps");
        }
    }
}

void mergesRows()
{
    // The straight middle of a tall pill is a single band.
    const std::vector<Band> bands = roundedBands(0, 0, 200, 100, 20, 0);
    int full = 0;
    for (const Band &b : bands) {
        if (b.left == 0 && b.right == 200)
            full += b.bottom - b.top;
    }
    check(full >= 60, "the straight part is kept whole");
    bool merged = true;
    for (size_t i = 1; i < bands.size(); ++i) {
        if (bands[i].left == bands[i - 1].left && bands[i].right == bands[i - 1].right)
            merged = false;
    }
    check(merged, "rows that keep the same pixels are merged");
}

void radiusLimit()
{
    // A radius past half the height can't make the ends any rounder.
    check(roundedBands(0, 0, 100, 40, 500, 0) == roundedBands(0, 0, 100, 40, 20, 0), "radius capped at half");
}
} // namespace

int main()
{
    empty();
    plainRect();
    pillAtScales();
    mergesRows();
    radiusLimit();
    if (failures == 0)
        std::printf("pill region: all checks passed\n");
    return failures == 0 ? 0 : 1;
}
