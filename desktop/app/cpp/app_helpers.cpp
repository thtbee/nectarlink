// SPDX-License-Identifier: GPL-3.0-or-later
#include "app_helpers.h"
#include "video_view.h"

#include <QtCore/QBuffer>
#include <QtCore/QByteArray>
#include <QtCore/QCache>
#include <QtCore/QCollator>
#include <QtCore/QCoreApplication>
#include <QtCore/QDateTime>
#include <QtCore/QDir>
#include <QtCore/QFileInfo>
#include <QtCore/QLibraryInfo>
#include <QtCore/QLocale>
#include <QtCore/QMimeData>
#include <QtCore/QMutex>
#include <QtCore/QMutexLocker>
#include <QtCore/QPointer>
#include <QtCore/QSet>
#include <QtCore/QStorageInfo>
#include <QtCore/QStringList>
#include <QtCore/QThread>
#include <QtCore/QTimeZone>
#include <QtCore/QTranslator>
#include <QtCore/QUrl>
#include <QtCore/QVersionNumber>
#include <QtCore/QMetaObject>
#include <QtCore/QtEnvironmentVariables>
#include <QtGui/QCursor>
#include <QtGui/QDrag>
#include <QtGui/QFontDatabase>
#include <QtGui/QGuiApplication>
#include <QtGui/QIcon>
#include <QtGui/QImage>
#include <QtGui/QImageReader>
#include <QtGui/QPainter>
#include <QtGui/QPixmap>
#include <QtGui/QPixmapCache>
#include <QtGui/QPlatformSurfaceEvent>
#include <QtGui/QScreen>
#include <QtGui/QSessionManager>
#include <QtGui/QWindow>
#include <QtQml/QQmlApplicationEngine>
#include <QtQml/QQmlEngine>
#include <QtQuick/QQuickImageProvider>
#include <QtQuick/QQuickWindow>
#include <algorithm>
#include <atomic>
#include <cstddef>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <malloc.h>
#endif

#if defined(__linux__) || defined(__APPLE__)
#include <QtCore/QBuffer>
#include <QtGui/QAction>
#include <QtGui/QClipboard>
#include <QtWidgets/QApplication>
#include <QtWidgets/QMenu>
#include <QtWidgets/QSystemTrayIcon>
#include <chrono>
#include <condition_variable>
#include <deque>
#include <fstream>
#include <mutex>
#include <string>
#include <vector>
#endif

#ifdef __linux__
#include "nl_layer_shell_config.h"
#include <QtGui/QStyleHints>
#if NECTARLINK_HAS_LAYER_SHELL
#include <LayerShellQt/window.h>
#if NECTARLINK_HAS_SHELF_FOCUS_GRAB
#include "shelf_focus_grab.h"
#endif
#include <QtCore/QDir>
#include <QtGui/QWindow>
#include <algorithm>
#include <type_traits>
#endif
#endif

#ifdef __APPLE__
#include <algorithm>
#include <crt_externs.h>
#include <QtGui/QKeySequence>
#include <QtWidgets/QMenuBar>
#endif

namespace {
QIcon &appIcon()
{
    static QIcon icon;
    return icon;
}

QPointer<QQmlEngine> &qmlEngineRef()
{
    static QPointer<QQmlEngine> engine;
    return engine;
}

// Every QML engine registered, for retranslating them all when the
// language changes (gone ones drop out on their own).
QList<QPointer<QQmlEngine>> &allEngines()
{
    static QList<QPointer<QQmlEngine>> engines;
    return engines;
}

void remember(QQmlEngine *engine)
{
    auto &engines = allEngines();
    engines.removeIf([](const QPointer<QQmlEngine> &e) { return e.isNull(); });
    if (!engines.contains(engine))
        engines.append(engine);
}

#ifdef _WIN32
constexpr DWORD kFirstCaptureExcludeBuild = 19041; // Windows 10 2004
constexpr DWORD kWdaNone = 0x00000000;
constexpr DWORD kWdaExcludeFromCapture = 0x00000011;
#endif

std::atomic<bool> &hideFromCaptureFlag()
{
    static std::atomic<bool> hide { false };
    return hide;
}

class CaptureExclusionEventFilter final : public QObject
{
public:
    explicit CaptureExclusionEventFilter(QObject *parent)
        : QObject(parent)
    {
    }

protected:
    bool eventFilter(QObject *watched, QEvent *event) override
    {
        if (event->type() == QEvent::Show
            || (event->type() == QEvent::PlatformSurface
                && static_cast<QPlatformSurfaceEvent *>(event)->surfaceEventType()
                    == QPlatformSurfaceEvent::SurfaceCreated)) {
            if (auto *window = qobject_cast<QWindow *>(watched))
                apply_capture_exclusion(window);
        }
        return QObject::eventFilter(watched, event);
    }
};

void installCaptureExclusionFilter()
{
#ifdef _WIN32
    if (!hide_from_screen_capture_supported())
        return;
    QCoreApplication *app = QCoreApplication::instance();
    if (!app)
        return;
    static QPointer<CaptureExclusionEventFilter> filter;
    if (!filter) {
        filter = new CaptureExclusionEventFilter(app);
        app->installEventFilter(filter);
    }
#endif
}
} // namespace

uint32_t windows_build_number()
{
#ifdef _WIN32
    using RtlGetVersionFn = LONG(WINAPI *)(OSVERSIONINFOW *);
    static const uint32_t build = [] {
        OSVERSIONINFOW info { sizeof(info) };
        if (const HMODULE ntdll = GetModuleHandleW(L"ntdll.dll")) {
            const auto fn = reinterpret_cast<RtlGetVersionFn>(GetProcAddress(ntdll, "RtlGetVersion"));
            if (fn && fn(&info) == 0)
                return static_cast<uint32_t>(info.dwBuildNumber);
        }
        return uint32_t(0);
    }();
    return build;
#else
    return 0;
#endif
}

bool hide_from_screen_capture_supported()
{
#ifdef _WIN32
    return windows_build_number() >= kFirstCaptureExcludeBuild;
#else
    return false;
#endif
}

void apply_capture_exclusion(QWindow *window)
{
#ifdef _WIN32
    if (!hide_from_screen_capture_supported())
        return;
    if (!window || !window->handle() || !window->isTopLevel())
        return;
    if (QGuiApplication::platformName() != QLatin1String("windows"))
        return;
    const bool hide = hideFromCaptureFlag().load(std::memory_order_acquire);
    const bool wasExcluded = window->property("_nl_capture_excluded").toBool();
    if (!hide && !wasExcluded)
        return;
    const HWND hwnd = reinterpret_cast<HWND>(window->winId());
    if (!hwnd)
        return;
    if (SetWindowDisplayAffinity(hwnd, hide ? kWdaExcludeFromCapture : kWdaNone)) {
        window->setProperty("_nl_capture_excluded", hide);
    } else {
        qWarning("capture exclusion: SetWindowDisplayAffinity(%d) failed (%lu)",
                 hide ? 1 : 0, GetLastError());
    }
#else
    Q_UNUSED(window);
#endif
}

void set_hide_from_screen_capture(bool hide)
{
    hideFromCaptureFlag().store(hide, std::memory_order_release);
#ifdef _WIN32
    if (!hide_from_screen_capture_supported())
        return;
    QCoreApplication *app = QCoreApplication::instance();
    if (!app)
        return;
    auto applyAll = []() {
        installCaptureExclusionFilter();
        for (QWindow *window : QGuiApplication::topLevelWindows()) {
            apply_capture_exclusion(window);
        }
    };
    if (QThread::currentThread() == app->thread()) {
        applyAll();
    } else {
        QMetaObject::invokeMethod(app, applyAll, Qt::QueuedConnection);
    }
#endif
}

extern "C" {
typedef void (*NectarlinkClipImageAcceptFn)(void *ctx, const uint8_t *data, std::size_t len);

void nectarlink_read_clip_image(
    const char *id,
    std::size_t id_len,
    void *ctx,
    NectarlinkClipImageAcceptFn accept);

static void nectarlink_accept_clip_image_bytes(void *ctx, const uint8_t *data, std::size_t len)
{
    if (data && len > 0) {
        *static_cast<QByteArray *>(ctx) = QByteArray(
            reinterpret_cast<const char *>(data),
            static_cast<qsizetype>(len));
    }
}
}

namespace {
struct ClipThumbCache {
    QMutex mutex;
    // Bounded in-memory LRU cache (16 MiB) of small <=240px clipboard image thumbnails.
    // Nothing decrypted is written to disk.
    QCache<QString, QImage> images { 16 * 1024 * 1024 };
    QSet<QString> failed;
};

ClipThumbCache &clipThumbCache()
{
    static ClipThumbCache cache;
    return cache;
}

class ClipThumbImageProvider final : public QQuickImageProvider {
public:
    ClipThumbImageProvider()
        : QQuickImageProvider(
            QQuickImageProvider::Image,
            QQmlImageProviderBase::ForceAsynchronousImageLoading)
    {
    }

    QImage requestImage(const QString &id, QSize *size, const QSize &requestedSize) override
    {
        const QString clipId = id.section(QLatin1Char('?'), 0, 0).trimmed();
        if (clipId.isEmpty())
            return QImage();

        QImage image;
        {
            auto &cache = clipThumbCache();
            QMutexLocker<QMutex> locker(&cache.mutex);
            if (const QImage *cached = cache.images.object(clipId)) {
                image = *cached;
            } else if (cache.failed.contains(clipId)) {
                return QImage();
            }
        }

        if (image.isNull()) {
            const QByteArray idUtf8 = clipId.toUtf8();
            QByteArray raw;
            nectarlink_read_clip_image(
                idUtf8.constData(),
                static_cast<std::size_t>(idUtf8.size()),
                &raw,
                &nectarlink_accept_clip_image_bytes);

            if (!raw.isEmpty()) {
                QBuffer input(&raw);
                if (input.open(QIODevice::ReadOnly)) {
                    QImageReader reader(&input);
                    reader.setAutoTransform(true);
                    constexpr qint64 kMaxPixels = 100000000;
                    constexpr int kThumbMaxSide = 240;
                    const QSize orig = reader.size();
                    const bool withinLimit = !orig.isValid()
                        || static_cast<qint64>(orig.width()) * orig.height() <= kMaxPixels;
                    if (withinLimit) {
                        if (orig.isValid() && (orig.width() > kThumbMaxSide || orig.height() > kThumbMaxSide))
                            reader.setScaledSize(orig.scaled(kThumbMaxSide, kThumbMaxSide, Qt::KeepAspectRatio));
                        image = reader.read();
                        if (!image.isNull()
                            && (image.width() > kThumbMaxSide || image.height() > kThumbMaxSide)) {
                            image = image.scaled(
                                kThumbMaxSide, kThumbMaxSide, Qt::KeepAspectRatio, Qt::SmoothTransformation);
                        }
                    }
                }
            }

            auto &cache = clipThumbCache();
            QMutexLocker<QMutex> locker(&cache.mutex);
            if (image.isNull()) {
                cache.failed.insert(clipId);
                return QImage();
            }
            const qsizetype cost = std::max<qsizetype>(1, image.sizeInBytes());
            cache.images.insert(clipId, new QImage(image), cost);
        }

        if (requestedSize.isValid() && requestedSize.width() > 0 && requestedSize.height() > 0
            && (image.width() > requestedSize.width() || image.height() > requestedSize.height())) {
            image = image.scaled(requestedSize, Qt::KeepAspectRatio, Qt::SmoothTransformation);
        }
        if (size)
            *size = image.size();
        return image;
    }
};
} // namespace

void clear_clip_thumb_cache()
{
    auto &cache = clipThumbCache();
    QMutexLocker<QMutex> locker(&cache.mutex);
    cache.images.clear();
    cache.failed.clear();
}

void evict_clip_thumb_cache(rust::Str id)
{
    const QString clipId = QString::fromUtf8(id.data(), static_cast<qsizetype>(id.size()));
    if (clipId.isEmpty())
        return;
    auto &cache = clipThumbCache();
    QMutexLocker<QMutex> locker(&cache.mutex);
    cache.images.remove(clipId);
    cache.failed.remove(clipId);
}

void register_qml_engine(QQmlEngine *engine)
{
    if (engine) {
        qmlEngineRef() = engine;
        remember(engine);
    }
}

void register_qml_app_engine(QQmlApplicationEngine &engine)
{
    qmlEngineRef() = &engine;
    remember(&engine);
    if (!engine.imageProvider(QStringLiteral("clipthumb")))
        engine.addImageProvider(QStringLiteral("clipthumb"), new ClipThumbImageProvider());
    installCaptureExclusionFilter();
}

