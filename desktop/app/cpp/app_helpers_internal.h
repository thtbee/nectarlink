// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// Included by the app_helpers*.cpp files only: the includes app_helpers.cpp
// started from, and the helpers more than one of them uses. Each helper is
// defined once, in the file named above it.
#pragma once

#include "app_helpers.h"
#include "video_view.h"

#include <QtCore/QBuffer>
#include <QtCore/QByteArray>
#include <QtCore/QCollator>
#include <QtCore/QCoreApplication>
#include <QtCore/QDateTime>
#include <QtCore/QDir>
#include <QtCore/QElapsedTimer>
#include <QtCore/QFileInfo>
#include <QtCore/QLibraryInfo>
#include <QtCore/QLocale>
#include <QtCore/QMimeData>
#include <QtCore/QPointer>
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
#include <QtQuick/QQuickWindow>
#include <algorithm>
#include <atomic>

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
#if NECTARLINK_HAS_SHELF_FOCUS_GRAB
#include "shelf_focus_grab.h"
#endif
#include <QtCore/QDir>
#include <QtCore/QLibrary>
#include <QtCore/QMargins>
#include <QtGui/QWindow>
#include <algorithm>
#endif

#ifdef __APPLE__
#include <algorithm>
#include <crt_externs.h>
#include <QtGui/QKeySequence>
#include <QtWidgets/QMenuBar>
#endif

#include <QtCore/QDateTime>
#include <QtCore/QFile>
#include <QtCore/QHash>
#include <QtCore/QTextStream>
#include <QtCore/QTimer>
#include <QtGui/QScreen>
#include "frame_stats.h"

#include <chrono>
#include <cstdio>
#include <mutex>
#include <utility>
#include <vector>

// app_helpers.cpp
QIcon &appIcon();
QPointer<QQmlEngine> &qmlEngineRef();
QList<QPointer<QQmlEngine>> &allEngines();

#include "nl_dev_qml_config.h"
#if NECTARLINK_DEV_QML
// The `file:` URL of the folder `--qml-from` loads QML from, ending in `/`,
// or null when QML is the compiled module's. Set once, before the first
// load; read by the message handler (frame_log.cpp) on any thread.
std::atomic<const QString *> &devQmlUrlPrefix();
#endif

#if defined(__linux__) || defined(__APPLE__)
// unix_event_loop.cpp
std::atomic<bool> &qtEventLoopRunning();

#ifdef __linux__
struct LinuxClipboardWatch {
    std::mutex mutex;
    std::condition_variable cv;
    std::atomic<uint64_t> seq { 1 };
};

LinuxClipboardWatch &linuxClipboardWatch();
#endif

struct LinuxTrayState {
    QPointer<QSystemTrayIcon> icon;
    QPointer<QMenu> menu;
    QPointer<QAction> takePhotoAction;
    QPointer<QAction> scanDocumentAction;
    QPointer<QAction> findPhoneAction;
    QPointer<QAction> openLinkAction;
    QPointer<QAction> pauseAction;
    QPointer<QAction> clearAction;
    QPointer<QAction> showIslandAction;
    QPointer<QAction> stopSharingAction;
    QList<QPointer<QAction>> batteryRows;
    QPointer<QAction> batterySeparator;
    // Stop sharing, while a phone views this PC; empty otherwise.
    QString stopSharingLabel;
    bool phoneActionsEnabled = false;
    bool islandHidden = false;
    // A phone has notifications to clear.
    bool canClear = false;
    // The icon is hidden in Settings (#1514): the menu stays, ready to show
    // the icon again with the tooltip kept here.
    bool hidden = false;
    QString tooltip;
    QString setupIconPath;
#ifdef __linux__
    // How the icon looks, kept to draw it again when one part changes.
    bool oneColour = false;
    bool badge = false;
    QString themeName;
    QString iconPath;
#endif
#ifdef __APPLE__
    // The menu bar item is the native one (mac_status_item.mm), not `icon`.
    bool nativeItem = false;
    // How the icon looks, kept to make the item again after it was hidden.
    bool oneColour = false;
    QString oneColourPath;
#endif
    std::mutex mutex;
    std::condition_variable cv;
    std::deque<std::string> actions;
    // The tray is going away: nobody waits for an action any more.
    bool closing = false;
};

LinuxTrayState &linuxTray();
void pushTrayAction(const char *action);
std::vector<std::string> processArguments();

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
#endif

#ifdef __linux__
// linux_layer_shell.cpp
void readLinuxDoubleClickTime();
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

// Reopens the main window when the Dock icon is clicked while NectarLink
// runs without it, in the menu bar or with that icon hidden too (#1514).
class MacDockReopenFilter final : public QObject {
public:
    explicit MacDockReopenFilter(QObject *parent)
        : QObject(parent)
    {
        m_installed.start();
    }

protected:
    bool eventFilter(QObject *watched, QEvent *event) override
    {
        // Starting activates the app too, a moment after this is installed: one that
        // starts at login stays in the menu bar. Not with its icon there hidden, when
        // the Dock is the way in: a click there counts from the start.
        if (event->type() == QEvent::ApplicationActivate
            && (m_installed.hasExpired(START_MS) || linuxTray().hidden)) {
            const auto windows = QGuiApplication::topLevelWindows();
            // Floating tool windows (Nectar Island, the Shelf) don't count, so
            // the Dock or a second launch still opens the main window.
            const bool anyVisible = std::any_of(windows.begin(), windows.end(), [](const QWindow *w) {
                return w && w->isVisible() && w->type() == Qt::Window;
            });
            if (!anyVisible)
                pushTrayAction("OPEN");
        }
        return QObject::eventFilter(watched, event);
    }

private:
    static constexpr qint64 START_MS = 3000;
    QElapsedTimer m_installed;
};
#endif
