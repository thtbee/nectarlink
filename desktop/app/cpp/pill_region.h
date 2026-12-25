// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// The screen pixels a rounded window cut keeps (InputRegion on Windows),
// worked out without Qt so a plain test can check them.
// (std::min) and (std::max) stay clear of windows.h's macros.
#pragma once

#include <algorithm>
#include <cmath>
#include <vector>

namespace nl::region {

// How far past a shape's edge its antialiased fringe reaches, in screen
// pixels. Qt Quick fades a rounded edge over about a pixel, half of it
// outside the shape. A cut any tighter clips that fringe to stairs.
inline constexpr double kFringe = 0.5;

// Pixels [left, right) on the rows [top, bottom).
struct Band
{
    int top;
    int bottom;
    int left;
    int right;
};

inline bool operator==(const Band &a, const Band &b)
{
    return a.top == b.top && a.bottom == b.bottom && a.left == b.left && a.right == b.right;
}

// The rounded rect at (x, y), w by h, with corners of `radius`, all in
// screen pixels, grown by `grow` on every side, as whole pixels: a pixel is
// in when its centre is. Rows that keep the same pixels are one band.
inline std::vector<Band> roundedBands(double x, double y, double w, double h, double radius, double grow)
{
    std::vector<Band> bands;
    if (!(w > 0.0) || !(h > 0.0))
        return bands;
    const double left = x - grow;
    const double top = y - grow;
    const double right = x + w + grow;
    const double bottom = y + h + grow;
    const double r = (std::max)(0.0, (std::min)(radius + grow, (std::min)(right - left, bottom - top) / 2.0));
    // Rows whose centres (row + 0.5) lie inside.
    const int firstRow = static_cast<int>(std::ceil(top - 0.5));
    const int endRow = static_cast<int>(std::ceil(bottom - 0.5));
    for (int row = firstRow; row < endRow; ++row) {
        const double cy = row + 0.5;
        double dy = 0.0;
        if (cy < top + r)
            dy = top + r - cy;
        else if (cy > bottom - r)
            dy = cy - (bottom - r);
        const double inset = dy > 0.0 ? r - std::sqrt((std::max)(0.0, r * r - dy * dy)) : 0.0;
        // Pixels whose centres (column + 0.5) lie inside.
        const int x0 = static_cast<int>(std::ceil(left + inset - 0.5));
        const int x1 = static_cast<int>(std::ceil(right - inset - 0.5));
        if (x1 <= x0)
            continue;
        if (!bands.empty() && bands.back().bottom == row && bands.back().left == x0 && bands.back().right == x1)
            bands.back().bottom = row + 1;
        else
            bands.push_back({ row, row + 1, x0, x1 });
    }
    return bands;
}

} // namespace nl::region
