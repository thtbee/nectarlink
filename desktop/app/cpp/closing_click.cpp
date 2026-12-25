// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// A double click (or a button that bounces) whose first press closed one of our
// windows ends there: its second press isn't given to the window underneath.
// One click that reached two windows (#1653) was Qt's hit test, which
// NativeWindow::nativeEvent keeps from running; no press arrives then.
#include "app_helpers_internal.h"

#ifdef _WIN32
#include <QtCore/QAbstractNativeEventFilter>

namespace {

// Whether a press `elapsed` ms after the last one, `moved` away from it, is the
// second of a double click, on Windows' own terms.
constexpr bool secondOfClosingClick(bool closedWindowGone, LONG elapsed, LONG doubleClickMs, POINT moved, SIZE slop)
{
    return closedWindowGone && elapsed < doubleClickMs
        && moved.x <= slop.cx && moved.x >= -slop.cx
        && moved.y <= slop.cy && moved.y >= -slop.cy;
}

constexpr SIZE kTestSlop { 2, 2 };
static_assert(secondOfClosingClick(true, 40, 500, { 0, 0 }, kTestSlop));
static_assert(secondOfClosingClick(true, 499, 500, { 2, -2 }, kTestSlop));
static_assert(!secondOfClosingClick(true, 500, 500, { 0, 0 }, kTestSlop), "a click of its own");
static_assert(!secondOfClosingClick(true, 40, 500, { 3, 0 }, kTestSlop), "somewhere else");
static_assert(!secondOfClosingClick(true, 40, 500, { 0, -3 }, kTestSlop), "somewhere else");
static_assert(!secondOfClosingClick(false, 40, 500, { 0, 0 }, kTestSlop), "the window is still there");

class ClosingClickGuard final : public QObject, public QAbstractNativeEventFilter
{
public:
    explicit ClosingClickGuard(QObject *parent)
        : QObject(parent)
    {
        QCoreApplication::instance()->installNativeEventFilter(this);
    }

    // `result` is null for messages still on their way to a window.
    bool nativeEventFilter(const QByteArray &eventType, void *message, qintptr *) override
    {
        if (eventType != "windows_generic_MSG")
            return false;
        const MSG *msg = static_cast<const MSG *>(message);
        switch (msg->message) {
        case WM_LBUTTONDOWN:
        case WM_LBUTTONDBLCLK:
        case WM_NCLBUTTONDOWN:
        case WM_NCLBUTTONDBLCLK:
            return pressed(*msg);
        case WM_LBUTTONUP:
        case WM_NCLBUTTONUP:
            return std::exchange(m_dropped, false);
        default:
            return false;
        }
    }

private:
    bool pressed(const MSG &msg)
    {
        // Half of the box a double click has to stay in, each way.
        const SIZE slop { GetSystemMetrics(SM_CXDOUBLECLK) / 2, GetSystemMetrics(SM_CYDOUBLECLK) / 2 };
        const bool gone = m_window && msg.hwnd != m_window && !IsWindowVisible(m_window);
        const LONG elapsed = static_cast<LONG>(msg.time - m_pressedAt);
        const POINT moved { msg.pt.x - m_at.x, msg.pt.y - m_at.y };
        m_dropped = secondOfClosingClick(gone, elapsed, static_cast<LONG>(GetDoubleClickTime()), moved, slop);
        if (m_dropped) {
            // The next click in this place counts from the same press, so
            // clicking on never keeps the window underneath out of reach.
            qInfo("the second press of a click that closed a window kept from the one under it, ms=%ld", elapsed);
            return true;
        }
        m_window = msg.hwnd;
        m_at = msg.pt;
        m_pressedAt = msg.time;
        return false;
    }

    // The window last pressed, where, and when.
    HWND m_window = nullptr;
    POINT m_at {};
    DWORD m_pressedAt = 0;
    // A press was dropped: its release goes too.
    bool m_dropped = false;
};

} // namespace
#endif

void guard_closing_clicks()
{
#ifdef _WIN32
    static QPointer<ClosingClickGuard> guard;
    if (!guard && QCoreApplication::instance())
        guard = new ClosingClickGuard(QCoreApplication::instance());
#endif
}
