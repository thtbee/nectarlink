// SPDX-License-Identifier: GPL-3.0-or-later
// A click that closes one of our windows ends there (#1653): what's left of it
// (the second half of a double click, a button that bounces, a press Windows
// hands on once the window is gone) isn't given to the window underneath.
#include "app_helpers_internal.h"

#ifdef _WIN32
#include <QtCore/QAbstractNativeEventFilter>

namespace {

// Whether a press `elapsed` ms after the last click ended, `moved` away from
// it, still belongs to that click. The terms are Windows' own for a double
// click; `elapsed` is below zero for a message older than the click's end.
constexpr bool restOfClosingClick(bool closedWindowGone, LONG elapsed, LONG doubleClickMs, POINT moved, SIZE slop)
{
    return closedWindowGone && elapsed < doubleClickMs
        && moved.x <= slop.cx && moved.x >= -slop.cx
        && moved.y <= slop.cy && moved.y >= -slop.cy;
}

constexpr SIZE kTestSlop { 2, 2 };
static_assert(restOfClosingClick(true, 40, 500, { 0, 0 }, kTestSlop));
static_assert(restOfClosingClick(true, -5, 500, { 0, 0 }, kTestSlop), "the same press, handed on");
static_assert(restOfClosingClick(true, 499, 500, { 2, -2 }, kTestSlop));
static_assert(!restOfClosingClick(true, 500, 500, { 0, 0 }, kTestSlop), "a click of its own");
static_assert(!restOfClosingClick(true, 40, 500, { 3, 0 }, kTestSlop), "somewhere else");
static_assert(!restOfClosingClick(true, 40, 500, { 0, -3 }, kTestSlop), "somewhere else");
static_assert(!restOfClosingClick(false, 40, 500, { 0, 0 }, kTestSlop), "the window is still there");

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
            if (m_dropped) {
                m_dropped = false;
                return true;
            }
            if (msg->hwnd == m_window)
                m_ended = msg->time;
            return false;
        case WM_SYSCOMMAND:
            // Windows keeps the release of a title bar button to itself and
            // sends this instead.
            if ((msg->wParam & 0xFFF0) == SC_CLOSE && msg->hwnd == m_window)
                m_ended = msg->time;
            return false;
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
        const LONG elapsed = static_cast<LONG>(msg.time - m_ended);
        const POINT moved { msg.pt.x - m_at.x, msg.pt.y - m_at.y };
        m_dropped = restOfClosingClick(gone, elapsed, static_cast<LONG>(GetDoubleClickTime()), moved, slop);
        if (m_dropped) {
            // The next click in this place counts from the same end, so
            // clicking on never keeps the window underneath out of reach.
            qInfo("a click that closed a window kept from the one under it, ms=%ld", elapsed);
            return true;
        }
        m_window = msg.hwnd;
        m_at = msg.pt;
        m_ended = msg.time;
        return false;
    }

    // The window last pressed, where, and when that click ended.
    HWND m_window = nullptr;
    POINT m_at {};
    DWORD m_ended = 0;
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
