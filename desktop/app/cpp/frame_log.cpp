// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#include "app_helpers_internal.h"

#include <QtCore/QElapsedTimer>
#ifdef NECTARLINK_QML_DEBUG
#include <QtQml/qqmldebug.h>
#endif
#ifdef __GLIBC__
#include <malloc.h>
#endif
#ifdef __linux__
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <vector>
#ifndef MADV_PAGEOUT
#define MADV_PAGEOUT 21
#endif
#endif

extern "C" void nectarlink_note_qt_fatal(const char *msg, std::size_t len);
#ifdef __linux__
// crash_events.rs: ends the app with a plain line when there's no display to
// open a window on; returns when there is one.
extern "C" void nectarlink_end_without_display(bool x11_refused, bool wayland_refused);
#endif

namespace {
// QSG_RENDER_TIMING, QSG_INFO or NECTARLINK_QT_DEBUG: Qt's debug messages about
// rendering (qt.scenegraph.*) and windows (qt.qpa.*) are kept, so frame
// timings can be read. Every other debug message is dropped, as before.
// Set once in prepare_qt*, before any other thread starts.
bool &keepQtDebug()
{
    static bool keep = false;
    return keep;
}

bool envSwitchOn(const char *name)
{
    return qEnvironmentVariableIsSet(name) && qgetenv(name) != "0";
}

void readQtDebugSwitch()
{
    // Qt turns its categories for these on whenever QSG_RENDER_TIMING or
    // QSG_INFO is set, whatever the value; QT_LOGGING_RULES picks others.
    keepQtDebug() = qEnvironmentVariableIsSet("QSG_RENDER_TIMING") || qEnvironmentVariableIsSet("QSG_INFO")
        || envSwitchOn("NECTARLINK_QT_DEBUG");
}

bool isKeptDebug(QtMsgType type, const QMessageLogContext &ctx)
{
    if (type != QtDebugMsg || !keepQtDebug() || !ctx.category)
        return false;
    return qstrncmp(ctx.category, "qt.scenegraph.", 14) == 0 || qstrncmp(ctx.category, "qt.qpa.", 7) == 0;
}

std::atomic<int> &qmlProblems()
{
    static std::atomic<int> count { 0 };
    return count;
}

// A warning or error from QML: a component that didn't load, a binding or
// a script that failed. Also NativeWindow's, which CI should fail on too.
bool isQmlProblem(QtMsgType type, const QMessageLogContext &ctx, const QString &msg)
{
    if (type != QtWarningMsg && type != QtCriticalMsg && type != QtFatalMsg)
        return false;
    if ((ctx.file && QByteArray(ctx.file).startsWith("qrc:/")) || msg.contains(QStringLiteral("qrc:/"))
        || msg.startsWith(QStringLiteral("NativeWindow:")))
        return true;
#if NECTARLINK_DEV_QML
    // QML loaded with `--qml-from` names its files by file: URLs, and a file
    // missing from (or outside) that folder is reported by the interceptor.
    if (msg.startsWith(QStringLiteral("dev-qml:")))
        return true;
    if (const QString *prefix = devQmlUrlPrefix().load()) {
#ifdef Q_OS_WIN
        constexpr Qt::CaseSensitivity pathCase = Qt::CaseInsensitive;
#else
        constexpr Qt::CaseSensitivity pathCase = Qt::CaseSensitive;
#endif
        return (ctx.file && QString::fromUtf8(ctx.file).startsWith(*prefix, pathCase))
            || msg.contains(*prefix, pathCase);
    }
#endif
    return false;
}

// `--ui-check`: messages go to stderr, not the log file, and QML problems
// are counted.
void uiCheckMessageHandler(QtMsgType type, const QMessageLogContext &ctx, const QString &msg)
{
    if (type == QtDebugMsg && !isKeptDebug(type, ctx))
        return;
    if (isQmlProblem(type, ctx, msg))
        qmlProblems().fetch_add(1);
    if (type == QtDebugMsg) {
        std::fprintf(stderr, "[%d] %s: %s\n", int(type), ctx.category, qUtf8Printable(msg));
    } else {
        std::fprintf(stderr, "[%d] %s (%s:%d)\n", int(type), qUtf8Printable(msg), ctx.file ? ctx.file : "",
                     ctx.line);
    }
    std::fflush(stderr);
}

// The app's logs folder (`<data>/logs`), so a test instance with its own
// data folder doesn't write into the installed app's.
QString &qmlLogDir()
{
    static QString dir;
    return dir;
}

#ifdef __linux__
// Started where there's no display (over SSH, from a service), Qt says it
// reached none and then ends the app as if it had crashed. That's no crash:
// it ends with a line that says why instead (#1595).
void endWithoutDisplay(QtMsgType type, const QString &msg)
{
    static std::atomic<bool> x11Refused { false };
    static std::atomic<bool> waylandRefused { false };
    if (type == QtWarningMsg) {
        if (msg.startsWith(QStringLiteral("could not connect to display")))
            x11Refused = true;
        else if (msg.startsWith(QStringLiteral("Failed to create wl_display")))
            waylandRefused = true;
    } else if (type == QtFatalMsg && msg.contains(QStringLiteral("no Qt platform plugin could be initialized"))) {
        nectarlink_end_without_display(x11Refused, waylandRefused);
    }
}
#endif

void qtLogMessageHandler(QtMsgType type, const QMessageLogContext &ctx, const QString &msg)
{
#ifdef __linux__
    endWithoutDisplay(type, msg);
#endif
    // Qt calls qAbort() (`c0000409` on Windows, bypassing exception filters)
    // right after this handler returns for QtFatalMsg; capture the redacted
    // reason and live stack first (#1354).
    if (type == QtFatalMsg) {
        const QByteArray utf8 = msg.toUtf8();
        nectarlink_note_qt_fatal(utf8.constData(), static_cast<std::size_t>(utf8.size()));
    }
    if (type == QtDebugMsg && !isKeptDebug(type, ctx))
        return;
    const QString &dirPath = qmlLogDir();
    if (dirPath.isEmpty())
        return;
    QString line = QDateTime::currentDateTimeUtc().toString(Qt::ISODate) + QStringLiteral(" [")
        + QString::number(int(type)) + QStringLiteral("] ");
    if (type == QtDebugMsg)
        line += QLatin1String(ctx.category) + QStringLiteral(": ") + msg + QLatin1Char('\n');
    else
        line += msg + QStringLiteral(" (") + QLatin1String(ctx.file ? ctx.file : "") + QLatin1Char(':')
            + QString::number(ctx.line) + QStringLiteral(")\n");
    static const QString home = QDir::homePath();
    if (home.size() > 1) {
#ifdef Q_OS_WIN
        line.replace(home, QStringLiteral("~"), Qt::CaseInsensitive);
        line.replace(QDir::toNativeSeparators(home), QStringLiteral("~"), Qt::CaseInsensitive);
#else
        line.replace(home, QStringLiteral("~"));
#endif
    }
    constexpr qint64 limit = 2 * 1024 * 1024;
    const QByteArray bytes = line.toUtf8();
    if (bytes.size() > limit)
        return;

    // The render and GUI threads share one handle, including at rollover.
    static std::mutex lock;
    static QFile *held = nullptr; // open until the process ends
    const std::lock_guard<std::mutex> guard(lock);
    if (!held) {
        QDir().mkpath(dirPath);
        held = new QFile(dirPath + QStringLiteral("/qml.log"));
    }
    if (!held->isOpen() && !held->open(QIODevice::WriteOnly | QIODevice::Append))
        return;
    if (held->pos() + bytes.size() > limit && !held->resize(0))
        return;
    held->write(bytes);
    held->flush();
}

// NECTARLINK_FRAME_LOG=1: how evenly each window gets new frames, written to
// `<logs>/frames.log` (stderr under --ui-check) every few seconds and at
// exit. Off, none of this is created. Times are from a monotonic clock:
// the intervals between a window's presented frames (frameSwapped) and
// between its animation steps on the GUI thread (afterAnimating). A gap
// longer than the idle limit (250 ms, NECTARLINK_FRAME_LOG_IDLE_MS) is the
// window having nothing to draw, so it's counted as a pause, not a frame.
using FrameClock = std::chrono::steady_clock;
constexpr int kFrameLogPeriodMs = 5000;

qint64 frameClockNs()
{
    return std::chrono::duration_cast<std::chrono::nanoseconds>(FrameClock::now().time_since_epoch()).count();
}

void writeFrameLog(const QString &text)
{
    const QString &dirPath = qmlLogDir();
    if (dirPath.isEmpty()) {
        std::fprintf(stderr, "%s", qUtf8Printable(text));
        std::fflush(stderr);
        return;
    }
    QDir().mkpath(dirPath);
    QFile file(dirPath + QStringLiteral("/frames.log"));
    if (file.open(QIODevice::WriteOnly | QIODevice::Append | QIODevice::Text))
        file.write(text.toUtf8());
}

// One stream of timestamps: a window's frames, or its animation steps.
struct FrameSeries {
    qint64 lastNs = 0;
    nl::frames::Ring ring;
    std::size_t pauses = 0;

