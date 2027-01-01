// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#include "app_helpers_internal.h"

#ifdef __linux__
namespace {
// LayerShellQt (KDE) makes a window a wlr-layer-shell surface. It is loaded
// when a Wayland desktop has layer-shell, not linked: elsewhere the app starts
// without it, and without the Wayland libraries it brings. So its one function
// is found by name, and the rest are LayerShellQt::Window's Qt properties.
// Their values are the protocol's.
constexpr int kAnchorTop = 1;
constexpr int kAnchorBottom = 2;
constexpr int kAnchorLeft = 4;
constexpr int kAnchorRight = 8;
constexpr int kLayerTop = 2;
constexpr int kLayerOverlay = 3;
constexpr int kKeyboardNone = 0;
constexpr int kKeyboardOnDemand = 2;

using LayerWindowGetter = QObject *(*)(QWindow *);

// LayerShellQt::Window::get(QWindow *), or null where it isn't installed or
// was built for another Qt.
LayerWindowGetter layerWindowGetter()
{
    static const LayerWindowGetter getter = []() -> LayerWindowGetter {
        for (const QString &base : QCoreApplication::libraryPaths()) {
            const QDir dir(base + QStringLiteral("/wayland-shell-integration"));
            const QStringList names = dir.entryList({ QStringLiteral("*layer-shell*.so") }, QDir::Files);
            for (const QString &name : names) {
                // The plugin links the library with the function in it.
                QLibrary plugin(dir.filePath(name));
                plugin.setLoadHints(QLibrary::ResolveAllSymbolsHint | QLibrary::PreventUnloadHint);
                if (QFunctionPointer get = plugin.resolve("_ZN12LayerShellQt6Window3getEP7QWindow"))
                    return reinterpret_cast<LayerWindowGetter>(get);
                qWarning("can't use %s: %s", qPrintable(plugin.fileName()), qPrintable(plugin.errorString()));
            }
        }
        return nullptr;
    }();
    return getter;
}

bool hasLayerProperty(const QObject *ls, const char *name)
{
    return ls->metaObject()->indexOfProperty(name) >= 0;
}

void setLayerProperty(QObject *ls, const char *name, const QVariant &value)
{
    if (hasLayerProperty(ls, name) && !ls->setProperty(name, value))
        qWarning("LayerShellQt didn't take %s", name);
}

// The compositor applies a new place with the window's next frame. Qt Quick
// draws none while nothing in the window changed, so requestUpdate() isn't
// enough: the dot stayed where it first showed.
void commitLayer(QWindow *win)
{
    if (!win->isVisible())
        return;
    if (auto *quick = qobject_cast<QQuickWindow *>(win))
        quick->update();
    else
        win->requestUpdate();
}

void syncIslandLayer(QWindow *win, QObject *ls)
{
    if (!win || !ls)
        return;

    const QString pos = win->property("position").toString();
    const bool atBottom = win->property("atBottom").toBool();

    // Match IslandWindow.qml's edge (8 px) and horizontal side (6 px) offsets.
    constexpr int kEdgeMargin = 8;
    constexpr int kSideMargin = 6;
    const int top = atBottom ? 0 : kEdgeMargin;
    const int bottom = atBottom ? kEdgeMargin : 0;

    int anchors = atBottom ? kAnchorBottom : kAnchorTop;
    QMargins margins(0, top, 0, bottom);
    if (pos == QLatin1String("left")) {
        anchors |= kAnchorLeft;
        margins.setLeft(kSideMargin);
    } else if (pos == QLatin1String("right")) {
        anchors |= kAnchorRight;
        margins.setRight(kSideMargin);
    }

    if (ls->property("anchors").toInt() == anchors && ls->property("margins").value<QMargins>() == margins)
        return;
    setLayerProperty(ls, "anchors", anchors);
    setLayerProperty(ls, "margins", QVariant::fromValue(margins));
    commitLayer(win);
}

void syncLaserLayer(QWindow *win, QObject *ls)
{
    if (!win || !ls)
        return;

    const int tx = win->property("targetX").toInt();
    const int ty = win->property("targetY").toInt();
    const QMargins margins(std::max(0, tx), std::max(0, ty), 0, 0);
    if (ls->property("margins").value<QMargins>() == margins)
        return;
    setLayerProperty(ls, "margins", QVariant::fromValue(margins));
    commitLayer(win);
}

// The pop-ups' corner, and whether they take the keyboard: only while the
// pointer is on them or they were gone to, so a new one never takes it.
void syncPopupsLayer(QWindow *win, QObject *ls)
{
    if (!win || !ls)
        return;

    const bool atTop = win->property("atTop").toBool();
    const int edge = win->property("edgeMargin").toInt();
    const int side = win->property("sideMargin").toInt();
    const int keys = win->property("layerKeys").toInt();
    const int anchors = kAnchorRight | (atTop ? kAnchorTop : kAnchorBottom);
    const QMargins margins(0, atTop ? edge : 0, side, atTop ? 0 : edge);
    if (ls->property("anchors").toInt() == anchors && ls->property("margins").value<QMargins>() == margins
        && ls->property("keyboardInteractivity").toInt() == keys)
        return;
    setLayerProperty(ls, "anchors", anchors);
    setLayerProperty(ls, "margins", QVariant::fromValue(margins));
    setLayerProperty(ls, "keyboardInteractivity", keys);
    commitLayer(win);
}

// Promotes NectarLink's overlay windows (Island, Shelf, Laser, pop-ups) to native
// wlr-layer-shell surfaces on Wayland compositors that advertise
// zwlr_layer_shell_v1, leaving MainWindow and MirrorWindow as xdg_toplevels.
void attachLayerShellOverlay(QWindow *win)
{
    const LayerWindowGetter layerWindow = layerWindowGetter();
    if (!win || !layerWindow)
        return;

    const QString name = win->objectName();
    const bool isIsland = name == QLatin1String("nectarIsland");
    const bool isShelf = name == QLatin1String("nectarShelf");
    const bool isLaser = name == QLatin1String("nectarLaser");
    const bool isPopups = name == QLatin1String("nectarPopups");
    if (!isIsland && !isShelf && !isLaser && !isPopups)
        return;

    if (win->property("_nl_ls_attached").toBool()) {
        if (isIsland)
            syncIslandLayer(win, layerWindow(win));
        else if (isLaser)
            syncLaserLayer(win, layerWindow(win));
        else if (isPopups)
            syncPopupsLayer(win, layerWindow(win));
#if NECTARLINK_HAS_SHELF_FOCUS_GRAB
        else if (isShelf)
            syncShelfFocusGrab(win);
#endif
        return;
    }

    // LayerShellQt's window must be attached before the QWindow becomes visible;
    // if a window slipped through already visible, tear down its xdg surface
    // once and re-show it as a layer surface.
    const bool wasVisible = win->isVisible();
    if (wasVisible) {
        win->hide();
        win->destroy();
    }

    QObject *ls = layerWindow(win);
    // The Island and the Shelf keep clear of bars and panels, as on X11. The
    // dot follows the phone over the whole screen, so it ignores them (-1).
    setLayerProperty(ls, "exclusionZone", isLaser ? -1 : 0);
    setLayerProperty(ls, "activateOnShow", isShelf);
    // On the screen in use, which older versions call ScreenFromCompositor (1).
    if (hasLayerProperty(ls, "wantsToBeOnActiveScreen"))
        setLayerProperty(ls, "wantsToBeOnActiveScreen", true);
    else
        setLayerProperty(ls, "screenConfiguration", 1);

    if (isIsland) {
        setLayerProperty(ls, "layer", kLayerTop);
        setLayerProperty(ls, "keyboardInteractivity", kKeyboardNone);
        setLayerProperty(ls, "scope", QStringLiteral("nectarlink-island"));
        win->setProperty("layerShellActive", true);
        win->setProperty("_nl_ls_attached", true);
        syncIslandLayer(win, ls);
    } else if (isShelf) {
        setLayerProperty(ls, "layer", kLayerTop);
        setLayerProperty(ls, "anchors", kAnchorRight);
        setLayerProperty(ls, "margins", QVariant::fromValue(QMargins(0, 0, 12, 0)));
        setLayerProperty(ls, "keyboardInteractivity", kKeyboardOnDemand);
        setLayerProperty(ls, "scope", QStringLiteral("nectarlink-shelf"));
        win->setProperty("_nl_ls_attached", true);
#if NECTARLINK_HAS_SHELF_FOCUS_GRAB
        syncShelfFocusGrab(win);
#endif
    } else if (isLaser) {
        setLayerProperty(ls, "layer", kLayerOverlay);
        setLayerProperty(ls, "anchors", kAnchorTop | kAnchorLeft);
        setLayerProperty(ls, "keyboardInteractivity", kKeyboardNone);
        setLayerProperty(ls, "scope", QStringLiteral("nectarlink-laser"));
        win->setProperty("_nl_ls_attached", true);
        syncLaserLayer(win, ls);
    } else if (isPopups) {
        // Under a full-screen window, which the overlay layer isn't.
        setLayerProperty(ls, "layer", kLayerTop);
        setLayerProperty(ls, "scope", QStringLiteral("nectarlink-popups"));
        win->setProperty("_nl_ls_attached", true);
        syncPopupsLayer(win, ls);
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
                        syncIslandLayer(win, layerWindowGetter()(win));
                    else if (name == QLatin1String("nectarLaser"))
                        syncLaserLayer(win, layerWindowGetter()(win));
                    else if (name == QLatin1String("nectarPopups"))
                        syncPopupsLayer(win, layerWindowGetter()(win));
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
#ifdef __linux__
    return QGuiApplication::platformName().startsWith(QLatin1String("wayland")) && layerWindowGetter();
#else
    return false;
#endif
}

void linux_attach_layer_shell_overlays()
{
#ifdef __linux__
    if (!linux_layer_shell_ready())
        return;
    static bool filtering = false;
    if (!filtering) {
        filtering = true;
        qGuiApp->installEventFilter(new WaylandLayerShellFilter(qGuiApp));
    }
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
    auto app = std::unique_ptr<QGuiApplication>(new QApplication(s_argc, s_argv_list.data()));
#ifdef __linux__
    // On Wayland this is the app id, which is how the dock finds our icon and name.
    QGuiApplication::setDesktopFileName(QStringLiteral("nectarlink"));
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
        QObject::connect(cb, &QClipboard::dataChanged, cb, [cb]() {
            // Klipper puts the last copy back when the app it's from closes, and marks it
            // so: nobody copied anything.
            const QMimeData *mime = cb->mimeData();
            if (mime && mime->hasFormat(QStringLiteral("application/x-kde-onlyReplaceEmpty")))
                return;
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

void readLinuxDoubleClickTime()
{
    const int ms = QGuiApplication::styleHints()->mouseDoubleClickInterval();
    linuxTrayDoubleClickMs().store(ms > 0 ? static_cast<uint32_t>(ms) : 400u, std::memory_order_relaxed);
}
#endif

#if defined(__linux__) || defined(__APPLE__)
namespace {
QIcon linuxTrayIcon(const LinuxTrayState &st);

// Takes the visible tray or menu bar item away and keeps the menu, so the
// icon can come back at once (#1514).
void hideTrayItem(LinuxTrayState &st)
{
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
}

// Makes the tray or menu bar item for the menu, with the tooltip and look
// kept in `st`.
void showTrayItem(LinuxTrayState &st)
{
    if (!st.menu)
        return;
#ifdef __APPLE__
    if (st.nativeItem || st.icon)
        return;
    // The native menu bar item with this menu; Qt's tray icon only when it can't be made.
    if (nl_mac_status_item_create(static_cast<void *>(st.menu->toNSMenu()))) {
        st.nativeItem = true;
        nl_mac_status_item_set_tooltip(st.tooltip.toUtf8().constData());
        const QString &path = st.oneColourPath.isEmpty() ? st.setupIconPath : st.oneColourPath;
        if (!path.isEmpty())
            nl_mac_status_item_set_icon(path.toUtf8().constData(), st.oneColour && !st.oneColourPath.isEmpty());
        return;
    }
#else
    if (st.icon)
        return;
    readLinuxDoubleClickTime();
#endif
    auto *tray = new QSystemTrayIcon(QCoreApplication::instance());
    tray->setIcon(linuxTrayIcon(st));
    tray->setToolTip(st.tooltip);
    tray->setContextMenu(st.menu.data());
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
    st.icon = tray;
}
} // namespace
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
    rust::Str clear_notifications_label,
    rust::Str show_island_label,
    rust::Str quit_label,
    bool hidden)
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
    const QString clearStr = QString::fromUtf8(clear_notifications_label.data(), static_cast<qsizetype>(clear_notifications_label.size()));
    const QString showIslandStr = QString::fromUtf8(show_island_label.data(), static_cast<qsizetype>(show_island_label.size()));
    const QString quitStr = QString::fromUtf8(quit_label.data(), static_cast<qsizetype>(quit_label.size()));
    {
        auto &st = linuxTray();
        std::lock_guard<std::mutex> lock(st.mutex);
        st.closing = false;
    }

    runOnQtMainThread([=]() {
        if (!qobject_cast<QApplication *>(QCoreApplication::instance()))
            return;
        auto &st = linuxTray();
        // The visible item goes before the menu it shows.
        hideTrayItem(st);
        if (st.menu) {
            delete st.menu.data();
        }
        {
            std::lock_guard<std::mutex> lock(st.mutex);
            st.actions.clear();
        }

        // Menu order matches win/tray.rs:
        // Take Photo, Scan Document, Separator, Open, Now playing, Command Palette, Shelf, Find Phone, Open Link,
        // Pause and Clear notifications, Separator, Quit.
        const bool enabled = st.phoneActionsEnabled;
        auto *menu = new QMenu();
        // First, while a phone views this PC (linux_tray_set_sharing).
        QAction *stopSharing = menu->addAction(st.stopSharingLabel);
        stopSharing->setVisible(!st.stopSharingLabel.isEmpty());
        QObject::connect(stopSharing, &QAction::triggered, menu, []() { pushTrayAction("STOP_SHARING"); });

        st.batteryRows.clear();
        st.batterySeparator = menu->addSeparator();
        st.batterySeparator->setVisible(false);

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

        QAction *clear = menu->addAction(clearStr);
        clear->setEnabled(st.canClear);
        QObject::connect(clear, &QAction::triggered, menu, []() { pushTrayAction("CLEAR_NOTIFICATIONS"); });

        menu->addSeparator();
        QObject::connect(menu->addAction(quitStr), &QAction::triggered, menu, []() { pushTrayAction("QUIT"); });

        st.menu = menu;
        st.stopSharingAction = stopSharing;
        st.takePhotoAction = takePhoto;
        st.scanDocumentAction = scanDoc;
        st.findPhoneAction = findPhone;
        st.openLinkAction = openLink;
        st.pauseAction = pause;
        st.clearAction = clear;
        st.showIslandAction = showIsland;
        st.setupIconPath = iconPath;
        st.tooltip = tooltipStr;
        st.hidden = hidden;
#ifdef __linux__
        // The first look until set_one_colour says otherwise.
        if (st.iconPath.isEmpty())
            st.iconPath = iconPath;
#endif

#ifdef __APPLE__
        // Reopen the main window when the Dock icon is clicked, whether the
        // menu bar icon is shown or hidden.
        static bool reopenFilterInstalled = false;
        if (!reopenFilterInstalled) {
            if (auto *app = QCoreApplication::instance()) {
                app->installEventFilter(new MacDockReopenFilter(app));
                reopenFilterInstalled = true;
            }
        }
#endif

        if (!st.hidden)
            showTrayItem(st);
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
    (void)clear_notifications_label;
    (void)show_island_label;
    (void)quit_label;
    (void)hidden;
#endif
}

void linux_tray_set_hidden(bool hidden)
{
#if defined(__linux__) || defined(__APPLE__)
    runOnQtMainThread([hidden]() {
        auto &st = linuxTray();
        st.hidden = hidden;
        if (!st.menu)
            return;
        if (hidden)
            hideTrayItem(st);
        else
            showTrayItem(st);
    });
#else
    (void)hidden;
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

void linux_tray_set_batteries(rust::Slice<const rust::String> rows)
{
#if defined(__linux__) || defined(__APPLE__)
    QStringList labels;
    for (const auto &row : rows)
        labels.append(QString::fromUtf8(row.data(), static_cast<qsizetype>(row.size())));
    runOnQtMainThread([labels]() {
        auto &st = linuxTray();
        if (!st.menu || !st.batterySeparator)
            return;
        // Keep the same actions when only a level or charging state changed.
        while (st.batteryRows.size() > labels.size())
            delete st.batteryRows.takeLast().data();
        for (qsizetype i = 0; i < labels.size(); ++i) {
            if (i == st.batteryRows.size()) {
                auto *row = new QAction(st.menu.data());
                row->setMenuRole(QAction::NoRole);
                row->setEnabled(false);
                st.menu->insertAction(st.batterySeparator.data(), row);
                st.batteryRows.append(row);
            }
            st.batteryRows[i]->setText(labels[i]);
        }
        st.batterySeparator->setVisible(!labels.isEmpty());
    });
#else
    (void)rows;
#endif
}

void linux_tray_set_tooltip(rust::Str tooltip)
{
#if defined(__linux__) || defined(__APPLE__)
    const QString tooltipStr = QString::fromUtf8(tooltip.data(), static_cast<qsizetype>(tooltip.size()));
    runOnQtMainThread([tooltipStr]() {
        auto &st = linuxTray();
        st.tooltip = tooltipStr;
#ifdef __APPLE__
        if (st.nativeItem) {
            nl_mac_status_item_set_tooltip(tooltipStr.toUtf8().constData());
            return;
        }
#endif
        if (auto *icon = st.icon.data())
            icon->setToolTip(tooltipStr);
    });
#else
    (void)tooltip;
#endif
}

#if defined(__linux__) || defined(__APPLE__)
namespace {
// The tray icon as asked for: the theme's one-colour icon when that's chosen and
// the theme has it, else the app's own, with a red dot in its corner while
// something is waiting, and a red light in a white ring in the corner below while
// a phone views this PC. A panel can't recolour the icon once it has either.
QIcon linuxTrayIcon(const LinuxTrayState &st)
{
#ifdef __APPLE__
    // Qt's own icon, only when the native item can't be made.
    QIcon icon;
    const QString &path = st.oneColourPath.isEmpty() ? st.setupIconPath : st.oneColourPath;
    if (st.oneColour && !path.isEmpty()) {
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
    return icon;
#else
    // A theme icon goes to the panel by name, so a panel that recolors
    // icons (KDE Plasma) matches it to its own colors (#555).
    QIcon icon = st.oneColour ? QIcon::fromTheme(st.themeName) : QIcon();
    if (icon.isNull())
        icon = appIcon();
    if (icon.isNull() && !st.iconPath.isEmpty())
        icon = QIcon(st.iconPath);
    const bool live = !st.stopSharingLabel.isEmpty();
    if ((!st.badge && !live) || icon.isNull())
        return icon;
    QIcon marked;
    for (const int side : { 16, 22, 24, 32, 48, 64 }) {
        QPixmap pixmap = icon.pixmap(side, side);
        if (pixmap.isNull())
            continue;
        // A scaled display gives a pixmap with more pixels than `side`; the
        // painter works in the pixmap's own (logical) units.
        const qreal width = pixmap.deviceIndependentSize().width();
        QPainter painter(&pixmap);
        painter.setRenderHint(QPainter::Antialiasing);
        painter.setPen(Qt::NoPen);
        if (st.badge) {
            const qreal radius = width * 0.22;
            const qreal edge = radius + width * 0.04;
            painter.setBrush(QColor(0xE5, 0x39, 0x35));
            painter.drawEllipse(QPointF(width - edge, edge), radius, radius);
        }
        if (live) {
            // As mark.rs draws it on Windows.
            const qreal radius = width * 0.28;
            const QPointF centre(width - radius, width - radius);
            painter.setBrush(Qt::white);
            painter.drawEllipse(centre, radius, radius);
            painter.setBrush(QColor(0xE5, 0x39, 0x35));
            painter.drawEllipse(centre, radius * 0.7, radius * 0.7);
        }
        painter.end();
        marked.addPixmap(pixmap);
    }
    return marked.isNull() ? icon : marked;
#endif
}
} // namespace
#endif

void linux_tray_set_one_colour(bool one_colour, rust::Str icon_name, rust::Str icon_path)
{
#if defined(__linux__)
    const QString name = QString::fromUtf8(icon_name.data(), static_cast<qsizetype>(icon_name.size()));
    const QString path = QString::fromUtf8(icon_path.data(), static_cast<qsizetype>(icon_path.size()));
    runOnQtMainThread([one_colour, name, path]() {
        auto &st = linuxTray();
        st.oneColour = one_colour;
        st.themeName = name;
        st.iconPath = path;
        if (auto *tray = st.icon.data())
            tray->setIcon(linuxTrayIcon(st));
    });
#elif defined(__APPLE__)
    (void)icon_name;
    const QString path = QString::fromUtf8(icon_path.data(), static_cast<qsizetype>(icon_path.size()));
    runOnQtMainThread([one_colour, path]() {
        auto &st = linuxTray();
        st.oneColour = one_colour;
        st.oneColourPath = path;
        if (st.nativeItem) {
            // A template image when it's the one-colour glyph.
            if (!path.isEmpty())
                nl_mac_status_item_set_icon(path.toUtf8().constData(), one_colour);
            return;
        }
        if (auto *tray = st.icon.data())
            tray->setIcon(linuxTrayIcon(st));
    });
#else
    (void)one_colour;
    (void)icon_name;
    (void)icon_path;
#endif
}

void linux_tray_set_badge(bool waiting)
{
#if defined(__linux__)
    QCoreApplication *app = QCoreApplication::instance();
    if (!app)
        return;
    // Always queued, even on the Qt thread: badge updates come from any thread
    // in the order app_badge.rs gives them, and one run inline would overtake
    // one still queued, leaving the older one on the icon.
    QMetaObject::invokeMethod(
        app,
        [waiting]() {
            auto &st = linuxTray();
            st.badge = waiting;
            if (auto *tray = st.icon.data())
                tray->setIcon(linuxTrayIcon(st));
        },
        Qt::QueuedConnection);
#else
    // macOS and Windows draw theirs elsewhere (mac_status_item.mm, win/tray.rs).
    (void)waiting;
#endif
}

void linux_tray_set_sharing(rust::Str stop_label)
{
#if defined(__linux__)
    QCoreApplication *app = QCoreApplication::instance();
    if (!app)
        return;
    const QString label = QString::fromUtf8(stop_label.data(), static_cast<qsizetype>(stop_label.size()));
    // Queued as linux_tray_set_badge is, so the last one asked for stays.
    QMetaObject::invokeMethod(
        app,
        [label]() {
            auto &st = linuxTray();
            st.stopSharingLabel = label;
            if (auto *act = st.stopSharingAction.data()) {
                act->setText(label);
                act->setVisible(!label.isEmpty());
            }
            if (auto *tray = st.icon.data())
                tray->setIcon(linuxTrayIcon(st));
        },
        Qt::QueuedConnection);
#else
    (void)stop_label;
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

void linux_tray_set_can_clear(bool can)
{
#if defined(__linux__) || defined(__APPLE__)
    runOnQtMainThread([can]() {
        auto &st = linuxTray();
        st.canClear = can;
        if (auto *act = st.clearAction.data())
            act->setEnabled(can);
    });
#else
    (void)can;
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
    {
        std::lock_guard<std::mutex> lock(st.mutex);
        st.closing = true;
    }
    st.cv.notify_all();
    runOnQtMainThread([]() {
        auto &s = linuxTray();
        // Before the menu it shows.
        hideTrayItem(s);
        if (s.menu) {
            delete s.menu.data();
        }
        s.takePhotoAction = nullptr;
        s.scanDocumentAction = nullptr;
        s.findPhoneAction = nullptr;
        s.openLinkAction = nullptr;
        s.pauseAction = nullptr;
        s.clearAction = nullptr;
        s.showIslandAction = nullptr;
    });
#endif
}

rust::String linux_tray_wait_action(uint32_t timeout_ms)
{
#if defined(__linux__) || defined(__APPLE__)
    auto &st = linuxTray();
    std::unique_lock<std::mutex> lock(st.mutex);
    const auto ready = [&st]() { return !st.actions.empty() || st.closing; };
    if (timeout_ms == UINT32_MAX)
        st.cv.wait(lock, ready);
    else
        st.cv.wait_for(lock, std::chrono::milliseconds(timeout_ms), ready);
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
