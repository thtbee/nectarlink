// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#include "app_helpers_internal.h"

#if NECTARLINK_DEV_QML
#include <QtCore/QDirIterator>
#include <QtCore/QFile>
#include <QtCore/QSet>
#include <QtQml/QQmlAbstractUrlInterceptor>
#include <cstring>
#include <utility>
#endif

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

namespace {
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
    installCaptureExclusionFilter();
}

#if NECTARLINK_DEV_QML
// Loading the app's QML from a folder (`--qml-from`, debug builds only; the
// Rust half is src/dev_qml.rs). An interceptor turns every URL of the
// module's QML files, qrc:/qt/qml/app/nectarlink/qml/<file>, into the file
// of that name in the folder. qmlcachegen's compiled files are found by URL,
// so none of them is used once every URL is a file: URL. The module's qmldir
// is swapped for one written at startup, so a new component file is a type
// too. A release build has none of this.

std::atomic<const QString *> &devQmlUrlPrefix()
{
    static std::atomic<const QString *> prefix { nullptr };
    return prefix;
}

namespace {
// The module's folder in the resources, as qmlcachegen and qmldir name it.
constexpr const char *kDevQmlModule = "/qt/qml/app/nectarlink/";

QString devQmlString(rust::Str s)
{
    return QString::fromUtf8(s.data(), qsizetype(s.size()));
}

// Writes `genDir`/qmldir: the compiled module's qmldir without `prefer`
// (which would send every file back to the resources), plus a line for each
// uppercase .qml file under `root` it doesn't list yet. A new singleton still
// needs a build. Returns the canonical `genDir`, or empty.
QString writeDevQmldir(const QString &root, const QString &genDir)
{
    QFile compiled(QStringLiteral(":/qt/qml/app/nectarlink/qmldir"));
    if (!compiled.open(QIODevice::ReadOnly | QIODevice::Text)) {
        qWarning("dev-qml: can't read the compiled module's qmldir");
        return {};
    }
    QStringList lines;
    QSet<QString> listed;
    while (!compiled.atEnd()) {
        const QString line = QString::fromUtf8(compiled.readLine()).trimmed();
        if (line.startsWith(QLatin1String("prefer ")))
            continue;
        if (line.endsWith(QLatin1String(".qml")))
            listed.insert(line.section(QLatin1Char(' '), -1));
        lines << line;
    }
    const QDir rootDir(root);
    QDirIterator it(root, { QStringLiteral("*.qml") }, QDir::Files, QDirIterator::Subdirectories);
    while (it.hasNext()) {
        const QFileInfo file(it.next());
        const QString type = file.completeBaseName();
        const QString rel = QStringLiteral("qml/") + rootDir.relativeFilePath(file.filePath());
        if (type.isEmpty() || !type.at(0).isUpper() || type.contains(QLatin1Char('.')) || listed.contains(rel))
            continue;
        lines << QStringLiteral("%1 1.0 %2").arg(type, rel);
        qInfo("dev-qml: %s is new, added to the module", qUtf8Printable(rel));
    }
    if (!QDir().mkpath(genDir)) {
        qWarning("dev-qml: can't make %s", qUtf8Printable(genDir));
        return {};
    }
    QFile out(genDir + QStringLiteral("/qmldir"));
    if (!out.open(QIODevice::WriteOnly | QIODevice::Truncate | QIODevice::Text)
        || out.write(lines.join(QLatin1Char('\n')).toUtf8() + "\n") < 0) {
        qWarning("dev-qml: can't write %s", qUtf8Printable(out.fileName()));
        return {};
    }
    out.close();
    return QDir(genDir).canonicalPath();
}

class DevQmlUrlInterceptor final : public QQmlAbstractUrlInterceptor
{
public:
    DevQmlUrlInterceptor(QString root, QString gen) : m_root(std::move(root)), m_gen(std::move(gen)) { }

    // Called on the engine's thread and on its type loader's: it only reads.
    QUrl intercept(const QUrl &url, DataType type) override
    {
        QString rest; // the path inside the module
        const bool fromQrc = url.scheme() == QLatin1String("qrc");
        if (fromQrc && url.path().startsWith(QLatin1String(kDevQmlModule))) {
            rest = url.path().mid(qsizetype(std::strlen(kDevQmlModule)));
        } else if (!fromQrc && url.isLocalFile()) {
            // The generated qmldir's entries are relative to its folder.
            const QString local = url.toLocalFile();
            if (!local.startsWith(m_gen + QLatin1Char('/'), kDevQmlPathCase))
                return url;
            rest = local.mid(m_gen.size() + 1);
        } else {
            return url; // qrc:/shaders/, :/fonts/, Qt's own modules
        }
        if (rest == QLatin1String("qmldir")) {
            return type == QmldirFile ? QUrl::fromLocalFile(m_gen + QStringLiteral("/qmldir")) : url;
        }
        const QUrl compiled =
            fromQrc ? url : QUrl(QStringLiteral("qrc:%1%2").arg(QLatin1String(kDevQmlModule), rest));
        if (!rest.startsWith(QLatin1String("qml/")))
            return compiled; // the module's other files
        // Canonical, so neither `..` nor a link takes it out of the folder.
        const QString local = QFileInfo(m_root + QLatin1Char('/') + rest.mid(4)).canonicalFilePath();
        if (!local.isEmpty() && local.startsWith(m_root + QLatin1Char('/'), kDevQmlPathCase))
            return QUrl::fromLocalFile(local);
        // Qt looks for a qmldir in every folder it imports; the source tree has
        // none, and the compiled one is right, so that isn't worth a warning.
        if (local.isEmpty() && rest.endsWith(QLatin1String("/qmldir")))
            return compiled;
        qWarning("dev-qml: %s is %s %s, so the compiled copy is used", qUtf8Printable(rest),
                 local.isEmpty() ? "missing from" : "outside", qUtf8Printable(m_root));
        return compiled;
    }

private:
#ifdef Q_OS_WIN
    static constexpr Qt::CaseSensitivity kDevQmlPathCase = Qt::CaseInsensitive;
#else
    static constexpr Qt::CaseSensitivity kDevQmlPathCase = Qt::CaseSensitive;
#endif
    const QString m_root; // canonical, no trailing slash
    const QString m_gen; // canonical, no trailing slash
};
} // namespace

bool dev_qml_install(QQmlApplicationEngine &engine, rust::Str dir, rust::Str gen_dir)
{
    const QString root = QDir(devQmlString(dir)).canonicalPath();
    if (root.isEmpty() || !QFileInfo(root + QStringLiteral("/App.qml")).isFile()) {
        qWarning("dev-qml: no App.qml in %s", qUtf8Printable(devQmlString(dir)));
        return false;
    }
    const QString gen = writeDevQmldir(root, devQmlString(gen_dir));
    if (gen.isEmpty())
        return false;
    auto *interceptor = new DevQmlUrlInterceptor(root, gen);
    engine.addUrlInterceptor(interceptor);
    // Qt doesn't own interceptors. By `destroyed` the engine's own
    // destructor has run and its type loader has stopped.
    QObject::connect(&engine, &QObject::destroyed, [interceptor] { delete interceptor; });
    // For the message handler: warnings about these files count as QML problems.
    const QString *expected = nullptr;
    auto *prefix = new QString(QUrl::fromLocalFile(root).toString() + QLatin1Char('/'));
    if (!devQmlUrlPrefix().compare_exchange_strong(expected, prefix))
        delete prefix; // one folder a run: already set by an earlier engine
    qInfo("dev-qml: loading QML from %s", qUtf8Printable(root));
    return true;
}
#endif
