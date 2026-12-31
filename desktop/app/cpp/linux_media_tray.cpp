// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#include "app_helpers_internal.h"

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
        st.cv.wait_for(lock, std::chrono::milliseconds(timeout_ms), [&st]() { return !st.actions.empty(); });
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

void linux_media_tray_push_action(rust::Str action)
{
#ifdef __linux__
    const std::string text(action.data(), action.size());
    pushMediaTrayAction(text.c_str());
#else
    (void)action;
#endif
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
    ImageBytes &png)
{
    is_private = false;
    has_files = false;
    text = rust::String();
    html = rust::String();
    rtf = rust::String();
    png.set_file(QByteArray());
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
    png.set_file(outPng);
    return true;
#else
    (void)check_privacy;
    return false;
#endif
}

rust::Vec<rust::String> linux_clipboard_formats()
{
    rust::Vec<rust::String> result;
#ifdef __linux__
    auto formats = std::make_shared<QStringList>();
    if (runOnQtMainThreadSync([formats]() {
            const QClipboard *cb = QGuiApplication::clipboard();
            if (const QMimeData *mime = cb ? cb->mimeData(QClipboard::Clipboard) : nullptr)
                *formats = mime->formats();
        })) {
        for (const QString &format : std::as_const(*formats))
            result.push_back(rust::String(format.toStdString()));
    }
#endif
    return result;
}

rust::Vec<uint8_t> linux_clipboard_data(rust::Str format)
{
    rust::Vec<uint8_t> result;
#ifdef __linux__
    const QString name = QString::fromUtf8(format.data(), static_cast<qsizetype>(format.size()));
    auto data = std::make_shared<QByteArray>();
    if (runOnQtMainThreadSync([name, data]() {
            const QClipboard *cb = QGuiApplication::clipboard();
            if (const QMimeData *mime = cb ? cb->mimeData(QClipboard::Clipboard) : nullptr)
                *data = mime->data(name);
        })) {
        result.reserve(static_cast<size_t>(data->size()));
        std::copy(data->cbegin(), data->cend(), std::back_inserter(result));
    }
#else
    (void)format;
#endif
    return result;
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
