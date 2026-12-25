// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#include "input_region.h"

#include <QtGui/QPainterPath>
#include <QtGui/QPlatformSurfaceEvent>

#include <utility>

#ifdef Q_OS_MACOS
#include <QtGui/QCursor>
#include <QtGui/QGuiApplication>

// mac_window.mm.
extern "C" void nl_mac_set_ignores_mouse_events(void *view, bool ignore);
extern "C" void *nl_mac_watch_pointer(void (*moved)(void *context), void *context);
extern "C" void nl_mac_unwatch_pointer(void *watch);
#endif

#ifdef Q_OS_WIN
#include <QtQuick/QQuickWindow>

#include <climits>
#include <cstring>

#define WIN32_LEAN_AND_MEAN
#include <windows.h>

namespace {

// A GDI region of the bands.
HRGN regionOf(const std::vector<nl::region::Band> &bands)
{
    std::vector<RECT> rects;
    rects.reserve(bands.size());
    RECT bound { LONG_MAX, LONG_MAX, LONG_MIN, LONG_MIN };
    for (const nl::region::Band &b : bands) {
        rects.push_back({ b.left, b.top, b.right, b.bottom });
        bound.left = (std::min)(bound.left, LONG(b.left));
        bound.top = (std::min)(bound.top, LONG(b.top));
        bound.right = (std::max)(bound.right, LONG(b.right));
        bound.bottom = (std::max)(bound.bottom, LONG(b.bottom));
    }
    if (rects.empty())
        bound = { 0, 0, 0, 0 };
    const DWORD rectBytes = DWORD(rects.size() * sizeof(RECT));
    std::vector<unsigned char> data(sizeof(RGNDATAHEADER) + rectBytes);
    auto *header = reinterpret_cast<RGNDATAHEADER *>(data.data());
    header->dwSize = sizeof(RGNDATAHEADER);
    header->iType = RDH_RECTANGLES;
    header->nCount = DWORD(rects.size());
    header->nRgnSize = rectBytes;
    header->rcBound = bound;
    if (!rects.empty())
        memcpy(data.data() + sizeof(RGNDATAHEADER), rects.data(), rectBytes);
    return ExtCreateRegion(nullptr, DWORD(data.size()), reinterpret_cast<const RGNDATA *>(data.data()));
}

} // namespace
#endif

InputRegion::InputRegion(QObject *parent)
    : QObject(parent)
{
#ifdef Q_OS_MACOS
    // The pointer's own moves decide (watchPointer). This only catches what
    // comes without one, such as the pill growing under a still pointer.
    m_pointerTimer.setInterval(500);
    connect(&m_pointerTimer, &QTimer::timeout, this, &InputRegion::followPointer);
#endif
#ifdef Q_OS_WIN
    // In case the frame with the new shape never comes (nothing else changed
    // on screen): the cut doesn't stay wider than the shape for long.
    m_frameWait.setSingleShot(true);
    m_frameWait.setInterval(100);
    connect(&m_frameWait, &QTimer::timeout, this, &InputRegion::framePresented);
#endif
}

InputRegion::~InputRegion()
{
#ifdef Q_OS_MACOS
    watchPointer(false);
#endif
}

void InputRegion::setWindow(QWindow *window)
{
    if (m_window == window)
        return;
    if (m_window) {
        m_window->removeEventFilter(this);
        disconnect(m_window, nullptr, this, nullptr);
        m_window->setMask(QRegion());
#ifdef Q_OS_WIN
        dropCut();
#endif
    }
    m_window = window;
    if (m_window) {
        // A window made again (Qt does that for some flag changes) starts
        // without a mask.
        m_window->installEventFilter(this);
#ifdef Q_OS_MACOS
        connect(m_window, &QWindow::visibleChanged, this, &InputRegion::apply);
#endif
#ifdef Q_OS_WIN
        if (auto *quick = qobject_cast<QQuickWindow *>(m_window))
            connect(quick, &QQuickWindow::frameSwapped, this, &InputRegion::framePresented);
#endif
    }
    apply();
    emit windowChanged();
}