#include <QtCore/QDateTime>
#include <QtCore/QFile>
#include <QtCore/QHash>
#include <QtCore/QTextStream>
#include <QtCore/QTimer>
#include <QtGui/QScreen>
#ifdef NECTARLINK_QML_DEBUG
#include <QtQml/qqmldebug.h>
#endif

#include "frame_stats.h"

#include <chrono>
#include <cstdio>
#include <mutex>
#include <utility>
#include <vector>

extern "C" void nectarlink_note_qt_fatal(const char *msg, std::size_t len);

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
    return (ctx.file && QByteArray(ctx.file).startsWith("qrc:/")) || msg.contains(QStringLiteral("qrc:/"))
        || msg.startsWith(QStringLiteral("NativeWindow:"));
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

void qtLogMessageHandler(QtMsgType type, const QMessageLogContext &ctx, const QString &msg)
{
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
        const QString time = QDateTime::currentDateTimeUtc().toString(Qt::ISODate);
        QString text;
        for (const QPointer<WindowFrameLog> &log : std::as_const(logs_)) {
            if (log)
                text += log->finish(time);
        }
        if (!text.isEmpty())
            writeFrameLog(text);
    }

    double idleMs_ = 250.0;
    QTimer timer_;
    QList<QPointer<WindowFrameLog>> logs_;
    QHash<QString, int> seen_;
};

// Runs from the QApplication constructor (qAddPreRoutine): Qt's documented
// place for a tool that filters the application's events.
void startFrameLogger()
{
    if (QCoreApplication *app = QCoreApplication::instance())
        new FrameLogger(app);
}

void startFrameLoggerIfAsked()
{
    if (envSwitchOn("NECTARLINK_FRAME_LOG"))
        qAddPreRoutine(startFrameLogger);
}
} // namespace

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

void prepare_qt_without_log()
{
    // Windows get an alpha channel so the Mica backdrop can show through, and
    // D3D swap chains are presented with DirectComposition, without which
    // transparent pixels render white (lesson 7 of the Qt + Rust spike:
    // `git show 34985f5bc:spikes/s1-qt-rust/README.md`).
    QQuickWindow::setDefaultAlphaBuffer(true);
    qputenv("QT_QPA_DISABLE_REDIRECTION_SURFACE", "1");
    // Alpha-buffered windows composite over DWM's Mica, Mica Alt and Acrylic
    // backdrops. On Windows below 150% scale Qt's distance-field text defaults
    // to LCD subpixel antialiasing (dual-source RGB blending), which corrupts
    // alpha and leaves yellow/cyan colour fringes over translucent surfaces.
    // Keep distance-field text greyscale unless overridden.
    if (!qEnvironmentVariableIsSet("QSG_DISTANCEFIELD_ANTIALIASING"))
        qputenv("QSG_DISTANCEFIELD_ANTIALIASING", "gray");
    // One thread renders every window, which keeps the tray's memory low.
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
    // Qt's V4 JS engine reserves 2 x QV4_JS_MAX_STACK_SIZE of committed RW
    // memory (8 MB by default). 512 KB per stack (1 MB total) is plenty for
    // UI bindings and saves 7 MB of private commit in the tray.
    qputenv("QV4_JS_MAX_STACK_SIZE", "524288");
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
    default:
        break;
    }
    // The app's own codes and Graphite's headings: not fonts for everything.
    // Figtree stays, so Fluent can pick it.
    static const QStringList bundled{QStringLiteral("Space Mono"), QStringLiteral("Instrument Serif")};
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
    clear_clip_thumb_cache();
    QPixmapCache::clear();
    if (QQmlEngine *engine = qmlEngineRef().data()) {
        engine->collectGarbage();
        engine->collectGarbage();
    }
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

namespace {
// QDrag::exec runs a nested OS event loop; one drag at a time, whichever
// function started it, so a second drag cannot tear down Qt's active
// QDragManager (#1143).
bool &externalDragActive()
{
    static bool active = false;
    return active;
}

struct ExternalDragGuard {
    bool &flag;
    ~ExternalDragGuard() { flag = false; }
};
} // namespace

bool start_external_drag(rust::Str file_path, rust::Str text_fallback)
{
    QGuiApplication *app = qobject_cast<QGuiApplication *>(QCoreApplication::instance());
    if (!app || QThread::currentThread() != app->thread())
        return false;
    bool &inDrag = externalDragActive();
    if (inDrag)
        return false;
    inDrag = true;
    ExternalDragGuard guard { inDrag };

    const QString path = QString::fromUtf8(file_path.data(), static_cast<qsizetype>(file_path.size())).trimmed();
    const QString text = QString::fromUtf8(text_fallback.data(), static_cast<qsizetype>(text_fallback.size()));
    if (path.isEmpty() && text.isEmpty())
        return false;

    auto *mime = new QMimeData();
    QPixmap dragPixmap;
    bool isFile = false;
    if (!path.isEmpty() && QFileInfo::exists(path)) {
        isFile = true;
        mime->setUrls({QUrl::fromLocalFile(path)});
        // Targets that take only image data (an image editor, a chat box)
        // get the picture too, decoded once at a bounded size rather than a
        // full multi-megapixel camera image on the GUI thread; the preview
        // under the pointer is scaled from it. Targets that take files get
        // the original through its URL.
        constexpr int kImageSide = 2048;
        constexpr qint64 kMaxSourcePixels = 64LL * 1000 * 1000;
        constexpr int kPreviewSide = 96;
        QImageReader reader(path);
        reader.setAutoTransform(true);
        const QSize srcSize = reader.size();
        // A square bound, so it doesn't matter whether the size is before
        // or after the photo's EXIF rotation.
        if (srcSize.isValid() && qint64(srcSize.width()) * srcSize.height() <= kMaxSourcePixels) {
            if (srcSize.width() > kImageSide || srcSize.height() > kImageSide)
                reader.setScaledSize(srcSize.scaled(kImageSide, kImageSide, Qt::KeepAspectRatio));
            QImage image = reader.read();
            if (!image.isNull()) {
                if (image.width() > kImageSide || image.height() > kImageSide)
                    image = image.scaled(kImageSide, kImageSide, Qt::KeepAspectRatio, Qt::SmoothTransformation);
                dragPixmap = QPixmap::fromImage(
                    image.scaled(kPreviewSide, kPreviewSide, Qt::KeepAspectRatio, Qt::SmoothTransformation));
                mime->setImageData(image);
                QByteArray pngBytes;
                QBuffer buffer(&pngBytes);
                if (buffer.open(QIODevice::WriteOnly) && image.save(&buffer, "PNG"))
                    mime->setData(QStringLiteral("image/png"), pngBytes);
            }
        }
    } else if (!text.isEmpty()) {
        // Plain text in all forms browsers look for (#1295): Qt's text/plain
        // (mapped to CF_UNICODETEXT and CF_TEXT on Windows), explicit UTF-8
        // plain text (Wayland/X11/browsers), and Gecko's text/unicode.
        mime->setText(text);
        mime->setData(QStringLiteral("text/plain;charset=utf-8"), text.toUtf8());
        const QByteArray utf16(
            reinterpret_cast<const char *>(text.utf16()),
            text.size() * static_cast<qsizetype>(sizeof(char16_t)));
        mime->setData(QStringLiteral("text/unicode"), utf16);
    } else {
        delete mime;
        return false;
    }

    // On the heap and owned by the application, which outlives the drag:
    // a window can close during exec's nested event loop, and as the parent
    // it would delete a QDrag still in use. Qt deletes the drag (and with
    // it the mime data) once it's over; it isn't touched after exec.
    auto *drag = new QDrag(app);
    drag->setMimeData(mime);
    if (!dragPixmap.isNull())
        drag->setPixmap(dragPixmap);
    // Files stay Copy-only so Explorer never moves them out of place. Text
    // offers Copy and Move (defaulting to Copy) so browsers and web editors
    // that request a move drop effect still accept the drop (#1295).
    const Qt::DropActions actions = isFile
        ? Qt::CopyAction
        : (Qt::CopyAction | Qt::MoveAction);
    return drag->exec(actions, Qt::CopyAction) != Qt::IgnoreAction;
}

bool start_external_drag_files(rust::Slice<const rust::String> paths)
{
    QGuiApplication *app = qobject_cast<QGuiApplication *>(QCoreApplication::instance());
    if (!app || QThread::currentThread() != app->thread())
        return false;
    bool &inDrag = externalDragActive();
    if (inDrag)
        return false;
    QList<QUrl> urls;
    for (const rust::String &p : paths) {
        const QString path = QString::fromUtf8(p.data(), static_cast<qsizetype>(p.size())).trimmed();
        if (!path.isEmpty() && QFileInfo::exists(path))
            urls.append(QUrl::fromLocalFile(path));
    }
    if (urls.isEmpty())
        return false;
    inDrag = true;
    ExternalDragGuard guard { inDrag };

    auto *mime = new QMimeData();
    mime->setUrls(urls);
    // Owned by the application, as in start_external_drag: a window can
    // close during exec's nested event loop.
    auto *drag = new QDrag(app);
    drag->setMimeData(mime);
    // Copy only, as for one file, so Explorer never moves them out of place.
    return drag->exec(Qt::CopyAction, Qt::CopyAction) != Qt::IgnoreAction;
}

namespace {
// The translators installed now, replaced when the language changes.
QPointer<QTranslator> &qtTranslator()
{
    static QPointer<QTranslator> t;
    return t;
}
QPointer<QTranslator> &appTranslator()
{
    static QPointer<QTranslator> t;
    return t;
}

void drop(QPointer<QTranslator> &translator)
{
    if (translator) {
        QCoreApplication::removeTranslator(translator);
        delete translator.data();
    }
    translator = nullptr;
}
} // namespace

rust::Vec<rust::String> system_ui_languages()
{
    rust::Vec<rust::String> out;
    for (const QString &tag : QLocale::system().uiLanguages())
        out.push_back(rust::String(tag.toStdString()));
    return out;
}

// The app's fonts (Figtree, Segoe UI Variable) have no Chinese, Japanese or
// Korean, and on Windows Qt's own fallback for them was often SimSun, a serif
// that's hard to read (#390). Windows' UI fonts come first instead, the one
// for the app's language before the others, since the same characters look
// different in each.
//
// Linux and macOS pick a fallback by the system's language, so with the app
// in Chinese on an English system the same characters could take their
// Japanese forms (#857). There, while the app is in Chinese, Japanese or
// Korean, the fonts for its language come first, out of those installed;
// in any other language (or with none of them installed) the system picks,
// as before.
static void use_cjk_fonts(const QLocale &locale)
{
#if defined(_WIN32)
    const QStringList simplified{QStringLiteral("Microsoft YaHei UI"), QStringLiteral("Microsoft YaHei")};
    const QStringList traditional{QStringLiteral("Microsoft JhengHei UI"), QStringLiteral("Microsoft JhengHei")};
    const QStringList japanese{QStringLiteral("Yu Gothic UI"), QStringLiteral("Meiryo UI")};
    const QStringList korean{QStringLiteral("Malgun Gothic")};
#elif defined(__APPLE__)
    const QStringList simplified{QStringLiteral("PingFang SC")};
    const QStringList traditional{QStringLiteral("PingFang TC"), QStringLiteral("PingFang HK")};
    const QStringList japanese{QStringLiteral("Hiragino Sans"), QStringLiteral("Hiragino Kaku Gothic ProN")};
    const QStringList korean{QStringLiteral("Apple SD Gothic Neo")};
#else
    const QStringList simplified{QStringLiteral("Noto Sans CJK SC"), QStringLiteral("Noto Sans SC"),
                                 QStringLiteral("Source Han Sans SC"), QStringLiteral("WenQuanYi Micro Hei")};
    const QStringList traditional{QStringLiteral("Noto Sans CJK TC"), QStringLiteral("Noto Sans TC"),
                                  QStringLiteral("Source Han Sans TC")};
    const QStringList japanese{QStringLiteral("Noto Sans CJK JP"), QStringLiteral("Noto Sans JP"),
                               QStringLiteral("Source Han Sans JP")};
    const QStringList korean{QStringLiteral("Noto Sans CJK KR"), QStringLiteral("Noto Sans KR"),
                             QStringLiteral("Source Han Sans KR")};
#endif
    const bool isJapanese = locale.language() == QLocale::Japanese;
    const bool isKorean = locale.language() == QLocale::Korean;
    const bool isTraditional = locale.language() == QLocale::Chinese && locale.script() == QLocale::TraditionalHanScript;
    QStringList han;
    if (isJapanese)
        han = japanese + simplified + traditional;
    else if (isTraditional)
        han = traditional + simplified + japanese;
    else
        han = simplified + traditional + japanese;
    QStringList kana = japanese + han;
    QStringList hangul = korean;
#if !defined(_WIN32)
    const bool cjkApp = locale.language() == QLocale::Chinese || isJapanese || isKorean;
    if (cjkApp) {
        const QStringList installed = QFontDatabase::families();
        const auto onlyInstalled = [&installed](const QStringList &names) {
            QStringList out;
            for (const QString &name : names) {
                if (installed.contains(name) && !out.contains(name))
                    out.append(name);
            }
            return out;
        };
        han = onlyInstalled(isKorean ? korean + han : han);
        kana = onlyInstalled(kana);
        hangul = onlyInstalled(hangul);
    } else {
        // Back to the system's choice after a switch away from these languages.
        han.clear();
        kana.clear();
        hangul.clear();
    }
#else
    Q_UNUSED(isKorean);
#endif
    QFontDatabase::setApplicationFallbackFontFamilies(QChar::Script_Han, han);
    QFontDatabase::setApplicationFallbackFontFamilies(QChar::Script_Hiragana, kana);
    QFontDatabase::setApplicationFallbackFontFamilies(QChar::Script_Katakana, kana);
    QFontDatabase::setApplicationFallbackFontFamilies(QChar::Script_Hangul, hangul);
}

