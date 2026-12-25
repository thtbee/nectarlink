// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#include "app_helpers_internal.h"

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