    void mark(qint64 ns, double idleMs)
    {
        if (lastNs > 0) {
            const double ms = double(ns - lastNs) / 1e6;
            if (ms > idleMs)
                ++pauses;
            else
                ring.push(float(ms));
        }
        lastNs = ns;
    }
};

// The same stream over the whole run, for the line written at exit.
struct FrameTotals {
    explicit FrameTotals(double idleMs)
        : histogram(idleMs)
    {
    }
    nl::frames::Histogram histogram;
    std::size_t longFrames = 0;
    std::size_t pauses = 0;
    std::size_t dropped = 0;
};

QString frameNumber(double ms)
{
    return QString::number(ms, 'f', 1);
}

QString frameStats(std::size_t n, double p50, double p95, double p99, double longest, std::size_t longFrames,
                   std::size_t pauses, std::size_t dropped)
{
    QString s = QStringLiteral("n=%1 p50=%2 p95=%3 p99=%4 max=%5 long=%6 pauses=%7")
                    .arg(n)
                    .arg(frameNumber(p50), frameNumber(p95), frameNumber(p99), frameNumber(longest))
                    .arg(longFrames)
                    .arg(pauses);
    if (dropped > 0)
        s += QStringLiteral(" dropped=%1").arg(dropped);
    return s;
}

class WindowFrameLog final : public QObject
{
public:
    WindowFrameLog(QQuickWindow *window, QString name, double idleMs)
        : QObject(window)
        , window_(window)
        , name_(std::move(name))
        , idleMs_(idleMs)
        , frameTotals_(idleMs)
        , tickTotals_(idleMs)
    {
        updateRefresh();
        // Direct: with the threaded render loop, frameSwapped comes on the
        // render thread, and a queued stamp would be late.
        connect(window, &QQuickWindow::frameSwapped, this, [this] { mark(frames_); }, Qt::DirectConnection);
        connect(window, &QQuickWindow::afterAnimating, this, [this] { mark(ticks_); }, Qt::DirectConnection);
    }

    ~WindowFrameLog() override { writeFinal(); }

    QQuickWindow *window() const { return window_; }