bool install_translator(rust::Str dir, rust::Str language)
{
    const QString folder = QString::fromUtf8(dir.data(), static_cast<qsizetype>(dir.size()));
    const QString chosen = QString::fromUtf8(language.data(), static_cast<qsizetype>(language.size()));
    const QLocale locale = chosen.isEmpty() ? QLocale::system() : QLocale(chosen);
    QLocale::setDefault(locale);
    use_cjk_fonts(locale);
    drop(qtTranslator());
    drop(appTranslator());

    // Qt's own strings: file dialogs, context menus, the standard buttons.
    // windeployqt stages a merged `qt_<locale>.qm` in `translations/` beside the
    // executable, while a build from source finds `qtbase_<locale>.qm` in Qt's
    // own folder, so try both names in both places.
    const QStringList qtDirs{
        folder + QStringLiteral("/translations"),
        QLibraryInfo::path(QLibraryInfo::TranslationsPath),
    };
    for (const QString &qtDir : qtDirs) {
        for (const char *name : {"qtbase", "qt"}) {
            auto *qt = new QTranslator(QCoreApplication::instance());
            if (qt->load(locale, QString::fromLatin1(name), QStringLiteral("_"), qtDir)) {
                QCoreApplication::installTranslator(qt);
                qtTranslator() = qt;
                break;
            }
            delete qt;
        }
        if (qtTranslator())
            break;
    }

    // NectarLink's own strings, staged beside the executable. A locale with no
    // translation (`nectarlink_es_ES.qm` missing), or English, stays English.
    bool installed = false;
    auto *app = new QTranslator(QCoreApplication::instance());
    if (app->load(locale, QStringLiteral("nectarlink"), QStringLiteral("_"), folder)) {
        installed = QCoreApplication::installTranslator(app);
        appTranslator() = app;
    } else {
        delete app;
    }

    // Apply the selected language's direction after replacing Qt's translators.
    QGuiApplication::setLayoutDirection(locale.textDirection());

    // Windows already open show the new language at once.
    for (const QPointer<QQmlEngine> &engine : allEngines()) {
        if (engine)
            engine->retranslate();
    }
    return installed;
}

rust::String translate(rust::Str context, rust::Str text)
{
    const std::string c(context.data(), context.size());
    const std::string t(text.data(), text.size());
    return rust::String(QCoreApplication::translate(c.c_str(), t.c_str()).toStdString());
}

rust::Vec<uint8_t> decode_image(rust::Slice<const uint8_t> bytes)
{
    rust::Vec<uint8_t> result;
    if (bytes.empty())
        return result;
    QByteArray source(reinterpret_cast<const char *>(bytes.data()), static_cast<qsizetype>(bytes.size()));
    QBuffer input(&source);
    if (!input.open(QIODevice::ReadOnly))
        return result;
    QImageReader reader(&input);
    const QSize size = reader.size();
    // A compressed image can describe far more pixels than its bytes suggest.
    // Refuse what Linux's decoders refuse too: over 100 MP (400 MB of pixels).
    // A format that can't say its size up front still decodes, within Qt's own
    // allocation limit.
    constexpr qint64 MAX_PIXELS = 100000000;
    if (size.isValid() && static_cast<qint64>(size.width()) * size.height() > MAX_PIXELS)
        return result;
    QImage img = reader.read();
    if (img.isNull())
        return result;
    const QImage argb = img.convertToFormat(QImage::Format_ARGB32);
    const uint32_t width = static_cast<uint32_t>(argb.width());
    const uint32_t height = static_cast<uint32_t>(argb.height());
    const size_t byteCount = static_cast<size_t>(argb.sizeInBytes());
    result.reserve(8 + byteCount);
    for (int i = 0; i < 4; ++i)
        result.push_back(static_cast<uint8_t>((width >> (i * 8)) & 0xFF));
    for (int i = 0; i < 4; ++i)
        result.push_back(static_cast<uint8_t>((height >> (i * 8)) & 0xFF));
    const uint8_t *bits = argb.constBits();
    for (size_t i = 0; i < byteCount; ++i)
        result.push_back(bits[i]);
    return result;
}

