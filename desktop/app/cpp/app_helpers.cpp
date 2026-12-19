// SPDX-License-Identifier: GPL-3.0-or-later
#include "app_helpers_internal.h"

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
