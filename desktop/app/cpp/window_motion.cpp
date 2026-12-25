// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// The system's own animation as a window opens and closes, off while
// NectarLink reduces its motion (#1694). Windows and macOS animate every
// window themselves and only know their own setting, so with Reduce motion on
// in NectarLink alone, its ordinary windows still moved in. On Linux it's
// the desktop's to decide: there's no request for it that desktops share.
#include "app_helpers_internal.h"

#ifdef _WIN32
#include <dwmapi.h>
#endif
#ifdef __APPLE__
extern "C" void nl_mac_still_window(void *view, bool still);
#endif

#if defined(_WIN32) || defined(__APPLE__)
namespace {

bool still = false;

void apply(QWindow *window)
{
    if (!window->handle() || window->parent() || window->type() == Qt::ForeignWindow)
        return;
#ifdef _WIN32
    constexpr DWORD kTransitionsForceDisabled = 3;  // DWMWA_TRANSITIONS_FORCEDISABLED
    const BOOL off = still;
    DwmSetWindowAttribute(reinterpret_cast<HWND>(window->winId()), kTransitionsForceDisabled, &off, sizeof(off));
#else
    nl_mac_still_window(reinterpret_cast<void *>(window->winId()), still);
#endif
}

// Windows opened later: Qt says a window shows just before it's on screen,
// in time for its first animation.
class WindowMotion final : public QObject
{
public:
    using QObject::QObject;

    bool eventFilter(QObject *watched, QEvent *event) override
    {
        if (event->type() == QEvent::Show && watched->isWindowType())
            apply(static_cast<QWindow *>(watched));
        return QObject::eventFilter(watched, event);
    }
};

} // namespace
#endif

void still_windows(bool on)
{
#if defined(_WIN32) || defined(__APPLE__)
    static QPointer<WindowMotion> filter;
    // Nothing was ever turned off: the windows are as the system has them.
    if (!qApp || (!on && !filter))
        return;
    still = on;
    if (!filter) {
        filter = new WindowMotion(qApp);
        qApp->installEventFilter(filter);
    }
    const auto windows = QGuiApplication::topLevelWindows();
    for (QWindow *window : windows)
        apply(window);
#else
    Q_UNUSED(on)
#endif
}