void InputRegion::setRect(const QRectF &rect)
{
    if (m_rect == rect)
        return;
    m_rect = rect;
    apply();
    emit rectChanged();
}

void InputRegion::setRadius(qreal radius)
{
    if (qFuzzyCompare(m_radius, radius))
        return;
    m_radius = radius;
    apply();
    emit radiusChanged();
}

bool InputRegion::eventFilter(QObject *watched, QEvent *event)
{
    if (watched == m_window && event->type() == QEvent::PlatformSurface
        && static_cast<QPlatformSurfaceEvent *>(event)->surfaceEventType()
            == QPlatformSurfaceEvent::SurfaceCreated) {
#ifdef Q_OS_WIN
        // A new window has no cut of its own yet.
        m_cut.clear();
        m_cutAlso.clear();
        m_shown.clear();
        m_waiting = false;
        if (m_ownCut) {
            apply();
            return QObject::eventFilter(watched, event);
        }
#endif
        m_window->setMask(region());
    }
#ifdef Q_OS_WIN
    // The cut is in the screen's pixels, so a screen of another scale needs
    // it made again.
    if (watched == m_window && event->type() == QEvent::DevicePixelRatioChange)
        apply();
#endif
    return QObject::eventFilter(watched, event);
}

QRegion InputRegion::region() const
{
    const QRect r = m_rect.toAlignedRect();
    if (r.isEmpty())
        return QRegion();
    if (m_radius <= 0)
        return QRegion(r);
    QPainterPath shape;
    shape.addRoundedRect(m_rect, m_radius, m_radius);
    return QRegion(shape.toFillPolygon().toPolygon());
}

void InputRegion::apply()
{
    if (!m_window)
        return;
#ifdef Q_OS_WIN
    if (m_radius > 0 && !m_rect.isEmpty()) {
        const qreal dpr = m_window->devicePixelRatio();
        cutTo(nl::region::roundedBands(m_rect.x() * dpr, m_rect.y() * dpr, m_rect.width() * dpr,
                                       m_rect.height() * dpr, m_radius * dpr, nl::region::kFringe));
        return;
    }
    dropCut();
#endif
    const QRegion wanted = region();
    if (m_window->mask() != wanted)
        m_window->setMask(wanted);
#ifdef Q_OS_MACOS
    const bool follow = m_window->isVisible() && !wanted.isEmpty();
    if (follow && !m_pointerTimer.isActive()) {
        m_lastIgnore = -1;
        m_pointerTimer.start();
        watchPointer(true);
        followPointer();
    } else if (!follow && m_pointerTimer.isActive()) {
        m_pointerTimer.stop();
        watchPointer(false);
        m_lastIgnore = -1;
        if (m_window->handle())
            nl_mac_set_ignores_mouse_events(reinterpret_cast<void *>(m_window->winId()),
                m_window->flags().testFlag(Qt::WindowTransparentForInput));
    } else if (follow) {
        followPointer();
    }
#endif
}

#ifdef Q_OS_MACOS
void InputRegion::watchPointer(bool on)
{
    if (on == (m_pointerWatch != nullptr))
        return;
    if (on) {
        m_pointerWatch = nl_mac_watch_pointer(
            [](void *context) { static_cast<InputRegion *>(context)->followPointer(); }, this);
    } else {
        nl_mac_unwatch_pointer(std::exchange(m_pointerWatch, nullptr));
    }
}

