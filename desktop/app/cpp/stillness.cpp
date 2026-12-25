// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// How long nothing in the app has moved, for work that would show as a hitch
// in a movement (qml/components/QuietCollect.qml). Animations, scrolling and
// dragging all draw frames, so a frame in any window counts, and so do a
// window that moves or has just opened and a mouse button held down.
#include "app_helpers_internal.h"

#include <QtCore/QElapsedTimer>
#include <QtCore/QSet>

#include <algorithm>
#include <limits>

namespace {

class Stillness final : public QObject
{
public:
    explicit Stillness(QObject *parent)
        : QObject(parent)
    {
        moved_.start();
    }

    int32_t ms()
    {
        const QWindowList windows = QGuiApplication::topLevelWindows();
        for (QWindow *window : windows) {
            auto *quick = qobject_cast<QQuickWindow *>(window);
            if (quick && !followed_.contains(quick))
                follow(quick);
        }
        if (QGuiApplication::mouseButtons() != Qt::NoButton)
            moved_.start();
        return int32_t((std::min)(moved_.elapsed(), qint64((std::numeric_limits<int32_t>::max)())));
    }

private:
    void follow(QQuickWindow *window)
    {
        followed_.insert(window);
        connect(window, &QObject::destroyed, this, [this](QObject *gone) { followed_.remove(gone); });
        const auto moved = [this] { moved_.start(); };
        // Not direct: with the threaded render loop, frames come from another
        // thread.
        connect(window, &QQuickWindow::frameSwapped, this, moved);
        connect(window, &QWindow::xChanged, this, moved);
        connect(window, &QWindow::yChanged, this, moved);
        if (window->isVisible())
            moved_.start();
    }

    QElapsedTimer moved_;
    QSet<QObject *> followed_;
};
} // namespace

int32_t still_for_ms()
{
    static QPointer<Stillness> stillness;
    if (!stillness) {
        if (!qGuiApp || QCoreApplication::closingDown())
            return 0;
        stillness = new Stillness(qGuiApp);
    }
    return stillness->ms();
}

bool qml_collects_at_once()
{
    return qgetenv("QV4_GC_TIMELIMIT") == "0";
}