rust::Vec<uint8_t> shrink_image_jpeg(rust::Slice<const uint8_t> bytes, int32_t max_side, int32_t quality)
{
    rust::Vec<uint8_t> result;
    if (bytes.empty() || max_side <= 0)
        return result;
    QByteArray source(reinterpret_cast<const char *>(bytes.data()), static_cast<qsizetype>(bytes.size()));
    QBuffer input(&source);
    if (!input.open(QIODevice::ReadOnly))
        return result;
    QImageReader reader(&input);
    // A photo's orientation is in its metadata; the copy has none, so apply it.
    reader.setAutoTransform(true);
    constexpr qint64 MAX_PIXELS = 100000000;
    const QSize size = reader.size();
    if (size.isEmpty() || static_cast<qint64>(size.width()) * size.height() > MAX_PIXELS)
        return result;
    if (size.width() > max_side || size.height() > max_side)
        reader.setScaledSize(size.scaled(max_side, max_side, Qt::KeepAspectRatio));
    QImage image = reader.read();
    if (image.isNull())
        return result;
    if (image.width() > max_side || image.height() > max_side)
        image = image.scaled(max_side, max_side, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    if (image.hasAlphaChannel()) {
        // JPEG has no transparency: lay the picture on white.
        QImage flat(image.size(), QImage::Format_RGB32);
        flat.fill(Qt::white);
        QPainter painter(&flat);
        painter.drawImage(0, 0, image);
        painter.end();
        image = flat;
    }
    QByteArray encoded;
    QBuffer output(&encoded);
    if (!output.open(QIODevice::WriteOnly) || !image.save(&output, "JPEG", quality))
        return result;
    result.reserve(static_cast<size_t>(encoded.size()));
    for (char byte : encoded)
        result.push_back(static_cast<uint8_t>(byte));
    return result;
}

rust::Vec<uint8_t> cover_image_jpeg(rust::Slice<const uint8_t> bytes, int32_t width, int32_t height, int32_t quality)
{
    rust::Vec<uint8_t> result;
    if (bytes.empty() || width <= 0 || height <= 0)
        return result;
    QByteArray source(reinterpret_cast<const char *>(bytes.data()), static_cast<qsizetype>(bytes.size()));
    QBuffer input(&source);
    if (!input.open(QIODevice::ReadOnly))
        return result;
    QImageReader reader(&input);
    // A photo's orientation is in its metadata; the copy has none, so apply it.
    reader.setAutoTransform(true);
    // As decode_image: a compressed picture can describe far more pixels than
    // its bytes suggest.
    constexpr qint64 MAX_PIXELS = 100000000;
    const QSize size = reader.size();
    if (size.isValid() && static_cast<qint64>(size.width()) * size.height() > MAX_PIXELS)
        return result;
    QImage image = reader.read();
    if (image.isNull())
        return result;
    // Scaled so it covers the frame, then its middle cut out.
    image = image.scaled(width, height, Qt::KeepAspectRatioByExpanding, Qt::SmoothTransformation);
    const int x = qMax(0, (image.width() - width) / 2);
    const int y = qMax(0, (image.height() - height) / 2);
    image = image.copy(x, y, width, height);
    if (image.hasAlphaChannel()) {
        QImage flat(image.size(), QImage::Format_RGB32);
        flat.fill(Qt::black);
        QPainter painter(&flat);
        painter.drawImage(0, 0, image);
        painter.end();
        image = flat;
    }
    QByteArray encoded;
    QBuffer output(&encoded);
    if (!output.open(QIODevice::WriteOnly) || !image.save(&output, "JPEG", quality))
        return result;
    result.reserve(static_cast<size_t>(encoded.size()));
    for (char byte : encoded)
        result.push_back(static_cast<uint8_t>(byte));
    return result;
}

rust::Vec<rust::String> readable_image_formats()
{
    rust::Vec<rust::String> out;
    for (const QByteArray &format : QImageReader::supportedImageFormats())
        out.push_back(rust::String(format.toLower().toStdString()));
    return out;
}

#ifdef __APPLE__
#include <objc/runtime.h>
#include <objc/message.h>

extern "C" void *objc_autoreleasePoolPush(void);
extern "C" void objc_autoreleasePoolPop(void *pool);

namespace {
struct AutoReleasePool {
    void *pool;
    AutoReleasePool() : pool(objc_autoreleasePoolPush()) {}
    ~AutoReleasePool() { objc_autoreleasePoolPop(pool); }
};
} // namespace

int64_t mac_clipboard_change_count()
{
    AutoReleasePool pool;
    id pboardClass = reinterpret_cast<id>(objc_getClass("NSPasteboard"));
    if (!pboardClass)
        return 0;
    id pboard = reinterpret_cast<id (*)(id, SEL)>(objc_msgSend)(pboardClass, sel_registerName("generalPasteboard"));
    if (!pboard)
        return 0;
    return reinterpret_cast<int64_t (*)(id, SEL)>(objc_msgSend)(pboard, sel_registerName("changeCount"));
}

rust::String mac_clipboard_read_text(bool &is_private)
{
    AutoReleasePool pool;
    is_private = false;
    id pboardClass = reinterpret_cast<id>(objc_getClass("NSPasteboard"));
    if (!pboardClass)
        return rust::String();
    id pboard = reinterpret_cast<id (*)(id, SEL)>(objc_msgSend)(pboardClass, sel_registerName("generalPasteboard"));
    if (!pboard)
        return rust::String();

    id strClass = reinterpret_cast<id>(objc_getClass("NSString"));
    if (!strClass)
        return rust::String();

    id concealed = reinterpret_cast<id (*)(id, SEL, const char *)>(objc_msgSend)(
        strClass, sel_registerName("stringWithUTF8String:"), "org.nspasteboard.ConcealedType");
    id transient = reinterpret_cast<id (*)(id, SEL, const char *)>(objc_msgSend)(
        strClass, sel_registerName("stringWithUTF8String:"), "org.nspasteboard.TransientType");
    id autoGen = reinterpret_cast<id (*)(id, SEL, const char *)>(objc_msgSend)(
        strClass, sel_registerName("stringWithUTF8String:"), "org.nspasteboard.AutoGeneratedType");
    id plainTextType = reinterpret_cast<id (*)(id, SEL, const char *)>(objc_msgSend)(
        strClass, sel_registerName("stringWithUTF8String:"), "public.utf8-plain-text");

    for (int attempt = 0; attempt < 2; ++attempt) {
        int64_t countBefore = reinterpret_cast<int64_t (*)(id, SEL)>(objc_msgSend)(pboard, sel_registerName("changeCount"));

        id types = reinterpret_cast<id (*)(id, SEL)>(objc_msgSend)(pboard, sel_registerName("types"));
        if (types) {
            if ((concealed && reinterpret_cast<bool (*)(id, SEL, id)>(objc_msgSend)(types, sel_registerName("containsObject:"), concealed))
                || (transient && reinterpret_cast<bool (*)(id, SEL, id)>(objc_msgSend)(types, sel_registerName("containsObject:"), transient))
                || (autoGen && reinterpret_cast<bool (*)(id, SEL, id)>(objc_msgSend)(types, sel_registerName("containsObject:"), autoGen))) {
                int64_t countAfter = reinterpret_cast<int64_t (*)(id, SEL)>(objc_msgSend)(pboard, sel_registerName("changeCount"));
                if (countBefore == countAfter) {
                    is_private = true;
                    return rust::String();
                }
                continue;
            }
        }

        id str = reinterpret_cast<id (*)(id, SEL, id)>(objc_msgSend)(pboard, sel_registerName("stringForType:"), plainTextType);
        int64_t countAfter = reinterpret_cast<int64_t (*)(id, SEL)>(objc_msgSend)(pboard, sel_registerName("changeCount"));
        if (countBefore != countAfter) {
            continue;
        }

        if (str) {
            const char *utf8 = reinterpret_cast<const char * (*)(id, SEL)>(objc_msgSend)(str, sel_registerName("UTF8String"));
            if (utf8)
                return rust::String(utf8);
        }
        return rust::String();
    }

    is_private = false;
    return rust::String();
}

bool mac_clipboard_write_text(rust::Str text, bool is_private)
{
    AutoReleasePool pool;
    id pboardClass = reinterpret_cast<id>(objc_getClass("NSPasteboard"));
    if (!pboardClass)
        return false;
    id pboard = reinterpret_cast<id (*)(id, SEL)>(objc_msgSend)(pboardClass, sel_registerName("generalPasteboard"));
    if (!pboard)
        return false;

    reinterpret_cast<void (*)(id, SEL)>(objc_msgSend)(pboard, sel_registerName("clearContents"));

    id strClass = reinterpret_cast<id>(objc_getClass("NSString"));
    if (!strClass)
        return false;

    const std::string text_str(text.data(), text.size());
    id nsStr = reinterpret_cast<id (*)(id, SEL, const char *)>(objc_msgSend)(
        strClass, sel_registerName("stringWithUTF8String:"), text_str.c_str());
    if (!nsStr)
        return false;

    id plainTextType = reinterpret_cast<id (*)(id, SEL, const char *)>(objc_msgSend)(
        strClass, sel_registerName("stringWithUTF8String:"), "public.utf8-plain-text");

    id arrClass = reinterpret_cast<id>(objc_getClass("NSArray"));
    if (!arrClass)
        return false;

    if (is_private) {
        id concealed = reinterpret_cast<id (*)(id, SEL, const char *)>(objc_msgSend)(
            strClass, sel_registerName("stringWithUTF8String:"), "org.nspasteboard.ConcealedType");
        id transient = reinterpret_cast<id (*)(id, SEL, const char *)>(objc_msgSend)(
            strClass, sel_registerName("stringWithUTF8String:"), "org.nspasteboard.TransientType");
        const id items[] = { plainTextType, concealed, transient };
        id types = reinterpret_cast<id (*)(id, SEL, const id *, unsigned long)>(objc_msgSend)(
            arrClass, sel_registerName("arrayWithObjects:count:"), items, 3);
        reinterpret_cast<void (*)(id, SEL, id, id)>(objc_msgSend)(
            pboard, sel_registerName("declareTypes:owner:"), types, nullptr);
        bool ok = reinterpret_cast<bool (*)(id, SEL, id, id)>(objc_msgSend)(
            pboard, sel_registerName("setString:forType:"), nsStr, plainTextType);
        if (!ok)
            return false;
        id dataClass = reinterpret_cast<id>(objc_getClass("NSData"));
        if (dataClass) {
            id emptyData = reinterpret_cast<id (*)(id, SEL)>(objc_msgSend)(dataClass, sel_registerName("data"));
            reinterpret_cast<bool (*)(id, SEL, id, id)>(objc_msgSend)(
                pboard, sel_registerName("setData:forType:"), emptyData, concealed);
            reinterpret_cast<bool (*)(id, SEL, id, id)>(objc_msgSend)(
                pboard, sel_registerName("setData:forType:"), emptyData, transient);
        }
        return true;
    } else {
        const id items[] = { plainTextType };
        id types = reinterpret_cast<id (*)(id, SEL, const id *, unsigned long)>(objc_msgSend)(
            arrClass, sel_registerName("arrayWithObjects:count:"), items, 1);
        reinterpret_cast<void (*)(id, SEL, id, id)>(objc_msgSend)(
            pboard, sel_registerName("declareTypes:owner:"), types, nullptr);
        return reinterpret_cast<bool (*)(id, SEL, id, id)>(objc_msgSend)(
            pboard, sel_registerName("setString:forType:"), nsStr, plainTextType);
    }
}

// Shows or hides the Dock icon (and the menu bar, and the Cmd+Tab entry): a
// regular app has them, an accessory one lives in the menu bar tray alone.
// Showing it again brings the app to the front.
void mac_set_dock_visible(bool visible)
{
    AutoReleasePool pool;
    id app = reinterpret_cast<id (*)(id, SEL)>(objc_msgSend)(
        reinterpret_cast<id>(objc_getClass("NSApplication")), sel_registerName("sharedApplication"));
    if (!app)
        return;
    // NSApplicationActivationPolicyRegular = 0, NSApplicationActivationPolicyAccessory = 1.
    reinterpret_cast<bool (*)(id, SEL, long)>(objc_msgSend)(app, sel_registerName("setActivationPolicy:"), visible ? 0 : 1);
    if (!visible)
        return;
    // `activate` from macOS 14 on; `activateIgnoringOtherApps:` is deprecated there.
    const SEL activate = sel_registerName("activate");
    if (reinterpret_cast<bool (*)(id, SEL, SEL)>(objc_msgSend)(app, sel_registerName("respondsToSelector:"), activate))
        reinterpret_cast<void (*)(id, SEL)>(objc_msgSend)(app, activate);
    else
        reinterpret_cast<void (*)(id, SEL, bool)>(objc_msgSend)(app, sel_registerName("activateIgnoringOtherApps:"), true);
}
#else
void mac_set_dock_visible(bool)
{
}

int64_t mac_clipboard_change_count()
{
    return 0;
}

rust::String mac_clipboard_read_text(bool &is_private)
{
    is_private = false;
    return rust::String();
}

bool mac_clipboard_write_text(rust::Str /*text*/, bool /*is_private*/)
{
    return false;
}
#endif

int64_t mac_local_offset_ms(int64_t at_ms)
{
    const QDateTime dt = QDateTime::fromMSecsSinceEpoch(at_ms, QTimeZone::systemTimeZone());
    return static_cast<int64_t>(dt.offsetFromUtc()) * 1000;
}

uint64_t mac_free_space(rust::Str path, bool &ok)
{
    ok = false;
    const std::string pathStr(path.data(), path.size());
    QString qpath = QString::fromStdString(pathStr);
    QFileInfo info(qpath);
    while (!info.exists() && !qpath.isEmpty()) {
        const QString parent = info.dir().absolutePath();
        if (parent == qpath)
            break;
        qpath = parent;
        info.setFile(qpath);
    }
    const QStorageInfo storage(qpath);
    if (!storage.isValid() || !storage.isReady())
        return 0;
    const qint64 available = storage.bytesAvailable();
    if (available < 0)
        return 0;
    ok = true;
    return static_cast<uint64_t>(available);
}

#if defined(__linux__) || defined(__APPLE__)
namespace {
std::atomic<bool> &qtEventLoopRunning()
{
    static std::atomic<bool> running { false };
    return running;
}

#ifdef __linux__
struct LinuxClipboardWatch {
    std::mutex mutex;
    std::condition_variable cv;
    std::atomic<uint64_t> seq { 1 };
};

LinuxClipboardWatch &linuxClipboardWatch()
{
    static LinuxClipboardWatch *watch = new LinuxClipboardWatch();
    return *watch;
}
#endif

struct LinuxTrayState {
    QPointer<QSystemTrayIcon> icon;
    QPointer<QMenu> menu;
    QPointer<QAction> takePhotoAction;
    QPointer<QAction> scanDocumentAction;
    QPointer<QAction> findPhoneAction;
    QPointer<QAction> openLinkAction;
    QPointer<QAction> pauseAction;
    QPointer<QAction> showIslandAction;
    bool phoneActionsEnabled = false;
    bool islandHidden = false;
#ifdef __APPLE__
    // The menu bar item is the native one (mac_status_item.mm), not `icon`.
    bool nativeItem = false;
#endif
    std::mutex mutex;
    std::condition_variable cv;
    std::deque<std::string> actions;
};

LinuxTrayState &linuxTray()
{
    static LinuxTrayState *state = new LinuxTrayState();
    return *state;
}

void pushTrayAction(const char *action)
{
    auto &st = linuxTray();
    {
        std::lock_guard<std::mutex> lock(st.mutex);
        st.actions.emplace_back(action);
    }
    st.cv.notify_all();
}

template <typename F>
void runOnQtMainThread(F &&fn)
{
    QCoreApplication *app = QCoreApplication::instance();
    if (!app)
        return;
    if (QThread::currentThread() == app->thread()) {
        fn();
    } else {
        QMetaObject::invokeMethod(app, std::forward<F>(fn), Qt::QueuedConnection);
    }
}

template <typename F>
bool runOnQtMainThreadSync(F &&fn, uint32_t timeout_ms = 500)
{
    QCoreApplication *app = QCoreApplication::instance();
    if (!app)
        return false;
    if (QThread::currentThread() == app->thread()) {
        fn();
        return true;
    }
    if (!qtEventLoopRunning().load(std::memory_order_acquire))
        return false;
    struct SyncState {
        std::mutex mutex;
        std::condition_variable cv;
        bool started = false;
        bool done = false;
        bool cancelled = false;
    };
    auto state = std::make_shared<SyncState>();
    auto task = std::make_shared<std::decay_t<F>>(std::forward<F>(fn));
    QMetaObject::invokeMethod(
        app,
        [state, task]() {
            {
                // `fn` often captures the caller's stack by reference, so it
                // must never run after the caller has given up and returned.
                std::lock_guard<std::mutex> lock(state->mutex);
                if (state->cancelled)
                    return;
                state->started = true;
            }
            (*task)();
            {
                std::lock_guard<std::mutex> lock(state->mutex);
                state->done = true;
            }
            state->cv.notify_all();
        },
        Qt::QueuedConnection);
    std::unique_lock<std::mutex> lock(state->mutex);
    if (state->cv.wait_for(lock, std::chrono::milliseconds(timeout_ms), [&state]() {
            return state->done;
        }))
        return true;
    if (!state->started) {
        state->cancelled = true;
        return false;
    }
    // It is already running on the main thread: wait so it can't outlive our stack.
    state->cv.wait(lock, [&state]() { return state->done; });
    return true;
}
} // namespace
#endif

#ifdef __APPLE__
// mac_status_item.mm: NectarLink's menu bar item, native so it can show
// what's live (Nectar Island in the menu bar). Main thread.
extern "C" {
bool nl_mac_status_item_create(void *menu);
void nl_mac_status_item_destroy(void);
void nl_mac_status_item_set_icon(const char *path, bool is_template);
void nl_mac_status_item_set_tooltip(const char *tooltip);
}

// The menu bar item's clicks, into the tray's action queue.
extern "C" void nl_mac_tray_push_action(const char *action)
{
    if (action)
        pushTrayAction(action);
}

namespace {
// Reopens the main window when the Dock icon is clicked while NectarLink
// lives in the menu bar alone.
class MacDockReopenFilter final : public QObject {
public:
    using QObject::QObject;

protected:
    bool eventFilter(QObject *watched, QEvent *event) override
    {
        if (event->type() == QEvent::ApplicationActivate) {
            const auto windows = QGuiApplication::topLevelWindows();
            const bool anyVisible = std::any_of(windows.begin(), windows.end(), [](const QWindow *w) {
                return w && w->isVisible();
            });
            if (!anyVisible)
                pushTrayAction("OPEN");
        }
        return QObject::eventFilter(watched, event);
    }
};
} // namespace
#endif

#if defined(__linux__) || defined(__APPLE__)
namespace {
// This process's arguments, as the kernel has them.
std::vector<std::string> processArguments()
{
    std::vector<std::string> args;
#ifdef __linux__
    std::ifstream cmdline("/proc/self/cmdline", std::ios::binary);
    std::string arg;
    while (std::getline(cmdline, arg, '\0'))
        args.push_back(arg);
#elif defined(__APPLE__)
    const int argc = *_NSGetArgc();
    char **argv = *_NSGetArgv();
    for (int i = 0; i < argc && argv && argv[i]; ++i)
        args.emplace_back(argv[i]);
#endif
    if (args.empty())
        args.emplace_back("nectarlink");
    return args;
}
} // namespace
#endif

#if defined(__linux__) && NECTARLINK_HAS_LAYER_SHELL
namespace {
template <typename T, typename = void>
struct HasActivateOnShow : std::false_type {};
template <typename T>
struct HasActivateOnShow<T, std::void_t<decltype(std::declval<T *>()->setActivateOnShow(false))>>
    : std::true_type {};

template <typename T, typename = void>
struct HasWantsActiveScreen : std::false_type {};
template <typename T>
struct HasWantsActiveScreen<T, std::void_t<decltype(std::declval<T *>()->setWantsToBeOnActiveScreen(true))>>
    : std::true_type {};

bool layerShellPluginAvailable()
{
    static const bool available = []() {
        for (const QString &base : QCoreApplication::libraryPaths()) {
            const QDir dir(base + QStringLiteral("/wayland-shell-integration"));
            if (!dir.entryList({ QStringLiteral("*layer-shell*.so") }, QDir::Files).isEmpty())
                return true;
        }
        return false;
    }();
    return available;
}

void syncIslandLayer(QWindow *win, LayerShellQt::Window *ls)
{
    if (!win || !ls)
        return;

    const QString pos = win->property("position").toString();
    const bool atBottom = win->property("atBottom").toBool();

    // Match IslandWindow.qml's edge (8 px) and horizontal side (6 px) offsets.
    constexpr int kEdgeMargin = 8;
    constexpr int kSideMargin = 6;
    const LayerShellQt::Window::Anchor vAnchor =
        atBottom ? LayerShellQt::Window::AnchorBottom : LayerShellQt::Window::AnchorTop;
    const int top = atBottom ? 0 : kEdgeMargin;
    const int bottom = atBottom ? kEdgeMargin : 0;

    LayerShellQt::Window::Anchors anchors(vAnchor);
    QMargins margins(0, top, 0, bottom);
    if (pos == QLatin1String("left")) {
        anchors |= LayerShellQt::Window::AnchorLeft;
        margins.setLeft(kSideMargin);
    } else if (pos == QLatin1String("right")) {
        anchors |= LayerShellQt::Window::AnchorRight;
        margins.setRight(kSideMargin);
    }

    if (ls->anchors() == anchors && ls->margins() == margins)
        return;
    ls->setAnchors(anchors);
    ls->setMargins(margins);
    if (win->isVisible())
        win->requestUpdate();
}

void syncLaserLayer(QWindow *win, LayerShellQt::Window *ls)
{
    if (!win || !ls)
        return;

    const int tx = win->property("targetX").toInt();
    const int ty = win->property("targetY").toInt();
    const QMargins margins(std::max(0, tx), std::max(0, ty), 0, 0);
    if (ls->margins() == margins)
        return;
    ls->setMargins(margins);
    if (win->isVisible())
        win->requestUpdate();
}

// Promotes NectarLink's overlay windows (Island, Shelf, Laser) to native
// wlr-layer-shell surfaces on Wayland compositors that advertise
// zwlr_layer_shell_v1, leaving MainWindow and MirrorWindow as xdg_toplevels.
void attachLayerShellOverlay(QWindow *win)
{
    if (!win)
        return;

    const QString name = win->objectName();
    const bool isIsland = name == QLatin1String("nectarIsland");
    const bool isShelf = name == QLatin1String("nectarShelf");
    const bool isLaser = name == QLatin1String("nectarLaser");
    if (!isIsland && !isShelf && !isLaser)
        return;

    if (win->property("_nl_ls_attached").toBool()) {
        if (isIsland)
            syncIslandLayer(win, LayerShellQt::Window::get(win));
        else if (isLaser)
            syncLaserLayer(win, LayerShellQt::Window::get(win));
#if NECTARLINK_HAS_SHELF_FOCUS_GRAB
        else if (isShelf)
            syncShelfFocusGrab(win);
#endif
        return;
    }

    // LayerShellQt::Window must be attached before the QWindow becomes visible;
    // if a window slipped through already visible, tear down its xdg surface
    // once and re-show it as a layer surface.
    const bool wasVisible = win->isVisible();
    if (wasVisible) {
        win->hide();
        win->destroy();
    }

    auto *ls = LayerShellQt::Window::get(win);
    ls->setExclusiveZone(-1);
    if constexpr (HasActivateOnShow<LayerShellQt::Window>::value)
        ls->setActivateOnShow(isShelf);
    if constexpr (HasWantsActiveScreen<LayerShellQt::Window>::value) {
        ls->setWantsToBeOnActiveScreen(true);
    } else {
        ls->setScreenConfiguration(LayerShellQt::Window::ScreenFromCompositor);
    }

    if (isIsland) {
        ls->setLayer(LayerShellQt::Window::LayerTop);
        ls->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityNone);
        ls->setScope(QStringLiteral("nectarlink-island"));
        win->setProperty("layerShellActive", true);
        win->setProperty("_nl_ls_attached", true);
        syncIslandLayer(win, ls);
    } else if (isShelf) {
        ls->setLayer(LayerShellQt::Window::LayerTop);
        ls->setAnchors(LayerShellQt::Window::Anchors(LayerShellQt::Window::AnchorRight));
        ls->setMargins(QMargins(0, 0, 12, 0));
        ls->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityOnDemand);
        ls->setScope(QStringLiteral("nectarlink-shelf"));
        win->setProperty("_nl_ls_attached", true);
#if NECTARLINK_HAS_SHELF_FOCUS_GRAB
        syncShelfFocusGrab(win);
#endif
    } else if (isLaser) {
        ls->setLayer(LayerShellQt::Window::LayerOverlay);
        ls->setAnchors(LayerShellQt::Window::Anchors(
            LayerShellQt::Window::AnchorTop | LayerShellQt::Window::AnchorLeft));
        ls->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityNone);
        ls->setScope(QStringLiteral("nectarlink-laser"));
        win->setProperty("_nl_ls_attached", true);
        syncLaserLayer(win, ls);
    }

    if (wasVisible)
        win->show();
}