// Qt sets the window to take every click once it has taken none
// (WindowTransparentForInput off), and AppKit can't go back to passing
// clicks through where the window is clear. So the window takes the mouse
// only while the pointer is over `rect`.
void InputRegion::followPointer()
{
    if (!m_window || !m_window->handle())
        return;
    // Not in the middle of a click or a drag that started on the window.
    if (QGuiApplication::mouseButtons() != Qt::NoButton)
        return;
    const QRect r = m_rect.toAlignedRect();
    const QRect onScreen(m_window->mapToGlobal(r.topLeft()), r.size());
    const bool ignore = m_window->flags().testFlag(Qt::WindowTransparentForInput)
        || !onScreen.contains(QCursor::pos());
    const int state = ignore ? 1 : 0;
    if (state != m_lastIgnore) {
        m_lastIgnore = state;
        nl_mac_set_ignores_mouse_events(reinterpret_cast<void *>(m_window->winId()), ignore);
    }
}
#endif

#ifdef Q_OS_WIN
// The rounded cut, made in the screen's own pixels and set on the window
// directly, where QWindow::setMask fell short three ways (#1349):
// - it takes whole logical pixels, so at 125-175% its steps were one to two
//   screen pixels wide and the pill's edge showed them;
// - it cut on the shape's edge, which clipped its antialiased fringe to
//   stairs: the cut here leaves room for it (kFringe);
// - it asks Windows to redraw the window, which reaches Qt Quick as an
//   expose and a frame drawn at once, outside the animation's own pace. The
//   cut follows the pill as it grows, so that was once every frame of the
//   animation.
//
// The frame on screen still shows the old shape until the next one is
// presented, so until then the cut keeps both: a shrinking or moving pill is
// never cut short for a frame.
void InputRegion::cutTo(const std::vector<nl::region::Band> &want)
{
    if (!m_ownCut) {
        // Qt's own mask goes first; it would be put back on a new window.
        if (!m_window->mask().isEmpty())
            m_window->setMask(QRegion());
        m_ownCut = true;
    }
    m_want = want;
    if (!m_window->handle())
        return; // Cut once the window is made (eventFilter).
    const bool presenting = qobject_cast<QQuickWindow *>(m_window) && m_window->isVisible()
        && m_window->isExposed() && !m_shown.empty();
    if (!presenting || m_want == m_shown) {
        m_shown = m_want;
        m_waiting = false;
        m_frameWait.stop();
        setCut(m_shown, {});
        return;
    }
    m_waiting = true;
    m_frameWait.start();
    setCut(m_shown, m_want);
}

void InputRegion::framePresented()
{
    if (!m_waiting)
        return;
    m_waiting = false;
    m_frameWait.stop();
    m_shown = m_want;
    // An animation asks for its next shape straight after this frame: wait
    // for that, so a moving pill is cut once a frame, not twice.
    QMetaObject::invokeMethod(this, &InputRegion::settleCut, Qt::QueuedConnection);
}

void InputRegion::settleCut()
{
    if (!m_waiting && m_ownCut && m_window && m_window->handle())
        setCut(m_shown, {});
}

void InputRegion::setCut(const std::vector<nl::region::Band> &shape, const std::vector<nl::region::Band> &also)
{
    const std::vector<nl::region::Band> extra = also == shape ? std::vector<nl::region::Band>() : also;
    if (shape == m_cut && extra == m_cutAlso)
        return;
    HRGN region = regionOf(shape);
    if (!region)
        return;
    if (!extra.empty()) {
        if (HRGN more = regionOf(extra)) {
            CombineRgn(region, region, more, RGN_OR);
            DeleteObject(more);
        }
    }
    // No redraw: what's inside the cut is already drawn. The window owns
    // the region from here on.
    if (!SetWindowRgn(reinterpret_cast<HWND>(m_window->winId()), region, FALSE)) {
        DeleteObject(region);
        return;
    }
    m_cut = shape;
    m_cutAlso = extra;
}

void InputRegion::dropCut()
{
    if (!m_ownCut)
        return;
    m_ownCut = false;
    m_waiting = false;
    m_frameWait.stop();
    m_shown.clear();
    m_want.clear();
    m_cut.clear();
    m_cutAlso.clear();
    if (m_window && m_window->handle())
        SetWindowRgn(reinterpret_cast<HWND>(m_window->winId()), nullptr, FALSE);
}
#endif