    // Hidden, the window draws nothing: the time until it shows again isn't a frame.
    void restart()
    {
        const std::lock_guard<std::mutex> guard(lock_);
        frames_.lastNs = 0;
        ticks_.lastNs = 0;
    }

    // The lines since the last write, empty when the window drew nothing.
    QString takePeriod(const QString &time)
    {
        if (finished_)
            return {};
        updateRefresh();
        std::size_t framePauses = 0, tickPauses = 0, frameDropped = 0, tickDropped = 0;
        {
            const std::lock_guard<std::mutex> guard(lock_);
            frameDropped = frames_.ring.drain(frameSamples_);
            tickDropped = ticks_.ring.drain(tickSamples_);
            framePauses = std::exchange(frames_.pauses, 0);
            tickPauses = std::exchange(ticks_.pauses, 0);
        }
        if (frameSamples_.empty() && tickSamples_.empty() && framePauses == 0 && tickPauses == 0)
            return {};
        const QString frames = addPeriod(frameSamples_, framePauses, frameDropped, frameTotals_);
        const QString ticks = addPeriod(tickSamples_, tickPauses, tickDropped, tickTotals_);
        return QStringLiteral("%1 %2 %3Hz frames %4 | ticks %5\n")
            .arg(time, name_, QString::number(refreshHz_, 'f', 0), frames, ticks);
    }

    // The last period and the whole run, once.
    QString finish(const QString &time)
    {
        QString out = takePeriod(time);
        if (finished_)
            return out;
        finished_ = true;
        if (frameTotals_.histogram.count() == 0 && tickTotals_.histogram.count() == 0)
            return out;
        out += QStringLiteral("%1 %2 %3Hz session frames %4 | ticks %5\n")
                   .arg(time, name_, QString::number(refreshHz_, 'f', 0), totals(frameTotals_), totals(tickTotals_));
        return out;
    }

private:
    void mark(FrameSeries &series)
    {
        const qint64 now = frameClockNs();
        const std::lock_guard<std::mutex> guard(lock_);
        series.mark(now, idleMs_);
    }

    void writeFinal()
    {
        const QString text = finish(QDateTime::currentDateTimeUtc().toString(Qt::ISODate));
        if (!text.isEmpty())
            writeFrameLog(text);
    }

    void updateRefresh()
    {
        if (window_ && window_->screen() && window_->screen()->refreshRate() >= 1.0)
            refreshHz_ = window_->screen()->refreshRate();
    }

    QString addPeriod(std::vector<float> &samples, std::size_t pauses, std::size_t dropped, FrameTotals &totals)
    {
        const nl::frames::Summary s = nl::frames::summarize(samples, refreshHz_);
        for (float ms : samples)
            totals.histogram.add(ms);
        totals.longFrames += s.longFrames;
        totals.pauses += pauses;
        totals.dropped += dropped;
        return frameStats(s.frames, s.p50, s.p95, s.p99, s.longest, s.longFrames, pauses, dropped);
    }

    static QString totals(const FrameTotals &t)
    {
        const nl::frames::Histogram &h = t.histogram;
        return frameStats(std::size_t(h.count()), h.percentile(0.50), h.percentile(0.95), h.percentile(0.99),
                          h.longest(), t.longFrames, t.pauses, t.dropped);
    }

    QPointer<QQuickWindow> window_;
    const QString name_;
    const double idleMs_;
    double refreshHz_ = 60.0;
    bool finished_ = false;
    std::mutex lock_;
    FrameSeries frames_;
    FrameSeries ticks_;
    // GUI thread only.
    FrameTotals frameTotals_;
    FrameTotals tickTotals_;
    std::vector<float> frameSamples_;
    std::vector<float> tickSamples_;
};

// One line for each switch between the main window's pages (PageHost.qml): how
// long until the click showed, until the new page did, and every frame of the
// movement. No idle limit here: a page that takes 300 ms to build is a gap of that.
class SwitchLog
{
public:
    void frame()
    {
        const std::lock_guard<std::mutex> guard(lock_);
        if (!on_)
            return;
        switch_.frames.push_back(sinceClick());
        switch_.work.push_back(work_);
        work_ = 0.0;
    }

    // A frame's work begins, and is done but for the wait for the screen.
    void begin() { beganNs_ = frameClockNs(); }
    void recorded() { work_ = double(frameClockNs() - beganNs_) / 1e6; }

    // The line, once the switch has settled.
    QString mark(const QString &phase, const QString &pages, double refreshHz)
    {
        const std::lock_guard<std::mutex> guard(lock_);
        if (phase == QLatin1String("click")) {
            on_ = true;
            clickNs_ = frameClockNs();
            pages_ = pages;
            switch_ = {};
            return {};
        }
        if (!on_)
            return {};
        const double now = sinceClick();
        if (phase == QLatin1String("build"))
            switch_.build = now;
        else if (phase == QLatin1String("built"))
            switch_.built = now;
        else if (phase == QLatin1String("step"))
            switch_.step = now;
        else if (phase == QLatin1String("end"))
            switch_.end = now;
        if (phase != QLatin1String("settled"))
            return {};
        on_ = false;
        const nl::frames::PageSwitchSummary s = nl::frames::summarizeSwitch(switch_, refreshHz);
        return QStringLiteral("switch %1 %2 rail=%3 build=%4 new=%5 move n=%6 max=%7 long=%8 gap=%9 ")
                   .arg(pages_, switch_.build >= 0.0 ? QStringLiteral("built") : QStringLiteral("kept"),
                        frameNumber(s.rail), frameNumber(s.build), frameNumber(s.shown))
                   .arg(s.fadeFrames)
                   .arg(frameNumber(s.longest))
                   .arg(s.longFrames)
                   .arg(frameNumber(s.gap))
            + QStringLiteral("work=%1 heavy=%2 settled=%3\n")
                  .arg(frameNumber(s.work), frameNumber(s.heavy), frameNumber(now));
    }

private:
    double sinceClick() const { return double(frameClockNs() - clickNs_) / 1e6; }