class WaylandLayerShellFilter final : public QObject {
public:
    using QObject::QObject;

protected:
    bool eventFilter(QObject *watched, QEvent *event) override
    {
        if (event->type() == QEvent::Show) {
            if (auto *win = qobject_cast<QWindow *>(watched)) {
                if (win->property("_nl_ls_attached").toBool()) {
                    const QString name = win->objectName();
                    if (name == QLatin1String("nectarIsland"))
                        syncIslandLayer(win, LayerShellQt::Window::get(win));
                    else if (name == QLatin1String("nectarLaser"))
                        syncLaserLayer(win, LayerShellQt::Window::get(win));
                }
            }
        }
        return QObject::eventFilter(watched, event);
    }
};
} // namespace
#endif

bool linux_layer_shell_ready()
{
#if defined(__linux__) && NECTARLINK_HAS_LAYER_SHELL
    return QGuiApplication::platformName().startsWith(QLatin1String("wayland"))
        && layerShellPluginAvailable();
#else
    return false;
#endif
}

void linux_attach_layer_shell_overlays()
{
#if defined(__linux__) && NECTARLINK_HAS_LAYER_SHELL
    if (!linux_layer_shell_ready())
        return;
    for (QWindow *win : QGuiApplication::topLevelWindows())
        attachLayerShellOverlay(win);
#endif
}

std::unique_ptr<QGuiApplication> create_qt_app()
{
#if defined(__linux__) || defined(__APPLE__)
    // The real arguments, as on the other systems: QML reads --minimized and
    // --send-to from them (#336). Qt keeps pointers to them, so they live on.
    static std::vector<std::string> s_args = processArguments();
    static std::vector<char *> s_argv_list = [] {
        std::vector<char *> list;
        for (std::string &arg : s_args)
            list.push_back(arg.data());
        list.push_back(nullptr);
        return list;
    }();
    static int s_argc = static_cast<int>(s_args.size());
#ifdef __linux__
    // Let Linux desktops such as COSMIC provide the file picker through the portal.
    if (!qEnvironmentVariableIsSet("QT_QPA_PLATFORMTHEME"))
        qputenv("QT_QPA_PLATFORMTHEME", "xdgdesktopportal");
#endif
    auto app = std::unique_ptr<QGuiApplication>(new QApplication(s_argc, s_argv_list.data()));
#ifdef __linux__
    // On Wayland this is the app id, which is how the dock finds our icon and name.
    QGuiApplication::setDesktopFileName(QStringLiteral("nectarlink"));
#if NECTARLINK_HAS_LAYER_SHELL
    if (linux_layer_shell_ready())
        app->installEventFilter(new WaylandLayerShellFilter(app.get()));
#endif
#endif
    QObject::connect(app.get(), &QCoreApplication::aboutToQuit, app.get(), []() {
        qtEventLoopRunning().store(false, std::memory_order_release);
    });
    QMetaObject::invokeMethod(
        app.get(),
        []() {
            qtEventLoopRunning().store(true, std::memory_order_release);
        },
        Qt::QueuedConnection);
#ifdef __linux__
    if (QClipboard *cb = QGuiApplication::clipboard()) {
        QObject::connect(cb, &QClipboard::dataChanged, cb, []() {
            linux_clipboard_notify_external();
        });
    }
#endif
    return app;
#else
    static int s_argc = 1;
    static char s_arg0[] = "nectarlink";
    static char *s_argv[] = { s_arg0, nullptr };
    return std::make_unique<QGuiApplication>(s_argc, s_argv);
#endif
}

#ifdef __linux__
// The desktop's double-click time, read on the GUI thread when the tray is set
// up and on each click, for the tray thread that tells one click from two (#914).
static std::atomic<uint32_t> &linuxTrayDoubleClickMs()
{
    static std::atomic<uint32_t> ms { 400 };
    return ms;
}

static void readLinuxDoubleClickTime()
{
    const int ms = QGuiApplication::styleHints()->mouseDoubleClickInterval();
    linuxTrayDoubleClickMs().store(ms > 0 ? static_cast<uint32_t>(ms) : 400u, std::memory_order_relaxed);
}
#endif

