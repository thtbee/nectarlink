// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

// How the app draws: with the graphics card, or with the processor when the
// card's driver gives Qt nothing to draw with, as after a driver update
// without a restart (#1838). Qt settles that with the first window and can't
// change it later, so the app opens again for it (core_stop.rs).
//
// Nothing is tried ahead of time: that would open the graphics card at every
// start, also in the tray, and keep a laptop's second one awake (#1179).
#include "app_helpers.h"

#include <QtCore/QEvent>
#include <QtGui/QGuiApplication>
#include <QtQuick/QQuickWindow>

// core_stop.rs: opens the app again, drawn by the processor. False when it can't.
extern "C" bool nectarlink_cant_draw();

namespace {
// Hears it from every window, Qt's own pop-ups too. A window says it's about
// to show before it first draws.
class DrawingWatch final : public QObject
{
public:
    using QObject::QObject;

protected:
    bool eventFilter(QObject *watched, QEvent *event) override
    {
        if (event->type() == QEvent::Show) {
            if (auto *window = qobject_cast<QQuickWindow *>(watched); window && !window->property(kWatched).toBool()) {
                window->setProperty(kWatched, true);
                // With nobody listening, Qt ends the app at this point.
                connect(window, &QQuickWindow::sceneGraphError, this,
                        [](QQuickWindow::SceneGraphError, const QString &message) {
                            if (!nectarlink_cant_draw())
                                qFatal("%s", qPrintable(message));
                        });
            }
        }
        return QObject::eventFilter(watched, event);
    }

private:
    static constexpr const char *kWatched = "_nl_drawing_watched";
};
} // namespace

void choose_drawing(bool without_card)
{
    if (without_card) {
        QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
        return;
    }
#ifndef _WIN32
    // On Windows, Qt goes over to Windows' own renderer by itself.
    qGuiApp->installEventFilter(new DrawingWatch(qGuiApp));
#endif
}
