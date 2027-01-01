// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// How long nothing in the app has moved, for work that would show as a hitch
// in a movement (qml/components/QuietCollect.qml). The animation pacer says
// when an animation moves and VideoView when a video does; a window that
// moves, changes size or has just opened counts too, and so do the wheel,
// touch and a mouse button held down. What ticks on a plain timer, such as
// Hive's comb, doesn't: it goes on for as long as the window is in front, and
// one of its slow steps coming late can't be seen. Without the pacer nobody
// says what draws, so every frame in any window counts.
#include "app_helpers_internal.h"

#include <QtCore/QElapsedTimer>
#include <QtCore/QSet>

#include <algorithm>
#include <limits>

namespace {

// Since something last moved. GUI thread.
QElapsedTimer &sinceMoved()
{
    static QElapsedTimer timer;
    return timer;
}

class Stillness final : public QObject
{
public:
    explicit Stillness(QObject *parent)
        : QObject(parent)
    {
        sinceMoved().start();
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
            note_movement();
        return int32_t((std::min)(sinceMoved().elapsed(), qint64((std::numeric_limits<int32_t>::max)())));
    }

protected:
    bool eventFilter(QObject *watched, QEvent *event) override
    {
        switch (event->type()) {
        case QEvent::Show:
        case QEvent::Resize:
        case QEvent::Wheel:
        case QEvent::TouchBegin:
        case QEvent::TouchUpdate:
        case QEvent::NativeGesture:
            note_movement();
            break;
        default:
            break;
        }
        return QObject::eventFilter(watched, event);
    }

private:
    void follow(QQuickWindow *window)
    {
        followed_.insert(window);
        connect(window, &QObject::destroyed, this, [this](QObject *gone) { followed_.remove(gone); });
        // Not direct: with the threaded render loop, frames come from another
        // thread.
        connect(window, &QQuickWindow::frameSwapped, this, [] {
            if (!animations_paced())
                note_movement();
        });
        connect(window, &QWindow::xChanged, this, [] { note_movement(); });
        connect(window, &QWindow::yChanged, this, [] { note_movement(); });
        window->installEventFilter(this);
        if (window->isVisible())
            note_movement();
    }

    QSet<QObject *> followed_;
};
} // namespace

void note_movement()
{
    sinceMoved().start();
}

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