void linux_tray_setup(
    rust::Str icon_path,
    rust::Str tooltip,
    rust::Str open_label,
    rust::Str now_playing_label,
    rust::Str command_palette_label,
    rust::Str shelf_label,
    rust::Str take_photo_label,
    rust::Str scan_document_label,
    rust::Str find_phone_label,
    rust::Str open_link_label,
    rust::Str pause_notifications_label,
    rust::Str show_island_label,
    rust::Str quit_label)
{
#if defined(__linux__) || defined(__APPLE__)
    const QString iconPath = QString::fromUtf8(icon_path.data(), static_cast<qsizetype>(icon_path.size()));
    const QString tooltipStr = QString::fromUtf8(tooltip.data(), static_cast<qsizetype>(tooltip.size()));
    const QString openStr = QString::fromUtf8(open_label.data(), static_cast<qsizetype>(open_label.size()));
    const QString nowPlayingStr = QString::fromUtf8(now_playing_label.data(), static_cast<qsizetype>(now_playing_label.size()));
    const QString paletteStr = QString::fromUtf8(command_palette_label.data(), static_cast<qsizetype>(command_palette_label.size()));
    const QString shelfStr = QString::fromUtf8(shelf_label.data(), static_cast<qsizetype>(shelf_label.size()));
    const QString photoStr = QString::fromUtf8(take_photo_label.data(), static_cast<qsizetype>(take_photo_label.size()));
    const QString scanStr = QString::fromUtf8(scan_document_label.data(), static_cast<qsizetype>(scan_document_label.size()));
    const QString findPhoneStr = QString::fromUtf8(find_phone_label.data(), static_cast<qsizetype>(find_phone_label.size()));
    const QString openLinkStr = QString::fromUtf8(open_link_label.data(), static_cast<qsizetype>(open_link_label.size()));
    const QString pauseStr = QString::fromUtf8(pause_notifications_label.data(), static_cast<qsizetype>(pause_notifications_label.size()));
    const QString showIslandStr = QString::fromUtf8(show_island_label.data(), static_cast<qsizetype>(show_island_label.size()));
    const QString quitStr = QString::fromUtf8(quit_label.data(), static_cast<qsizetype>(quit_label.size()));

    runOnQtMainThread([=]() {
        if (!qobject_cast<QApplication *>(QCoreApplication::instance()))
            return;
        auto &st = linuxTray();
#ifdef __APPLE__
        // The native item goes before the menu it shows.
        if (st.nativeItem) {
            nl_mac_status_item_destroy();
            st.nativeItem = false;
        }
#endif
        if (st.icon) {
            st.icon->hide();
            delete st.icon.data();
        }
        if (st.menu) {
            delete st.menu.data();
        }
        {
            std::lock_guard<std::mutex> lock(st.mutex);
            st.actions.clear();
        }

        // Menu order matches win/tray.rs:
        // Take Photo, Scan Document, Separator, Open, Now playing, Command Palette, Shelf, Find Phone, Open Link, Separator, Quit.
        const bool enabled = st.phoneActionsEnabled;
        auto *menu = new QMenu();
        QAction *takePhoto = menu->addAction(photoStr);
        takePhoto->setEnabled(enabled);
        QObject::connect(takePhoto, &QAction::triggered, menu, []() { pushTrayAction("TAKE_PHOTO"); });

        QAction *scanDoc = menu->addAction(scanStr);
        scanDoc->setEnabled(enabled);
        QObject::connect(scanDoc, &QAction::triggered, menu, []() { pushTrayAction("SCAN_DOCUMENT"); });

        menu->addSeparator();
        QObject::connect(menu->addAction(openStr), &QAction::triggered, menu, []() { pushTrayAction("OPEN"); });
        if (!nowPlayingStr.isEmpty()) {
            QObject::connect(menu->addAction(nowPlayingStr), &QAction::triggered, menu, []() { pushTrayAction("NOW_PLAYING"); });
        }
        QObject::connect(menu->addAction(paletteStr), &QAction::triggered, menu, []() { pushTrayAction("COMMAND_PALETTE"); });
        QObject::connect(menu->addAction(shelfStr), &QAction::triggered, menu, []() { pushTrayAction("SHELF"); });

        QAction *showIsland = menu->addAction(showIslandStr);
        showIsland->setVisible(st.islandHidden);
        QObject::connect(showIsland, &QAction::triggered, menu, []() { pushTrayAction("SHOW_ISLAND"); });

        QAction *findPhone = menu->addAction(findPhoneStr);
        findPhone->setEnabled(enabled);
        QObject::connect(findPhone, &QAction::triggered, menu, []() { pushTrayAction("FIND_PHONE"); });

        QAction *openLink = menu->addAction(openLinkStr);
        openLink->setEnabled(enabled);
        QObject::connect(openLink, &QAction::triggered, menu, []() { pushTrayAction("OPEN_LINK"); });

        QAction *pause = menu->addAction(pauseStr);
        QObject::connect(pause, &QAction::triggered, menu, []() { pushTrayAction("PAUSE_NOTIFICATIONS"); });

        menu->addSeparator();
        QObject::connect(menu->addAction(quitStr), &QAction::triggered, menu, []() { pushTrayAction("QUIT"); });

        st.menu = menu;
        st.takePhotoAction = takePhoto;
        st.scanDocumentAction = scanDoc;
        st.findPhoneAction = findPhone;
        st.openLinkAction = openLink;
        st.pauseAction = pause;
        st.showIslandAction = showIsland;

#ifdef __APPLE__
        // The native menu bar item with this menu; Qt's tray icon only when it can't be made.
        if (nl_mac_status_item_create(static_cast<void *>(menu->toNSMenu()))) {
            st.nativeItem = true;
            nl_mac_status_item_set_tooltip(tooltipStr.toUtf8().constData());
            if (!iconPath.isEmpty())
                nl_mac_status_item_set_icon(iconPath.toUtf8().constData(), false);
            if (auto *app = QCoreApplication::instance())
                app->installEventFilter(new MacDockReopenFilter(menu));
            return;
        }
#endif

#ifdef __linux__
        readLinuxDoubleClickTime();
#endif
        auto *tray = new QSystemTrayIcon(QCoreApplication::instance());
        QIcon icon = appIcon();
        if (icon.isNull() && !iconPath.isEmpty())
            icon = QIcon(iconPath);
        tray->setIcon(icon);
        tray->setToolTip(tooltipStr);
        tray->setContextMenu(menu);
        QObject::connect(tray, &QSystemTrayIcon::activated, tray, [](QSystemTrayIcon::ActivationReason reason) {
#ifdef __linux__
            // The tray thread decides what each click does (tray_clicks.rs).
            readLinuxDoubleClickTime();
            if (reason == QSystemTrayIcon::Trigger)
                pushTrayAction("LEFT_CLICK");
            else if (reason == QSystemTrayIcon::DoubleClick)
                pushTrayAction("DOUBLE_CLICK");
            else if (reason == QSystemTrayIcon::MiddleClick)
                pushTrayAction("MIDDLE_CLICK");
#else
            if (reason == QSystemTrayIcon::Trigger || reason == QSystemTrayIcon::DoubleClick)
                pushTrayAction("OPEN");
#endif
        });
        tray->show();

#ifdef __APPLE__
        // Reopen the main window when the user clicks the Dock icon while hidden in the tray.
        if (auto *app = QCoreApplication::instance()) {
            app->installEventFilter(new MacDockReopenFilter(tray));
        }
#endif

        st.icon = tray;
    });
#else
    (void)icon_path;
    (void)tooltip;
    (void)open_label;
    (void)now_playing_label;
    (void)command_palette_label;
    (void)shelf_label;
    (void)take_photo_label;
    (void)scan_document_label;
    (void)find_phone_label;
    (void)open_link_label;
    (void)pause_notifications_label;
    (void)show_island_label;
    (void)quit_label;
#endif
}

void linux_tray_set_pause_label(rust::Str label)
{
#if defined(__linux__) || defined(__APPLE__)
    const QString text = QString::fromUtf8(label.data(), static_cast<qsizetype>(label.size()));
    runOnQtMainThread([text]() {
        if (auto *action = linuxTray().pauseAction.data())
            action->setText(text);
    });
#else
    (void)label;
#endif
}

void linux_tray_set_tooltip(rust::Str tooltip)
{
#if defined(__linux__) || defined(__APPLE__)
    const QString tooltipStr = QString::fromUtf8(tooltip.data(), static_cast<qsizetype>(tooltip.size()));
    runOnQtMainThread([tooltipStr]() {
#ifdef __APPLE__
        if (linuxTray().nativeItem) {
            nl_mac_status_item_set_tooltip(tooltipStr.toUtf8().constData());
            return;
        }
#endif
        if (auto *icon = linuxTray().icon.data())
            icon->setToolTip(tooltipStr);
    });
#else
    (void)tooltip;
#endif
}

void linux_tray_set_one_colour(bool one_colour, rust::Str icon_name, rust::Str icon_path)
{
#if defined(__linux__)
    const QString name = QString::fromUtf8(icon_name.data(), static_cast<qsizetype>(icon_name.size()));
    const QString path = QString::fromUtf8(icon_path.data(), static_cast<qsizetype>(icon_path.size()));
    runOnQtMainThread([one_colour, name, path]() {
        auto *tray = linuxTray().icon.data();
        if (!tray)
            return;
        // A theme icon goes to the panel by name, so a panel that recolors
        // icons (KDE Plasma) matches it to its own colors (#555).
        QIcon icon = one_colour ? QIcon::fromTheme(name) : QIcon();
        if (icon.isNull())
            icon = appIcon();
        if (icon.isNull() && !path.isEmpty())
            icon = QIcon(path);
        tray->setIcon(icon);
    });
#elif defined(__APPLE__)
    (void)icon_name;
    const QString path = QString::fromUtf8(icon_path.data(), static_cast<qsizetype>(icon_path.size()));
    runOnQtMainThread([one_colour, path]() {
        if (linuxTray().nativeItem) {
            // A template image when it's the one-colour glyph.
            if (!path.isEmpty())
                nl_mac_status_item_set_icon(path.toUtf8().constData(), one_colour);
            return;
        }
        auto *tray = linuxTray().icon.data();
        if (!tray)
            return;
        QIcon icon;
        if (one_colour && !path.isEmpty()) {
            // A black glyph at 2x, as a mask: the menu bar draws it white or
            // black to match itself (a template image).
            QPixmap glyph(path);
            if (!glyph.isNull()) {
                glyph.setDevicePixelRatio(2.0);
                icon = QIcon(glyph);
                icon.setIsMask(true);
            }
        }
        if (icon.isNull())
            icon = appIcon();
        if (icon.isNull() && !path.isEmpty())
            icon = QIcon(path);
        tray->setIcon(icon);
    });
#else
    (void)one_colour;
    (void)icon_name;
    (void)icon_path;
#endif
}

void linux_tray_set_find_phone_enabled(bool enabled)
{
#if defined(__linux__) || defined(__APPLE__)
    runOnQtMainThread([enabled]() {
        auto &st = linuxTray();
        st.phoneActionsEnabled = enabled;
        if (auto *act = st.takePhotoAction.data())
            act->setEnabled(enabled);
        if (auto *act = st.scanDocumentAction.data())
            act->setEnabled(enabled);
        if (auto *act = st.findPhoneAction.data())
            act->setEnabled(enabled);
        if (auto *act = st.openLinkAction.data())
            act->setEnabled(enabled);
    });
#else
    (void)enabled;
#endif
}

void linux_tray_set_island_hidden(bool hidden)
{
#if defined(__linux__) || defined(__APPLE__)
    runOnQtMainThread([hidden]() {
        auto &st = linuxTray();
        st.islandHidden = hidden;
        if (auto *act = st.showIslandAction.data())
            act->setVisible(hidden);
    });
#else
    (void)hidden;
#endif
}

void linux_tray_teardown()
{
#if defined(__linux__) || defined(__APPLE__)
    auto &st = linuxTray();
    st.cv.notify_all();
    runOnQtMainThread([]() {
        auto &s = linuxTray();
#ifdef __APPLE__
        // Before the menu it shows.
        if (s.nativeItem) {
            nl_mac_status_item_destroy();
            s.nativeItem = false;
        }
#endif
        if (s.icon) {
            s.icon->hide();
            delete s.icon.data();
        }
        if (s.menu) {
            delete s.menu.data();
        }
        s.takePhotoAction = nullptr;
        s.scanDocumentAction = nullptr;
        s.findPhoneAction = nullptr;
        s.openLinkAction = nullptr;
        s.pauseAction = nullptr;
        s.showIslandAction = nullptr;
    });
#endif
}

rust::String linux_tray_wait_action(uint32_t timeout_ms)
{
#if defined(__linux__) || defined(__APPLE__)
    auto &st = linuxTray();
    std::unique_lock<std::mutex> lock(st.mutex);
    if (st.actions.empty() && timeout_ms > 0) {
        st.cv.wait_for(lock, std::chrono::milliseconds(timeout_ms));
    }
    if (!st.actions.empty()) {
        std::string next = std::move(st.actions.front());
        st.actions.pop_front();
        return rust::String(next);
    }
#else
    (void)timeout_ms;
#endif
    return rust::String();
}

uint32_t linux_tray_double_click_ms()
{
#ifdef __linux__
    return linuxTrayDoubleClickMs().load(std::memory_order_relaxed);
#else
    return 400;
#endif
}

bool linux_tray_is_available()
{
#if defined(__linux__) || defined(__APPLE__)
    bool available = false;
    if (runOnQtMainThreadSync([&available]() {
            available = QSystemTrayIcon::isSystemTrayAvailable();
        })) {
        return available;
    }
#endif
    return false;
}

rust::Vec<int32_t> linux_tray_anchor()
{
    rust::Vec<int32_t> out;
#ifdef __linux__
    int32_t vals[12] = {};
    bool ok = false;
    if (runOnQtMainThreadSync([&]() {
            QRect geom;
            if (auto *icon = linuxTray().icon.data()) {
                geom = icon->geometry();
            }
            if (geom.width() <= 0 || geom.height() <= 0) {
                const QPoint pos = QCursor::pos();
                if (QGuiApplication::screenAt(pos)) {
                    geom = QRect(pos.x() - 12, pos.y() - 12, 24, 24);
                }
            }
            if (geom.width() > 0 && geom.height() > 0) {
                QScreen *screen = QGuiApplication::screenAt(geom.center());
                if (!screen)
                    screen = QGuiApplication::primaryScreen();
                if (!screen)
                    return;
                const QRect mon = screen->geometry();
                const QRect work = screen->availableGeometry();
                if (mon.width() <= 0 || mon.height() <= 0 || work.width() <= 0 || work.height() <= 0)
                    return;
                vals[0] = geom.x();
                vals[1] = geom.y();
                vals[2] = geom.width();
                vals[3] = geom.height();
                vals[4] = mon.x();
                vals[5] = mon.y();
                vals[6] = mon.width();
                vals[7] = mon.height();
                vals[8] = work.x();
                vals[9] = work.y();
                vals[10] = work.width();
                vals[11] = work.height();
                ok = true;
            }
        })
        && ok) {
        out.reserve(12);
        for (int32_t v : vals)
            out.push_back(v);
    }
#endif
    return out;
}