    std::mutex lock_;
    bool on_ = false;
    qint64 clickNs_ = 0;
    // The thread that draws only.
    qint64 beganNs_ = 0;
    double work_ = 0.0;
    QString pages_;
    nl::frames::PageSwitch switch_;
};

// Finds every Qt Quick window as it first shows and gives it a WindowFrameLog.
class FrameLogger final : public QObject
{
public:
    explicit FrameLogger(QCoreApplication *app)
        : QObject(app)
    {
        bool ok = false;
        const int idle = qEnvironmentVariableIntValue("NECTARLINK_FRAME_LOG_IDLE_MS", &ok);
        idleMs_ = ok ? std::clamp(idle, 50, 2000) : 250;
        timer_.setInterval(kFrameLogPeriodMs);
        connect(&timer_, &QTimer::timeout, this, &FrameLogger::writeAll);
        connect(app, &QCoreApplication::aboutToQuit, this, &FrameLogger::finishAll);
        restTimer_.setSingleShot(true);
        restTimer_.setInterval(kRestAfterMs);
        connect(&restTimer_, &QTimer::timeout, this, [this] {
            restSteps_ = animation_steps();
            restSince_.start();
        });
        app->installEventFilter(this);
        const QByteArray loop = qgetenv("QSG_RENDER_LOOP");
        writeFrameLog(QStringLiteral("# %1 frame log: Qt %2, render loop %3, long = over 1.5 refresh "
                                     "intervals, pause = over %4 ms (ms, every %5 s)\n")
                          .arg(QDateTime::currentDateTimeUtc().toString(Qt::ISODate),
                               QString::fromLatin1(qVersion()),
                               loop.isEmpty() ? QStringLiteral("default") : QString::fromLatin1(loop))
                          .arg(int(idleMs_))
                          .arg(kFrameLogPeriodMs / 1000));
    }

    void markSwitch(const QString &phase, const QString &pages)
    {
        if (phase == QLatin1String("click"))
            writeRest();
        const QScreen *screen = mainWindow_ ? mainWindow_->screen() : nullptr;
        const QString line = switches_.mark(phase, pages, screen ? screen->refreshRate() : 60.0);
        if (!line.isEmpty())
            writeFrameLog(QDateTime::currentDateTimeUtc().toString(Qt::ISODate) + QLatin1Char(' ') + line);
        // A moment later all is at rest: from then to the next click, nothing
        // may be animated.
        if (phase == QLatin1String("settled"))
            restTimer_.start();
    }

protected:
    bool eventFilter(QObject *watched, QEvent *event) override
    {
        const QEvent::Type type = event->type();
        if (type == QEvent::Show || type == QEvent::Hide) {
            if (auto *window = qobject_cast<QQuickWindow *>(watched)) {
                if (type == QEvent::Show)
                    attach(window);
                else if (WindowFrameLog *log = find(window))
                    log->restart();
            }
        }
        return QObject::eventFilter(watched, event);
    }

private:
    void writeRest()
    {
        const bool resting = restSince_.isValid();
        if (resting && restSince_.elapsed() >= kRestAtLeastMs) {
            writeFrameLog(QStringLiteral("%1 rest steps=%2 for=%3\n")
                              .arg(QDateTime::currentDateTimeUtc().toString(Qt::ISODate))
                              .arg(animation_steps() - restSteps_)
                              .arg(restSince_.elapsed()));
        }
        restSince_.invalidate();
        restTimer_.stop();
    }

    WindowFrameLog *find(QQuickWindow *window)
    {
        logs_.removeIf([](const QPointer<WindowFrameLog> &log) { return log.isNull(); });
        for (const QPointer<WindowFrameLog> &log : std::as_const(logs_)) {
            if (log->window() == window)
                return log;
        }
        return nullptr;
    }

    void attach(QQuickWindow *window)
    {
        if (WindowFrameLog *log = find(window)) {
            log->restart();
            return;
        }
        // The QML type ("MainWindow"), not the title, which can name a phone.
        QString name = QString::fromLatin1(window->metaObject()->className());
        if (const qsizetype cut = name.indexOf(QLatin1String("_QML")); cut > 0)
            name.truncate(cut);
        if (name == QLatin1String("MainWindow")) {
            mainWindow_ = window;
            connect(window, &QQuickWindow::afterAnimating, this, [this] { switches_.begin(); }, Qt::DirectConnection);
            connect(window, &QQuickWindow::afterRenderPassRecording, this, [this] { switches_.recorded(); },
                    Qt::DirectConnection);
            connect(window, &QQuickWindow::frameSwapped, this, [this] { switches_.frame(); }, Qt::DirectConnection);
        }
        const int seen = ++seen_[name];
        if (seen > 1)
            name += QStringLiteral("#%1").arg(seen);
        logs_.append(new WindowFrameLog(window, name, idleMs_));
        if (!timer_.isActive())
            timer_.start();
    }

    void writeAll()
    {
        const QString time = QDateTime::currentDateTimeUtc().toString(Qt::ISODate);
        QString text;
        for (const QPointer<WindowFrameLog> &log : std::as_const(logs_)) {
            if (log)
                text += log->takePeriod(time);
        }
        if (!text.isEmpty())
            writeFrameLog(text);
    }

