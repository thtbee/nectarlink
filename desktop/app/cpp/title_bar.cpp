// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// Windows' own title bar in the theme's colours, on the windows that have one
// (a phone's screen, an app window, the camera window). The main window draws
// its own (native_window.cpp). Windows 11 only: Windows 10 has no such colour
// and ignores the request.
#include "app_helpers_internal.h"
#include "native_window.h"

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <dwmapi.h>

namespace {

// Values from the Windows 11 SDK, defined here so older SDK headers work.
constexpr DWORD kCaptionColor = 35;             // DWMWA_CAPTION_COLOR
constexpr DWORD kTextColor = 36;                // DWMWA_TEXT_COLOR
constexpr COLORREF kColorDefault = 0xFFFFFFFF;  // DWMWA_COLOR_DEFAULT

COLORREF captionColor = kColorDefault;
COLORREF captionText = kColorDefault;

// 0xRRGGBB, or below zero for the system's own.
COLORREF toColorRef(int32_t rgb)
{
    return rgb < 0 ? kColorDefault : RGB((rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF);
}

void tint(QWindow *window)
{
    if (!window->handle() || qobject_cast<NativeWindow *>(window) || window->parent()
        || window->flags().testFlag(Qt::FramelessWindowHint))
        return;
    const auto type = window->type();
    if (type != Qt::Window && type != Qt::Dialog)
        return;
    const auto hwnd = reinterpret_cast<HWND>(window->winId());
    DwmSetWindowAttribute(hwnd, kCaptionColor, &captionColor, sizeof(captionColor));
    DwmSetWindowAttribute(hwnd, kTextColor, &captionText, sizeof(captionText));
}

// Windows opened later get the colours as they show.
class TitleBarTint final : public QObject
{
public:
    using QObject::QObject;

    bool eventFilter(QObject *watched, QEvent *event) override
    {
        if (event->type() == QEvent::Show && watched->isWindowType())
            tint(static_cast<QWindow *>(watched));
        return QObject::eventFilter(watched, event);
    }
};

} // namespace
#endif

void tint_title_bars(int32_t surface, int32_t text)
{
#ifdef _WIN32
    captionColor = toColorRef(surface);
    captionText = toColorRef(text);
    static QPointer<TitleBarTint> filter;
    if (!filter && qApp) {
        filter = new TitleBarTint(qApp);
        qApp->installEventFilter(filter);
    }
    const auto windows = QGuiApplication::topLevelWindows();
    for (QWindow *window : windows)
        tint(window);
#else
    Q_UNUSED(surface)
    Q_UNUSED(text)
#endif
}
