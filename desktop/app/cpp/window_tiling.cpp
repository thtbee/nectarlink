// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#include "window_tiling.h"

#include <QtCore/QtGlobal>

#ifdef Q_OS_LINUX
#include <QtGui/QGuiApplication>
#include <QtGui/QWindow>

#include <cstddef>
#include <dlfcn.h>
#endif

bool windowIsTiled(QWindow *window)
{
#ifdef Q_OS_LINUX
    if (!window || !window->handle() || !QGuiApplication::platformName().startsWith(QLatin1String("wayland")))
        return false;
    // Only QWaylandWindow::toplevelWindowTilingStates() knows, in a library of Qt's own
    // that's loaded with its Wayland plugin. It gives a QFlags, which is returned as an int.
    using States = int (*)(const void *);
    static const auto states = [] {
        void *library = dlopen("libQt6WaylandClient.so.6", RTLD_LAZY | RTLD_NOLOAD);
        return library ? reinterpret_cast<States>(
                             dlsym(library, "_ZNK15QtWaylandClient14QWaylandWindow26toplevelWindowTilingStatesEv"))
                       : nullptr;
    }();
    if (!states)
        return false;
    // handle() is the QPlatformWindow in it, its second base. The object begins as far
    // from there as its table of functions says, which is how dynamic_cast<void *> finds it.
    const auto *platformWindow = reinterpret_cast<const char *>(window->handle());
    const auto *table = *reinterpret_cast<const std::ptrdiff_t *const *>(platformWindow);
    return states(platformWindow + table[-2]) != 0;
#else
    Q_UNUSED(window)
    return false;
#endif
}