    void finishAll()
    {
        timer_.stop();
        writeRest();
        const QString time = QDateTime::currentDateTimeUtc().toString(Qt::ISODate);
        QString text;
        for (const QPointer<WindowFrameLog> &log : std::as_const(logs_)) {
            if (log)
                text += log->finish(time);
        }
        if (!text.isEmpty())
            writeFrameLog(text);
    }

    // After a switch has settled; Settings builds its other sections then.
    static constexpr int kRestAfterMs = 250;
    static constexpr qint64 kRestAtLeastMs = 100;

    double idleMs_ = 250.0;
    QTimer timer_;
    QTimer restTimer_;
    QElapsedTimer restSince_;
    std::uint64_t restSteps_ = 0;
    QList<QPointer<WindowFrameLog>> logs_;
    QHash<QString, int> seen_;
    QPointer<QQuickWindow> mainWindow_;
    SwitchLog switches_;
};

QPointer<FrameLogger> &frameLogger()
{
    static QPointer<FrameLogger> logger;
    return logger;
}

// Runs from the QApplication constructor (qAddPreRoutine): Qt's documented
// place for a tool that filters the application's events.
void startFrameLogger()
{
    if (QCoreApplication *app = QCoreApplication::instance())
        frameLogger() = new FrameLogger(app);
}

void startFrameLoggerIfAsked()
{
    if (envSwitchOn("NECTARLINK_FRAME_LOG"))
        qAddPreRoutine(startFrameLogger);
}

#ifdef __linux__
bool startsWith(const std::string &s, const char *prefix)
{
    const std::size_t n = std::strlen(prefix);
    return s.size() >= n && s.compare(0, n, prefix) == 0;
}

bool endsWith(const std::string &s, const char *suffix)
{
    const std::size_t n = std::strlen(suffix);
    return s.size() >= n && s.compare(s.size() - n, n, suffix) == 0;
}

bool hasVmFlag(const std::string &flags, const char *flag)
{
    const std::size_t len = std::strlen(flag);
    std::size_t pos = 0;
    while (pos < flags.size()) {
        while (pos < flags.size()
               && (flags[pos] == ' ' || flags[pos] == '\t' || flags[pos] == '\r' || flags[pos] == '\n'))
            ++pos;
        if (pos >= flags.size())
            break;
        const std::size_t start = pos;
        while (pos < flags.size()
               && flags[pos] != ' ' && flags[pos] != '\t' && flags[pos] != '\r' && flags[pos] != '\n')
            ++pos;
        if (pos - start == len && flags.compare(start, len, flag) == 0)
            return true;
    }
    return false;
}

// Release clean read-only file-backed pages (instant fault-in from page cache)
// and hint cold private heap/anonymous/JSGCHeap pages out to swap/zram once
// every window is closed. Parse /proc/self/smaps fully and close it before
// issuing any madvise call.
void trim_linux_working_set()
{
    struct VmaRange {
        std::uintptr_t start;
        std::size_t len;
        int advice;
    };
    struct CurrentVma {
        bool valid = false;
        unsigned long long start = 0;
        unsigned long long end = 0;
        unsigned long long inode = 0;
        std::string perms;
        std::string path;
        unsigned long long rssKb = 0;
        unsigned long long anonKb = 0;
        unsigned long long privDirtyKb = 0;
        unsigned long long sharedDirtyKb = 0;
        std::string vmFlags;
    };

    std::FILE *fp = std::fopen("/proc/self/smaps", "r");
    if (!fp)
        return;

    std::vector<VmaRange> ranges;
    ranges.reserve(256);
    CurrentVma cur;

    auto flush = [&]() {
        if (!cur.valid || cur.rssKb == 0 || cur.end <= cur.start) {
            cur = {};
            return;
        }
        if (hasVmFlag(cur.vmFlags, "io") || hasVmFlag(cur.vmFlags, "pf")
            || hasVmFlag(cur.vmFlags, "lo") || hasVmFlag(cur.vmFlags, "dd")
            || hasVmFlag(cur.vmFlags, "ht")) {
            cur = {};
            return;
        }
        const auto start = static_cast<std::uintptr_t>(cur.start);
        const auto len = static_cast<std::size_t>(cur.end - cur.start);
        if ((cur.perms == "r-xp" || cur.perms == "r--p")
            && cur.inode != 0
            && startsWith(cur.path, "/")
            && !startsWith(cur.path, "/memfd:")
            && !startsWith(cur.path, "/dev/")
            && !endsWith(cur.path, "(deleted)")
            && cur.anonKb == 0 && cur.privDirtyKb == 0 && cur.sharedDirtyKb == 0) {
            ranges.push_back({ start, len, MADV_DONTNEED });
        } else if (cur.perms == "rw-p"
                   && cur.sharedDirtyKb == 0
                   && (cur.path.empty() || cur.path == "[heap]"
                       || startsWith(cur.path, "/memfd:JSGCHeap:"))) {
            ranges.push_back({ start, len, MADV_PAGEOUT });
        }
        cur = {};
    };

    char line[4096];
    while (std::fgets(line, sizeof(line), fp)) {
        unsigned long long start = 0;
        unsigned long long end = 0;
        unsigned long long inode = 0;
        char perms[5] = {};
        int offset = 0;
        if (std::sscanf(line, "%llx-%llx %4s %*x %*s %llu%n", &start, &end, perms, &inode, &offset) == 4) {
            flush();
            cur.valid = true;
            cur.start = start;
            cur.end = end;
            cur.inode = inode;
            cur.perms = perms;
            const char *p = line + offset;
            while (*p == ' ' || *p == '\t')
                ++p;
            cur.path = p;
            while (!cur.path.empty() && (cur.path.back() == '\n' || cur.path.back() == '\r' || cur.path.back() == ' '))
                cur.path.pop_back();
            continue;
        }
        if (!cur.valid)
            continue;
        unsigned long long kb = 0;
        if (std::sscanf(line, "Rss: %llu kB", &kb) == 1)
            cur.rssKb = kb;
        else if (std::sscanf(line, "Anonymous: %llu kB", &kb) == 1)
            cur.anonKb = kb;
        else if (std::sscanf(line, "Private_Dirty: %llu kB", &kb) == 1)
            cur.privDirtyKb = kb;
        else if (std::sscanf(line, "Shared_Dirty: %llu kB", &kb) == 1)
            cur.sharedDirtyKb = kb;
        else if (std::strncmp(line, "VmFlags:", 8) == 0)
            cur.vmFlags = line + 8;
    }
    flush();
    std::fclose(fp);

    for (const VmaRange &r : ranges)
        (void)madvise(reinterpret_cast<void *>(r.start), r.len, r.advice);
}
#endif
} // namespace

