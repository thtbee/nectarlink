// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#pragma once

#include <QtCore/QObject>
#include <QtCore/QPointer>
#include <QtCore/QRectF>
#include <QtCore/QTimer>
#include <QtGui/QRegion>
#include <QtGui/QWindow>
#include <QtQml/qqmlregistration.h>

#ifdef Q_OS_WIN
#include "pill_region.h"

#include <vector>
#endif

// The part of a floating window that takes the pointer. Clicks anywhere else
// go to the windows under it, as if it weren't there (#840).
//
// On Windows, X11 and Wayland this is the window's mask (a window region, an
// X shape, a Wayland input region). macOS ignores the mask for clicks, so
// there the window ignores the mouse while the pointer is outside `rect`.
//
// A window region also cuts what the window shows, which is what `radius` is
// for: with it the region is that rounded rectangle, so nothing of the window
// outside it can show, even on a PC that draws a window's clear parts black.
// On Windows that rounded cut is made in the screen's own pixels with room
// for the shape's antialiased edge, and it never makes the window redraw
// (#1349): see InputRegion::cutTo.
class InputRegion : public QObject
{
    Q_OBJECT
    QML_ELEMENT

    Q_PROPERTY(QWindow *window READ window WRITE setWindow NOTIFY windowChanged)
    // In the window's own coordinates. Empty means the whole window.
    Q_PROPERTY(QRectF rect READ rect WRITE setRect NOTIFY rectChanged)
    // Rounds the corners of `rect`; 0 keeps it a plain rectangle.
    Q_PROPERTY(qreal radius READ radius WRITE setRadius NOTIFY radiusChanged)

public:
    explicit InputRegion(QObject *parent = nullptr);
    ~InputRegion() override;

    QWindow *window() const { return m_window; }
    void setWindow(QWindow *window);
    QRectF rect() const { return m_rect; }
    void setRect(const QRectF &rect);
    qreal radius() const { return m_radius; }
    void setRadius(qreal radius);

signals:
    void windowChanged();
    void rectChanged();
    void radiusChanged();

protected:
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    QRegion region() const;
    void apply();
#ifdef Q_OS_MACOS
    void followPointer();
    void watchPointer(bool on);
    void *m_pointerWatch = nullptr;
    QTimer m_pointerTimer;
    int m_lastIgnore = -1; // -1 unknown, 0 false, 1 true
#endif
#ifdef Q_OS_WIN
    void cutTo(const std::vector<nl::region::Band> &want);
    void framePresented();
    void settleCut();
    void setCut(const std::vector<nl::region::Band> &shape, const std::vector<nl::region::Band> &also);
    void dropCut();
    // The cut the frame on screen needs, the one asked for, and what the
    // window has now (`m_cut`, together with `m_cutAlso`).
    std::vector<nl::region::Band> m_shown;
    std::vector<nl::region::Band> m_want;
    std::vector<nl::region::Band> m_cut;
    std::vector<nl::region::Band> m_cutAlso;
    // Whether the window has our own cut (not Qt's mask) and whether a frame
    // with the shape asked for is still to come.
    bool m_ownCut = false;
    bool m_waiting = false;
    QTimer m_frameWait;
#endif

    QPointer<QWindow> m_window;
    QRectF m_rect;
    qreal m_radius = 0;
};
