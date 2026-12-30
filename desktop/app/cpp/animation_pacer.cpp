// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// Steps QML's animations once per frame of the screen. The basic render loop
// (frame_log.cpp) has no animation driver of its own, so Qt steps animations
// on a fixed 16 ms timer: about 62 steps a second on any screen. With this
// one, the window in front leads: every frame it presents moves all
// animations on, and asks that window for the next frame. Nothing runs, and
// nothing is drawn, while no animation does.
#include "app_helpers_internal.h"
#include "frame_stats.h"

#include <QtCore/QAnimationDriver>
#include <QtCore/QBasicTimer>
#include <QtCore/QElapsedTimer>
#include <QtCore/QSet>
#include <QtCore/QTimerEvent>
#include <QtGui/QScreen>

namespace {

// GUI thread.
std::uint64_t &steps()
{
    static std::uint64_t count = 0;
    return count;
}

class AnimationPacer final : public QAnimationDriver
{
public:
    explicit AnimationPacer(QObject *parent)
        : QAnimationDriver(parent)
    {
        clock_.start();
    }

protected:
    void start() override
    {
        QAnimationDriver::start();
        leader_.clear();
        lastStepMs_ = -1.0;
        askForNext();
    }

    void stop() override
    {
        fallback_.stop();
        QAnimationDriver::stop();
    }

    // The leader presented nothing in time (hidden behind something, or
    // minimized), or the step was held back below.
    void timerEvent(QTimerEvent *event) override
    {
        if (event->timerId() == fallback_.timerId())
            step();
        else
            QAnimationDriver::timerEvent(event);
    }

private:
    static bool showing(const QQuickWindow *window)
    {
        return window && window->isVisible() && window->isExposed() && window->visibility() != QWindow::Minimized;
    }

    // The window in front; otherwise the one that leads already, the last one
    // that drew, or any that shows.
    QQuickWindow *pickLeader()
    {
        QQuickWindow *any = nullptr;
        const QWindowList windows = QGuiApplication::topLevelWindows();
        for (QWindow *window : windows) {
            auto *quick = qobject_cast<QQuickWindow *>(window);
            if (!quick)
                continue;
            follow(quick);
            if (!any && showing(quick))
                any = quick;
        }
        auto *front = qobject_cast<QQuickWindow *>(QGuiApplication::focusWindow());
        for (QQuickWindow *window : { front, leader_.data(), lastDrawn_.data() }) {
            if (showing(window))
                return window;
        }
        return any;
    }

    void follow(QQuickWindow *window)
    {
        if (followed_.contains(window))
            return;
        followed_.insert(window);
        connect(window, &QObject::destroyed, this, [this](QObject *gone) { followed_.remove(gone); });
        connect(window, &QQuickWindow::frameSwapped, this, [this, window] { presented(window); },
                Qt::DirectConnection);
    }

    void presented(QQuickWindow *window)
    {
        lastDrawn_ = window;
        if (!isRunning() || stepPosted_ || window != leader_)
            return;
        // Not from inside the render loop, which is still using the window: a
        // step can close it.
        stepPosted_ = true;
        QMetaObject::invokeMethod(this, [this] {
            stepPosted_ = false;
            step();
        }, Qt::QueuedConnection);
    }

    double refreshHz() const
    {
        const QScreen *screen = leader_ ? leader_->screen() : QGuiApplication::primaryScreen();
        return screen ? screen->refreshRate() : 60.0;
    }

    void step()
    {
        if (!isRunning())
            return;
        // A window that is covered presents without waiting for the screen:
        // steps then come from the timer, still no faster than the screen.
        const double now = double(clock_.nsecsElapsed()) / 1e6;
        const double early = nl::frames::stepHoldMs(refreshHz(), lastStepMs_ < 0.0 ? -1.0 : now - lastStepMs_);
        if (early > 0.0) {
            fallback_.start((std::max)(1, int(std::ceil(early))), Qt::PreciseTimer, this);
            return;
        }
        lastStepMs_ = now;
        // It runs only while an animation does: QML's timers pause it.
        note_movement();
        ++steps();
        advance();
        if (isRunning())
            askForNext();
    }

    void askForNext()
    {
        leader_ = pickLeader();
        if (leader_)
            leader_->update();
        fallback_.start(nl::frames::stepFallbackMs(refreshHz(), !leader_.isNull()), Qt::PreciseTimer, this);
    }

    QElapsedTimer clock_;
    QBasicTimer fallback_;
    QPointer<QQuickWindow> leader_;
    QPointer<QQuickWindow> lastDrawn_;
    QSet<QObject *> followed_;
    double lastStepMs_ = -1.0;
    bool stepPosted_ = false;
};

QPointer<AnimationPacer> &pacer()
{
    static QPointer<AnimationPacer> driver;
    return driver;
}

// Qt's own timer takes running animations over.
void dropPacer()
{
    if (AnimationPacer *driver = pacer().data()) {
        driver->uninstall();
        delete driver;
    }
}
} // namespace

std::uint64_t animation_steps()
{
    return steps();
}

bool animations_paced()
{
    return !pacer().isNull();
}

void pace_animations(bool on)
{
    QCoreApplication *app = QCoreApplication::instance();
    if (!app || QCoreApplication::closingDown())
        return;
    // For measuring: "0" or "1" wins over the setting. Qt's other render loops
    // bring a driver of their own, and a fixed step is Qt's own test mode.
    if (qEnvironmentVariableIsSet("NECTARLINK_ANIMATION_PACER"))
        on = qgetenv("NECTARLINK_ANIMATION_PACER") != "0";
    if (qgetenv("QSG_RENDER_LOOP") != "basic" || qEnvironmentVariableIsSet("QSG_FIXED_ANIMATION_STEP"))
        on = false;
    if (on == !pacer().isNull())
        return;
    if (on) {
        pacer() = new AnimationPacer(app);
        pacer()->install();
        QObject::connect(app, &QCoreApplication::aboutToQuit, pacer().data(), [] { dropPacer(); });
    } else {
        dropPacer();
    }
}