void mark_page_switch(rust::Str phase, rust::Str pages)
{
    if (FrameLogger *logger = frameLogger().data())
        logger->markSwitch(QString::fromUtf8(phase.data(), static_cast<qsizetype>(phase.size())),
                           QString::fromUtf8(pages.data(), static_cast<qsizetype>(pages.size())));
}

void register_qt_main_thread()
{
    (void)QThread::currentThread();
}

void prepare_qt(rust::Str log_dir)
{
    qmlLogDir() = QString::fromUtf8(log_dir.data(), static_cast<qsizetype>(log_dir.size()));
    readQtDebugSwitch();
    qInstallMessageHandler(qtLogMessageHandler);
    prepare_qt_without_log();
    startFrameLoggerIfAsked();
}

void set_ui_scale(int32_t percent)
{
    if (percent > 100 && percent <= 200 && !qEnvironmentVariableIsSet("QT_SCALE_FACTOR"))
        qputenv("QT_SCALE_FACTOR", QByteArray::number(percent / 100.0));
}

void set_text_render_type(bool native)
{
    QQuickWindow::setTextRenderType(native ? QQuickWindow::NativeTextRendering
                                           : QQuickWindow::QtTextRendering);
}

// The highest screen scale, App size included: what Qt's DirectWrite engine
// reads to decide whether to hint text to whole pixels (#1163).
double app_pixel_ratio()
{
    const auto *app = qobject_cast<QGuiApplication *>(QCoreApplication::instance());
    if (app == nullptr)
        return 1.0;
    const qreal ratio = app->devicePixelRatio();
    return ratio > 0.0 ? double(ratio) : 1.0;
}

void prepare_qt_for_ui_check()
{
    readQtDebugSwitch();
    qInstallMessageHandler(uiCheckMessageHandler);
    prepare_qt_without_log();
    startFrameLoggerIfAsked();
}

int32_t qml_problem_count()
{
    return qmlProblems().load();
}

// What Qt reads from the environment. On Linux main calls it before it starts
// any thread: adding a variable frees glibc's old list of them, and a thread
// that was reading it then (in libXau, or for D-Bus) crashed the start. The
// other calls find it done.
void set_qt_environment()
{
    static bool done = false;
    if (done)
        return;
    done = true;
#ifdef __linux__
    // Prevent transparent huge pages from pinning mostly-empty heap pages.
#ifdef PR_SET_THP_DISABLE
    (void)prctl(PR_SET_THP_DISABLE, 1, 0, 0, 0);
#endif
#ifdef __GLIBC__
    // Bound glibc arenas and return freed memory more readily in the tray.
    if (!qEnvironmentVariableIsSet("MALLOC_ARENA_MAX"))
        (void)mallopt(M_ARENA_MAX, 2);
    if (!qEnvironmentVariableIsSet("MALLOC_TRIM_THRESHOLD_"))
        (void)mallopt(M_TRIM_THRESHOLD, 128 * 1024);
    if (!qEnvironmentVariableIsSet("MALLOC_MMAP_THRESHOLD_"))
        (void)mallopt(M_MMAP_THRESHOLD, 128 * 1024);
#endif
    // Let Linux desktops such as COSMIC provide the file picker through the portal.
    if (!qEnvironmentVariableIsSet("QT_QPA_PLATFORMTHEME"))
        qputenv("QT_QPA_PLATFORMTHEME", "xdgdesktopportal");
#endif
    // With windows that have an alpha channel (prepare_qt_without_log), D3D
    // swap chains are presented with DirectComposition, without which
    // transparent pixels render white (lesson 7 of the Qt + Rust spike:
    // `git show 34985f5bc:spikes/s1-qt-rust/README.md`).
    qputenv("QT_QPA_DISABLE_REDIRECTION_SURFACE", "1");
    // Alpha-buffered windows composite over DWM's Mica, Mica Alt and Acrylic
    // backdrops. On Windows below 150% scale Qt's distance-field text defaults
    // to LCD subpixel antialiasing (dual-source RGB blending), which corrupts
    // alpha and leaves yellow/cyan colour fringes over translucent surfaces.
    // Keep distance-field text greyscale unless overridden.
    if (!qEnvironmentVariableIsSet("QSG_DISTANCEFIELD_ANTIALIASING"))
        qputenv("QSG_DISTANCEFIELD_ANTIALIASING", "gray");
    // One thread renders every window. What Windows needs around the graphics
    // device (the trim when a window closes, the Island's click area) counts
    // on that; memory is about the same with either loop. Animations keep the
    // screen's rate through animation_pacer.cpp.
    // A value set by the user wins, so another loop can be measured
    // without a build (docs/technical/measuring-smoothness.md).
    if (!qEnvironmentVariableIsSet("QSG_RENDER_LOOP"))
        qputenv("QSG_RENDER_LOOP", "basic");
    // With the basic loop, a frame after a resize often waited out the D3D
    // swap chain's latency object (1 s), so dragging a window's edge stalled
    // (a quarter of resize steps took ~1 s; none over 15 ms without it).
    // A value set by the user wins, as above.
    if (!qEnvironmentVariableIsSet("QT_D3D_MAX_FRAME_LATENCY"))
        qputenv("QT_D3D_MAX_FRAME_LATENCY", "0");
    // Before Qt 6.12.2, Qt's DXGI vblank threads could stop sending a window
    // update requests: closing a window after a screen lock left the others
    // frozen on their last frame (QTBUG-152049), and so did moving to another
    // display (QTBUG-152348). Without the threads, a timer drives updates and
    // Present(1) still paces frames to vsync. A value set by the user wins.
    if (QLibraryInfo::version() < QVersionNumber(6, 12, 2)
        && !qEnvironmentVariableIsSet("QT_D3D_NO_VBLANK_THREAD"))
        qputenv("QT_D3D_NO_VBLANK_THREAD", "1");
    // Before Qt 6.12.2, an object that gets another parent while QML's memory
    // is collected in small steps can lose its functions and properties and
    // live on without them (QTBUG-152364): the springs that move Home's cards
    // read stiffness and mass as 0 and answered "kick is not a function".
    // With no time limit it's collected in one go, and nothing can change
    // parent meanwhile. That takes longer at a time, so QuietCollect.qml does
    // it while nothing moves. From Qt 6.12.2 on both do nothing: remove them,
    // and stillness.cpp, once that's the oldest Qt the app is built with.
    // A value set by the user wins.
    if (QLibraryInfo::version() < QVersionNumber(6, 12, 2) && !qEnvironmentVariableIsSet("QV4_GC_TIMELIMIT"))
        qputenv("QV4_GC_TIMELIMIT", "0");
    // Qt's V4 JS engine reserves 2 x QV4_JS_MAX_STACK_SIZE of committed RW
    // memory (8 MB by default). 512 KB per stack (1 MB total) is plenty for
    // UI bindings and saves 7 MB of private commit in the tray.
    qputenv("QV4_JS_MAX_STACK_SIZE", "524288");
}