#ifdef __linux__
namespace {
// The media tray icon (#911): a second QSystemTrayIcon (a StatusNotifierItem
// on most desktops), apart from the main one above. Its clicks and menu picks
// queue here for linux/media_tray.rs.
struct LinuxMediaTrayState {
    QPointer<QSystemTrayIcon> icon;
    QPointer<QMenu> menu;
    QPointer<QAction> previousAction;
    QPointer<QAction> playPauseAction;
    QPointer<QAction> nextAction;
    QPointer<QAction> openAction;
    std::mutex mutex;
    std::condition_variable cv;
    std::deque<std::string> actions;
};

LinuxMediaTrayState &linuxMediaTray()
{
    static LinuxMediaTrayState *state = new LinuxMediaTrayState();
    return *state;
}

void pushMediaTrayAction(const char *action)
{
    auto &st = linuxMediaTray();
    {
        std::lock_guard<std::mutex> lock(st.mutex);
        st.actions.emplace_back(action);
    }
    st.cv.notify_all();
}

void setMediaTrayAction(QAction *action, const QString &text, bool enabled)
{
    if (!action)
        return;
    action->setText(text);
    action->setEnabled(enabled);
}
} // namespace
#endif

void linux_media_tray_show(
    rust::Str icon_name,
    rust::Str icon_path,
    rust::Str tooltip,
    rust::Str previous_label,
    bool previous_enabled,
    rust::Str play_pause_label,
    bool play_pause_enabled,
    rust::Str next_label,
    bool next_enabled,
    rust::Str open_label)
{
#ifdef __linux__
    const QString name = QString::fromUtf8(icon_name.data(), static_cast<qsizetype>(icon_name.size()));
    const QString path = QString::fromUtf8(icon_path.data(), static_cast<qsizetype>(icon_path.size()));
    const QString tip = QString::fromUtf8(tooltip.data(), static_cast<qsizetype>(tooltip.size()));
    const QString previousStr = QString::fromUtf8(previous_label.data(), static_cast<qsizetype>(previous_label.size()));
    const QString playPauseStr = QString::fromUtf8(play_pause_label.data(), static_cast<qsizetype>(play_pause_label.size()));
    const QString nextStr = QString::fromUtf8(next_label.data(), static_cast<qsizetype>(next_label.size()));
    const QString openStr = QString::fromUtf8(open_label.data(), static_cast<qsizetype>(open_label.size()));
    runOnQtMainThread([=]() {
        if (!qobject_cast<QApplication *>(QCoreApplication::instance()))
            return;
        auto &st = linuxMediaTray();
        if (!st.icon) {
            auto *menu = new QMenu();
            QAction *previous = menu->addAction(previousStr);
            QObject::connect(previous, &QAction::triggered, menu, []() { pushMediaTrayAction("PREVIOUS"); });
            QAction *playPause = menu->addAction(playPauseStr);
            QObject::connect(playPause, &QAction::triggered, menu, []() { pushMediaTrayAction("PLAY_PAUSE"); });
            QAction *next = menu->addAction(nextStr);
            QObject::connect(next, &QAction::triggered, menu, []() { pushMediaTrayAction("NEXT"); });
            menu->addSeparator();
            QAction *open = menu->addAction(openStr);
            QObject::connect(open, &QAction::triggered, menu, []() { pushMediaTrayAction("OPEN"); });

            auto *tray = new QSystemTrayIcon(QCoreApplication::instance());
            tray->setContextMenu(menu);
            QObject::connect(tray, &QSystemTrayIcon::activated, tray, [](QSystemTrayIcon::ActivationReason reason) {
                // The action thread tells one click from two (linux/media_tray.rs).
                readLinuxDoubleClickTime();
                if (reason == QSystemTrayIcon::Trigger)
                    pushMediaTrayAction("CLICK");
                else if (reason == QSystemTrayIcon::DoubleClick)
                    pushMediaTrayAction("DOUBLE_CLICK");
                else if (reason == QSystemTrayIcon::MiddleClick)
                    pushMediaTrayAction("MIDDLE_CLICK");
            });
            st.icon = tray;
            st.menu = menu;
            st.previousAction = previous;
            st.playPauseAction = playPause;
            st.nextAction = next;
            st.openAction = open;
        }
        // A theme icon goes to the panel by name, so a panel that recolors
        // icons (KDE Plasma) matches it to its own colors, as the main icon's
        // one-color look does (#555).
        QIcon icon = QIcon::fromTheme(name);
        if (icon.isNull() && !path.isEmpty())
            icon = QIcon(path);
        if (icon.isNull())
            icon = appIcon();
        st.icon->setIcon(icon);
        st.icon->setToolTip(tip);
        setMediaTrayAction(st.previousAction.data(), previousStr, previous_enabled);
        setMediaTrayAction(st.playPauseAction.data(), playPauseStr, play_pause_enabled);
        setMediaTrayAction(st.nextAction.data(), nextStr, next_enabled);
        setMediaTrayAction(st.openAction.data(), openStr, true);
        if (!st.icon->isVisible())
            st.icon->show();
    });
#else
    (void)icon_name;
    (void)icon_path;
    (void)tooltip;
    (void)previous_label;
    (void)previous_enabled;
    (void)play_pause_label;
    (void)play_pause_enabled;
    (void)next_label;
    (void)next_enabled;
    (void)open_label;
#endif
}

void linux_media_tray_hide()
{
#ifdef __linux__
    linuxMediaTray().cv.notify_all();
    runOnQtMainThread([]() {
        auto &st = linuxMediaTray();
        if (st.icon) {
            st.icon->hide();
            delete st.icon.data();
        }
        if (st.menu)
            delete st.menu.data();
        st.previousAction = nullptr;
        st.playPauseAction = nullptr;
        st.nextAction = nullptr;
        st.openAction = nullptr;
        std::lock_guard<std::mutex> lock(st.mutex);
        st.actions.clear();
    });
#endif
}

rust::String linux_media_tray_wait_action(uint32_t timeout_ms)
{
#ifdef __linux__
    auto &st = linuxMediaTray();
    std::unique_lock<std::mutex> lock(st.mutex);
    if (st.actions.empty() && timeout_ms > 0) {
        st.cv.wait_for(lock, std::chrono::milliseconds(timeout_ms));
    }
    if (!st.actions.empty()) {
        std::string next = std::move(st.actions.front());
        st.actions.pop_front();
        return rust::String(next);
    }
#else
    (void)timeout_ms;
#endif
    return rust::String();
}

bool linux_work_area(int32_t &x, int32_t &y, int32_t &w, int32_t &h)
{
#ifdef __linux__
    bool ok = false;
    int32_t rx = 0, ry = 0, rw = 0, rh = 0;
    if (runOnQtMainThreadSync([&]() {
            if (QScreen *screen = QGuiApplication::primaryScreen()) {
                const QRect avail = screen->availableGeometry();
                const qreal dpr = screen->devicePixelRatio() > 0.0 ? screen->devicePixelRatio() : 1.0;
                if (avail.width() > 0 && avail.height() > 0) {
                    rx = static_cast<int32_t>(avail.x() * dpr);
                    ry = static_cast<int32_t>(avail.y() * dpr);
                    rw = static_cast<int32_t>(avail.width() * dpr);
                    rh = static_cast<int32_t>(avail.height() * dpr);
                    ok = true;
                }
            }
        })
        && ok) {
        x = rx;
        y = ry;
        w = rw;
        h = rh;
        return true;
    }
#else
    (void)x;
    (void)y;
    (void)w;
    (void)h;
#endif
    return false;
}

bool linux_screen_geometry(int32_t &x, int32_t &y, int32_t &w, int32_t &h)
{
#ifdef __linux__
    bool ok = false;
    int32_t rx = 0, ry = 0, rw = 0, rh = 0;
    if (runOnQtMainThreadSync([&]() {
            if (QScreen *screen = QGuiApplication::primaryScreen()) {
                const QRect geom = screen->geometry();
                const qreal dpr = screen->devicePixelRatio() > 0.0 ? screen->devicePixelRatio() : 1.0;
                if (geom.width() > 0 && geom.height() > 0) {
                    rx = static_cast<int32_t>(geom.x() * dpr);
                    ry = static_cast<int32_t>(geom.y() * dpr);
                    rw = static_cast<int32_t>(geom.width() * dpr);
                    rh = static_cast<int32_t>(geom.height() * dpr);
                    ok = true;
                }
            }
        })
        && ok) {
        x = rx;
        y = ry;
        w = rw;
        h = rh;
        return true;
    }
#else
    (void)x;
    (void)y;
    (void)w;
    (void)h;
#endif
    return false;
}

void linux_set_activation_token(rust::Str token)
{
#ifdef __linux__
    if (token.empty())
        return;
    const QByteArray tok(token.data(), static_cast<qsizetype>(token.size()));
    runOnQtMainThread([tok]() {
        qputenv("XDG_ACTIVATION_TOKEN", tok);
    });
#else
    (void)token;
#endif
}

uint64_t linux_clipboard_sequence()
{
#ifdef __linux__
    return linuxClipboardWatch().seq.load(std::memory_order_acquire);
#else
    return 0;
#endif
}

uint64_t linux_clipboard_wait_change(uint64_t last_seq, uint32_t timeout_ms)
{
#ifdef __linux__
    auto &w = linuxClipboardWatch();
    uint64_t cur = w.seq.load(std::memory_order_acquire);
    if (cur != last_seq || timeout_ms == 0)
        return cur;
    std::unique_lock<std::mutex> lock(w.mutex);
    w.cv.wait_for(lock, std::chrono::milliseconds(timeout_ms), [&w, last_seq]() {
        return w.seq.load(std::memory_order_acquire) != last_seq;
    });
    return w.seq.load(std::memory_order_acquire);
#else
    (void)last_seq;
    (void)timeout_ms;
    return 0;
#endif
}

void linux_clipboard_notify_external()
{
#ifdef __linux__
    auto &w = linuxClipboardWatch();
    {
        std::lock_guard<std::mutex> lock(w.mutex);
        w.seq.fetch_add(1, std::memory_order_release);
    }
    w.cv.notify_all();
#endif
}

bool linux_clipboard_read(
    bool check_privacy,
    bool &is_private,
    bool &has_files,
    rust::String &text,
    rust::String &html,
    rust::String &rtf,
    rust::Vec<uint8_t> &png_bytes)
{
    is_private = false;
    has_files = false;
    text = rust::String();
    html = rust::String();
    rtf = rust::String();
    png_bytes.clear();
#ifdef __linux__
    bool ran = false;
    bool priv = false;
    bool files = false;
    std::string outText;
    std::string outHtml;
    std::string outRtf;
    QByteArray outPng;

    if (!runOnQtMainThreadSync([&]() {
            QClipboard *cb = QGuiApplication::clipboard();
            if (!cb)
                return;
            ran = true;
            const QMimeData *mime = cb->mimeData(QClipboard::Clipboard);
            if (!mime)
                return;

            const QStringList formats = mime->formats();
            if (check_privacy) {
                for (const QString &fmt : formats) {
                    if (fmt.compare(QStringLiteral("x-gnome-privacy-hint"), Qt::CaseInsensitive) == 0
                        || fmt.compare(QStringLiteral("ExcludeClipboardContentFromMonitorProcessing"), Qt::CaseInsensitive) == 0
                        || fmt.compare(QStringLiteral("Clipboard Viewer Ignore"), Qt::CaseInsensitive) == 0) {
                        priv = true;
                        return;
                    }
                    if (fmt.compare(QStringLiteral("x-kde-passwordManagerHint"), Qt::CaseInsensitive) == 0) {
                        const QByteArray val = mime->data(fmt).trimmed();
                        if (val.isEmpty() || QString::fromUtf8(val).trimmed().compare(QStringLiteral("secret"), Qt::CaseInsensitive) == 0) {
                            priv = true;
                            return;
                        }
                    }
                }
            }

            if (mime->hasFormat(QStringLiteral("image/png"))) {
                outPng = mime->data(QStringLiteral("image/png"));
                if (!outPng.isEmpty())
                    return;
            }
            if (mime->hasImage()) {
                const QImage img = qvariant_cast<QImage>(mime->imageData());
                if (!img.isNull()) {
                    QBuffer buf(&outPng);
                    if (buf.open(QIODevice::WriteOnly) && img.save(&buf, "PNG")) {
                        return;
                    }
                    outPng.clear();
                }
            }

            for (const QString &fmt : formats) {
                if (fmt.compare(QStringLiteral("x-special/gnome-copied-files"), Qt::CaseInsensitive) == 0
                    || fmt.compare(QStringLiteral("x-special/mate-copied-files"), Qt::CaseInsensitive) == 0) {
                    files = true;
                    return;
                }
            }
            if (mime->hasUrls()) {
                for (const QUrl &u : mime->urls()) {
                    if (u.isLocalFile()) {
                        files = true;
                        return;
                    }
                }
            }

            if (mime->hasText()) {
                outText = mime->text().toStdString();
            }
            if (mime->hasHtml()) {
                outHtml = mime->html().toStdString();
            }
            if (mime->hasFormat(QStringLiteral("text/rtf"))) {
                const QByteArray r = mime->data(QStringLiteral("text/rtf"));
                outRtf.assign(r.constData(), static_cast<size_t>(r.size()));
            } else if (mime->hasFormat(QStringLiteral("application/rtf"))) {
                const QByteArray r = mime->data(QStringLiteral("application/rtf"));
                outRtf.assign(r.constData(), static_cast<size_t>(r.size()));
            }
        })) {
        return false;
    }
    if (!ran)
        return false;

    is_private = priv;
    has_files = files;
    text = rust::String(outText);
    html = rust::String(outHtml);
    rtf = rust::String(outRtf);
    if (!outPng.isEmpty()) {
        png_bytes.reserve(static_cast<size_t>(outPng.size()));
        const auto *raw = reinterpret_cast<const uint8_t *>(outPng.constData());
        for (qsizetype i = 0; i < outPng.size(); ++i)
            png_bytes.push_back(raw[i]);
    }
    return true;
#else
    (void)check_privacy;
    return false;
#endif
}

