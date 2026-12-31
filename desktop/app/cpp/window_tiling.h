// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#pragma once

class QWindow;

// Whether a Wayland compositor says it tiled `window`: it then has the size the
// compositor gave it, and another one of its own only leaves part of its place
// empty (#1867). Always false on other systems, and where Qt can't say.
bool windowIsTiled(QWindow *window);