void prepare_qt_without_log()
{
    set_qt_environment();
    // Windows get an alpha channel so the Mica backdrop can show through.
    QQuickWindow::setDefaultAlphaBuffer(true);
#ifdef NECTARLINK_QML_DEBUG
    // A profiling build only (CXXFLAGS=-DNECTARLINK_QML_DEBUG): lets the QML
    // profiler attach with -qmljsdebugger. Never in a release build.
    QQmlDebuggingEnabler::enableDebugging(true);
#endif
}

void add_app_icon_image(int32_t size, rust::Slice<const uint8_t> rgba)
{
    if (size <= 0 || rgba.size() != static_cast<size_t>(size) * size * 4)
        return;
    // Copy: the image must not reference Rust memory after this call.
    const QImage image =
        QImage(rgba.data(), size, size, size * 4, QImage::Format_RGBA8888).copy();
    appIcon().addPixmap(QPixmap::fromImage(image));
}

void apply_app_icon()
{
    QGuiApplication::setWindowIcon(appIcon());
}

void stay_out_of_session_restore()
{
#if defined(__linux__) && QT_CONFIG(sessionmanager)
    // Desktops that restore the last session (KDE Plasma, through XSMP) start
    // every app that was open at logout again, without --minimized, so the
    // window opened at login although the app starts in the tray. Start at
    // login (the autostart entry) is what starts it with the session.
    QObject::connect(qGuiApp, &QGuiApplication::saveStateRequest, qGuiApp, [](QSessionManager &manager) {
        manager.setRestartHint(QSessionManager::RestartNever);
    });
#endif
}

rust::Vec<int32_t> shelf_work_area(int32_t x, int32_t y, int32_t width, int32_t height)
{
    const QRect window(x, y, width, height);
    const QScreen *chosen = QGuiApplication::primaryScreen();
    qint64 largestOverlap = 0;
    if (window.isValid()) {
        for (const QScreen *screen : QGuiApplication::screens()) {
            const QRect overlap = window.intersected(screen->geometry());
            const qint64 pixels = qint64(overlap.width()) * overlap.height();
            if (pixels > largestOverlap) {
                chosen = screen;
                largestOverlap = pixels;
            }
        }
    }
    const QRect area = chosen ? chosen->availableGeometry() : QRect();
    return {area.x(), area.y(), area.width(), area.height()};
}

void drop_hidden_surface(rust::Str object_name)
{
    const QString name = QString::fromUtf8(object_name.data(), static_cast<qsizetype>(object_name.size()));
    const auto windows = QGuiApplication::topLevelWindows();
    for (QWindow *window : windows) {
        if (window->objectName() != name || window->isVisible())
            continue;
        // Qt frees the drawings and textures of deleted items as it draws the
        // next frame, which a hidden window never does: draw one, for nobody.
        auto *quick = qobject_cast<QQuickWindow *>(window);
        if (quick && quick->handle() && quick->isSceneGraphInitialized())
            (void)quick->grabWindow();
        window->destroy();
    }
}

rust::Vec<int32_t> shelf_edge_sample()
{
    const auto *screen = QGuiApplication::primaryScreen();
    if (!screen)
        return {};
    // The trigger sits at the screen's own edge, where the pointer stops, even
    // with the taskbar docked on that side; its height follows the work area.
    const QRect screenArea = screen->geometry();
    const QRect work = screen->availableGeometry();
    const QPoint cursor = QCursor::pos();
    return {screenArea.x(), work.y(), screenArea.width(), work.height(), cursor.x(), cursor.y()};
}