rust::Vec<rust::String> linux_clipboard_read_files()
{
    rust::Vec<rust::String> result;
#ifdef __linux__
    std::vector<std::string> paths;
    if (runOnQtMainThreadSync([&]() {
            QClipboard *cb = QGuiApplication::clipboard();
            if (!cb)
                return;
            const QMimeData *mime = cb->mimeData(QClipboard::Clipboard);
            if (!mime)
                return;
            if (mime->hasUrls()) {
                for (const QUrl &u : mime->urls()) {
                    if (u.isLocalFile()) {
                        const QString local = u.toLocalFile();
                        if (!local.isEmpty() && QFileInfo::exists(local))
                            paths.push_back(local.toStdString());
                    }
                }
            }
            if (paths.empty()) {
                for (const char *fmt : { "x-special/gnome-copied-files", "x-special/mate-copied-files", "text/uri-list" }) {
                    const QString qfmt = QString::fromLatin1(fmt);
                    if (mime->hasFormat(qfmt)) {
                        const QString raw = QString::fromUtf8(mime->data(qfmt));
                        for (const QString &line : raw.split(QLatin1Char('\n'))) {
                            const QString trimmed = line.trimmed();
                            if (trimmed.startsWith(QStringLiteral("file://"))) {
                                const QUrl u(trimmed);
                                if (u.isLocalFile()) {
                                    const QString local = u.toLocalFile();
                                    if (!local.isEmpty() && QFileInfo::exists(local))
                                        paths.push_back(local.toStdString());
                                }
                            }
                        }
                        if (!paths.empty())
                            break;
                    }
                }
            }
        })) {
        for (const std::string &p : paths)
            result.push_back(rust::String(p));
    }
#endif
    return result;
}

bool linux_clipboard_write_text(rust::Str text, rust::Str html, rust::Str rtf, bool is_private)
{
#ifdef __linux__
    const QString qtext = QString::fromUtf8(text.data(), static_cast<qsizetype>(text.size()));
    const QString qhtml = QString::fromUtf8(html.data(), static_cast<qsizetype>(html.size()));
    const QByteArray qrtf(rtf.data(), static_cast<qsizetype>(rtf.size()));
    bool ok = false;
    if (runOnQtMainThreadSync([&]() {
            QClipboard *cb = QGuiApplication::clipboard();
            if (!cb)
                return;
            auto *mime = new QMimeData();
            mime->setText(qtext);
            if (is_private) {
                mime->setData(QStringLiteral("x-kde-passwordManagerHint"), QByteArrayLiteral("secret"));
                mime->setData(QStringLiteral("x-gnome-privacy-hint"), QByteArrayLiteral("1"));
                mime->setData(QStringLiteral("ExcludeClipboardContentFromMonitorProcessing"), QByteArrayLiteral("1"));
                mime->setData(QStringLiteral("Clipboard Viewer Ignore"), QByteArrayLiteral("1"));
            } else {
                if (!qhtml.isEmpty())
                    mime->setHtml(qhtml);
                if (!qrtf.isEmpty()) {
                    mime->setData(QStringLiteral("text/rtf"), qrtf);
                    mime->setData(QStringLiteral("application/rtf"), qrtf);
                }
            }
            cb->setMimeData(mime, QClipboard::Clipboard);
            ok = true;
        })) {
        return ok;
    }
#else
    (void)text;
    (void)html;
    (void)rtf;
    (void)is_private;
#endif
    return false;
}

bool linux_clipboard_write_image_png(rust::Slice<const uint8_t> png, rust::Slice<const uint8_t> jpeg)
{
#ifdef __linux__
    if (png.empty())
        return false;
    const QByteArray bytes(reinterpret_cast<const char *>(png.data()), static_cast<qsizetype>(png.size()));
    const QByteArray jpegBytes(reinterpret_cast<const char *>(jpeg.data()), static_cast<qsizetype>(jpeg.size()));
    bool ok = false;
    if (runOnQtMainThreadSync([&]() {
            QClipboard *cb = QGuiApplication::clipboard();
            if (!cb)
                return;
            auto *mime = new QMimeData();
            // The original JPEG, when there is one, so Qt hands out these bytes
            // for image/jpeg instead of re-encoding the image (#1352).
            if (!jpegBytes.isEmpty())
                mime->setData(QStringLiteral("image/jpeg"), jpegBytes);
            mime->setData(QStringLiteral("image/png"), bytes);
            QImage img;
            if (img.loadFromData(bytes, "PNG") && !img.isNull())
                mime->setImageData(img);
            cb->setMimeData(mime, QClipboard::Clipboard);
            ok = true;
        })) {
        return ok;
    }
#else
    (void)png;
    (void)jpeg;
#endif
    return false;
}

bool linux_clipboard_write_files(rust::Slice<const rust::String> paths)
{
#ifdef __linux__
    if (paths.empty())
        return false;
    QList<QUrl> urls;
    QByteArray gnomePayload("copy");
    for (const rust::String &p : paths) {
        const QString qp = QString::fromUtf8(p.data(), static_cast<qsizetype>(p.size()));
        if (!qp.isEmpty()) {
            const QUrl u = QUrl::fromLocalFile(qp);
            urls.append(u);
            gnomePayload.append('\n');
            gnomePayload.append(u.toEncoded());
        }
    }
    if (urls.isEmpty())
        return false;
    bool ok = false;
    if (runOnQtMainThreadSync([&]() {
            QClipboard *cb = QGuiApplication::clipboard();
            if (!cb)
                return;
            auto *mime = new QMimeData();
            mime->setUrls(urls);
            mime->setData(QStringLiteral("x-special/gnome-copied-files"), gnomePayload);
            mime->setData(QStringLiteral("x-special/mate-copied-files"), gnomePayload);
            cb->setMimeData(mime, QClipboard::Clipboard);
            ok = true;
        })) {
        return ok;
    }
#else
    (void)paths;
#endif
    return false;
}

// ---- Quitting (#814) ----

namespace {
std::atomic<bool> g_appQuitting{false};
// When the session last asked to end (steady clock, ms; 0 = never). Qt says
// nothing when another app cancels a logout, so the close guard stays off only
// for a while after the request: long enough for a real logout to finish.
std::atomic<int64_t> g_sessionEndAskedMs{0};
constexpr int64_t kSessionEndWindowMs = 30'000;

int64_t steady_now_ms()
{
    return std::chrono::duration_cast<std::chrono::milliseconds>(
               std::chrono::steady_clock::now().time_since_epoch())
        .count();
}

bool session_ending()
{
    const int64_t asked = g_sessionEndAskedMs.load(std::memory_order_acquire);
    return asked != 0 && steady_now_ms() - asked < kSessionEndWindowMs;
}

// Sees Qt's quit event before the app handles it, whoever sent it: Qt.quit(),
// the macOS Dock's Quit, logout.
class QuitWatch final : public QObject {
public:
    using QObject::QObject;

protected:
    bool eventFilter(QObject *watched, QEvent *event) override
    {
        if (watched == QCoreApplication::instance() && event->type() == QEvent::Quit)
            g_appQuitting.store(true, std::memory_order_release);
        return QObject::eventFilter(watched, event);
    }
};
} // namespace

void watch_app_quit()
{
    QCoreApplication *app = QCoreApplication::instance();
    if (!app)
        return;
    app->installEventFilter(new QuitWatch(app));
    QObject::connect(app, &QCoreApplication::aboutToQuit, app, []() {
        g_appQuitting.store(true, std::memory_order_release);
    });
#if QT_CONFIG(sessionmanager)
    // Windows asks before logoff and shutdown (WM_QUERYENDSESSION), as do
    // XSMP desktops: a window that held its close back then would stop them.
    QObject::connect(qGuiApp, &QGuiApplication::commitDataRequest, qGuiApp, [](QSessionManager &) {
        g_sessionEndAskedMs.store(std::max<int64_t>(steady_now_ms(), 1), std::memory_order_release);
    });
#endif
}

bool app_quit_in_progress()
{
    return g_appQuitting.load(std::memory_order_acquire);
}

bool close_guard_suspended()
{
    return g_appQuitting.load(std::memory_order_acquire) || session_ending();
}

int32_t popup_menu_at(rust::Str owner, int32_t x, int32_t y, rust::Slice<const rust::String> items)
{
#if defined(__linux__) || defined(__APPLE__)
    if (!qobject_cast<QApplication *>(QCoreApplication::instance()))
        return -1;
    const QString ownerName = QString::fromUtf8(owner.data(), static_cast<qsizetype>(owner.size()));
    QWindow *ownerWindow = nullptr;
    const auto windows = QGuiApplication::topLevelWindows();
    for (QWindow *w : windows) {
        if (w && w->isVisible() && w->objectName() == ownerName) {
            ownerWindow = w;
            break;
        }
    }
    QMenu menu;
    QList<QAction *> actions;
    for (const rust::String &item : items) {
        const QString text = QString::fromUtf8(item.data(), static_cast<qsizetype>(item.size()));
        actions.append(text.isEmpty() ? menu.addSeparator() : menu.addAction(text));
    }
    QPoint at = QCursor::pos();
    if (ownerWindow) {
        // Wayland places a popup against its parent window, and doesn't say
        // where the pointer is on screen: map from the window instead.
        menu.winId();
        if (QWindow *handle = menu.windowHandle())
            handle->setTransientParent(ownerWindow);
        at = ownerWindow->mapToGlobal(QPoint(x, y));
    }
    QAction *picked = menu.exec(at);
    return picked ? static_cast<int32_t>(actions.indexOf(picked)) : -1;
#else
    (void)owner;
    (void)x;
    (void)y;
    (void)items;
    return -1;
#endif
}

void mac_install_app_menu(rust::Str quit_label)
{
#ifdef __APPLE__
    const QString quitStr = QString::fromUtf8(quit_label.data(), static_cast<qsizetype>(quit_label.size()));
    if (!qobject_cast<QApplication *>(QCoreApplication::instance()))
        return;
    // A parentless menu bar is the app's global one. Qt moves the Quit role
    // into the app menu, keeps About, Services, Hide and Hide Others there,
    // and hides this menu once it's empty.
    auto *bar = new QMenuBar(nullptr);
    QMenu *menu = bar->addMenu(QStringLiteral("NectarLink"));
    QAction *quit = menu->addAction(quitStr);
    quit->setMenuRole(QAction::QuitRole);
    quit->setShortcut(QKeySequence::Quit);
    QObject::connect(quit, &QAction::triggered, quit, []() { pushTrayAction("QUIT"); });
#else
    (void)quit_label;
#endif
}
