// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QtCore/QObject>
#include <QtCore/QPointer>
#include <QtCore/QRectF>
#include <QtCore/QTimer>
#include <QtGui/QRegion>
#include <QtGui/QWindow>
#include <QtQml/qqmlregistration.h>

// The part of a floating window that takes the pointer. Clicks anywhere else
// go to the windows under it, as if it weren't there (#840).
//
// On Windows, X11 and Wayland this is the window's mask (a window region, an
// X shape, a Wayland input region). macOS ignores the mask for clicks, so
// there the window ignores the mouse while the pointer is outside `rect`.
class InputRegion : public QObject
{
    Q_OBJECT
    QML_ELEMENT

    Q_PROPERTY(QWindow *window READ window WRITE setWindow NOTIFY windowChanged)
    // In the window's own coordinates. Empty means the whole window.
    Q_PROPERTY(QRectF rect READ rect WRITE setRect NOTIFY rectChanged)

public:
    explicit InputRegion(QObject *parent = nullptr);
    ~InputRegion() override;

    QWindow *window() const { return m_window; }
    void setWindow(QWindow *window);
    QRectF rect() const { return m_rect; }
    void setRect(const QRectF &rect);

signals:
    void windowChanged();
    void rectChanged();

protected:
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    QRegion region() const;
    void apply();
#ifdef Q_OS_MACOS
    void followPointer();
    QTimer m_pointerTimer;
#endif

    QPointer<QWindow> m_window;
    QRectF m_rect;
};
