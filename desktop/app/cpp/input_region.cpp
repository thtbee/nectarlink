// SPDX-License-Identifier: GPL-3.0-or-later
#include "input_region.h"

#include <QtGui/QPainterPath>
#include <QtGui/QPlatformSurfaceEvent>

#ifdef Q_OS_MACOS
#include <QtGui/QCursor>
#include <QtGui/QGuiApplication>

// mac_window.mm.
extern "C" void nl_mac_set_ignores_mouse_events(void *view, bool ignore);
#endif

InputRegion::InputRegion(QObject *parent)
    : QObject(parent)
{
#ifdef Q_OS_MACOS
    // Often enough that the pill takes the pointer as it arrives.
    m_pointerTimer.setInterval(40);
    connect(&m_pointerTimer, &QTimer::timeout, this, &InputRegion::followPointer);
#endif
}

InputRegion::~InputRegion() = default;

void InputRegion::setWindow(QWindow *window)
{
    if (m_window == window)
        return;
    if (m_window) {
        m_window->removeEventFilter(this);
        disconnect(m_window, nullptr, this, nullptr);
        m_window->setMask(QRegion());
    }
    m_window = window;
    if (m_window) {
        // A window made again (Qt does that for some flag changes) starts
        // without a mask.
        m_window->installEventFilter(this);
#ifdef Q_OS_MACOS
        connect(m_window, &QWindow::visibleChanged, this, &InputRegion::apply);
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
        m_window->setMask(region());
    }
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
    const QRegion wanted = region();
    if (m_window->mask() != wanted)
        m_window->setMask(wanted);
#ifdef Q_OS_MACOS
    const bool follow = m_window->isVisible() && !wanted.isEmpty();
    if (follow && !m_pointerTimer.isActive()) {
        m_lastIgnore = -1;
        m_pointerTimer.start();
        followPointer();
    } else if (!follow && m_pointerTimer.isActive()) {
        m_pointerTimer.stop();
        m_lastIgnore = -1;
        if (m_window->handle())
            nl_mac_set_ignores_mouse_events(reinterpret_cast<void *>(m_window->winId()),
                m_window->flags().testFlag(Qt::WindowTransparentForInput));
    }
#endif
}

#ifdef Q_OS_MACOS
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