void keep_running_without_windows()
{
    QGuiApplication::setQuitOnLastWindowClosed(false);
}

int32_t load_bundled_fonts()
{
    int32_t loaded = 0;
    const QDir dir(QStringLiteral(":/fonts"));
    for (const QString &name : dir.entryList({QStringLiteral("*.ttf")}, QDir::Files)) {
        if (QFontDatabase::addApplicationFont(dir.filePath(name)) >= 0)
            ++loaded;
    }
    return loaded;
}

int32_t installed_font_count()
{
    return static_cast<int32_t>(QFontDatabase::families().size());
}

rust::String system_ui_font()
{
    return rust::String(QFontDatabase::systemFont(QFontDatabase::GeneralFont).family().toStdString());
}

rust::Vec<rust::String> ui_font_families(rust::Str language)
{
    const QLocale locale(QString::fromUtf8(language.data(), static_cast<qsizetype>(language.size())));
    QFontDatabase::WritingSystem letters = QFontDatabase::Latin;
    switch (locale.language()) {
    case QLocale::Chinese:
        letters = locale.script() == QLocale::TraditionalHanScript ? QFontDatabase::TraditionalChinese
                                                                    : QFontDatabase::SimplifiedChinese;
        break;
    case QLocale::Japanese:
        letters = QFontDatabase::Japanese;
        break;
    case QLocale::Korean:
        letters = QFontDatabase::Korean;
        break;
    case QLocale::Russian:
    case QLocale::Ukrainian:
        letters = QFontDatabase::Cyrillic;
        break;
    case QLocale::Vietnamese:
        letters = QFontDatabase::Vietnamese;
        break;
    case QLocale::Arabic:
    case QLocale::Persian:
        letters = QFontDatabase::Arabic;
        break;
    default:
        break;
    }
    // The app's own codes, Graphite's headings and Arabic letters without
    // Latin ones: not fonts for everything.
    // Figtree stays, so Fluent can pick it.
    static const QStringList bundled{QStringLiteral("Space Mono"), QStringLiteral("Instrument Serif"),
                                     QStringLiteral("Vazirmatn NL")};
    // Icon fonts that claim letters they only have a few of.
    static const QStringList icons{QStringLiteral("Segoe Fluent Icons"), QStringLiteral("Segoe MDL2 Assets"),
                                   QStringLiteral("HoloLens MDL2 Assets"), QStringLiteral("Segoe UI Emoji"),
                                   QStringLiteral("Segoe UI Symbol"), QStringLiteral("Marlett"),
                                   QStringLiteral("Webdings")};
    QStringList names;
    for (const QString &family : QFontDatabase::families(letters)) {
        // "@" names are Windows' sideways CJK fonts; "." names macOS's own.
        if (family.startsWith(QLatin1Char('@')) || family.startsWith(QLatin1Char('.'))
            || QFontDatabase::isPrivateFamily(family) || bundled.contains(family) || icons.contains(family)
            || family.startsWith(QLatin1String("Wingdings"))
            || QFontDatabase::writingSystems(family).contains(QFontDatabase::Symbol))
            continue;
        names.append(family);
    }
    QCollator collator(locale);
    collator.setCaseSensitivity(Qt::CaseInsensitive);
    collator.setNumericMode(true);
    std::sort(names.begin(), names.end(),
              [&collator](const QString &a, const QString &b) { return collator.compare(a, b) < 0; });
    rust::Vec<rust::String> out;
    out.reserve(static_cast<size_t>(names.size()));
    for (const QString &name : names)
        out.push_back(rust::String(name.toStdString()));
    return out;
}

bool font_family_installed(rust::Str family)
{
    return QFontDatabase::hasFamily(QString::fromUtf8(family.data(), static_cast<qsizetype>(family.size())));
}

void trim_memory_caches()
{
    clear_idle_video_frames();
#ifdef __linux__
    for (QWindow *window : QGuiApplication::topLevelWindows()) {
        if (window->objectName() != QLatin1String("nectarIsland") || window->isVisible())
            continue;
        if (auto *quick = qobject_cast<QQuickWindow *>(window);
            quick && quick->isSceneGraphInitialized()) {
            quick->setPersistentSceneGraph(false);
            quick->setPersistentGraphics(false);
            quick->releaseResources();
        }
        if (window->handle())
            window->destroy();
    }
#endif
    QPixmapCache::clear();
    if (QQmlEngine *engine = qmlEngineRef().data()) {
        engine->collectGarbage();
        engine->collectGarbage();
        // The window's pages are gone: drop their compiled types too.
        engine->trimComponentCache();
    }
#ifdef __GLIBC__
    // glibc keeps what was freed in its heap, so tearing the window down
    // alone gives nothing back: return the free pages to the system.
    malloc_trim(0);
#endif
#ifdef __linux__
    trim_linux_working_set();
#endif
#ifdef _WIN32
    _heapmin();
    // Only compact the default process heap: `GetProcessHeaps` also returns
    // private heaps owned by Windows, drivers and libraries (some created with
    // `HEAP_NO_SERIALIZE` or destroyed concurrently by another thread), so
    // compacting them here can corrupt the heap (`c0000374`) or fault in
    // `ntdll.dll` (`c0000005`) (#1178, #1259).
    if (HANDLE processHeap = GetProcessHeap())
        HeapCompact(processHeap, 0);
    SetProcessWorkingSetSize(GetCurrentProcess(), static_cast<SIZE_T>(-1), static_cast<SIZE_T>(-1));
#endif
}
