// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#pragma once

#include <rust/cxx.h>

#include <QtCore/QByteArray>
#include <QtGui/QImage>

#include <cstdint>
#include <memory>

class QGuiApplication;

// Creates the Qt application instance (`QApplication` on Linux so
// `QSystemTrayIcon` and `QMenu` work; `QGuiApplication` elsewhere).
std::unique_ptr<QGuiApplication> create_qt_app();

// Qt setup that must happen before QGuiApplication is created.
void prepare_qt(rust::Str log_dir);
void prepare_qt_without_log();
// The variables Qt reads; `prepare_qt*` does it too. On Linux first of all,
// before any other thread (frame_log.cpp).
void set_qt_environment();
void register_qt_main_thread();
// A step of a switch between the main window's pages, for the frame log
// (frame_log.cpp); nothing while that's off. GUI thread.
void mark_page_switch(rust::Str phase, rust::Str pages);
void prepare_qt_for_ui_check();
void set_ui_scale(int32_t percent);
void set_text_render_type(bool native);
// Steps animations at the screen's own rate, or on Qt's 16 ms timer when off
// (animation_pacer.cpp). After the app object is made; can change at any time.
void pace_animations(bool on);
// Whether the pacer steps them now.
bool animations_paced();
// How long nothing in the app has moved: no animation, video or window, and no
// wheel, touch or mouse button (stillness.cpp). 0 before the app object is made.
int32_t still_for_ms();
// Something moves right now, for `still_for_ms`. GUI thread.
void note_movement();
// How many steps the animation pacer has made: none are, while nothing moves.
std::uint64_t animation_steps();
// Whether QML's unused memory is freed in one go (frame_log.cpp).
bool qml_collects_at_once();
// Windows' own title bars take these colours (0xRRGGBB; below zero, the
// system's), on open windows and those opened later. Windows 11 only
// (title_bar.cpp).
void tint_title_bars(int32_t surface, int32_t text);
// Turns off the animation Windows and macOS give a window as it opens and
// closes, on open windows and those opened later, or gives it back to the
// system (window_motion.cpp). Nothing on Linux.
void still_windows(bool on);
double app_pixel_ratio();
int32_t qml_problem_count();

// Adds one size of the app icon (straight-alpha RGBA, size x size).
void add_app_icon_image(int32_t size, rust::Slice<const uint8_t> rgba);
// Sets the icon built from the added images on all windows.
void apply_app_icon();

// Keeps the app running with no windows open (it lives in the tray).
void keep_running_without_windows();
// The Shelf's screen: the work area of the screen a rectangle overlaps most
// (the primary one when it overlaps none), in logical pixels.
rust::Vec<int32_t> shelf_work_area(int32_t x, int32_t y, int32_t width, int32_t height);
// Frees what the hidden Qt Quick window with this object name no longer shows,
// and drops its native window, swap chain and all; Qt makes a new one when it
// shows again. The rest of its scene and the graphics device stay.
void drop_hidden_surface(rust::Str object_name);
// The hover trigger's primary-screen edge area and the pointer, in logical pixels.
rust::Vec<int32_t> shelf_edge_sample();

// Whether Qt is on Wayland and LayerShellQt is there for this Qt (Linux).
// Loads it, so ask only on a desktop with layer-shell.
bool linux_layer_shell_ready();

// Promotes Wayland overlay windows (Island, Shelf, Laser) to wlr-layer-shell
// and keeps the Island's layer anchors in sync with its edge and position.
void linux_attach_layer_shell_overlays();

// Asks the session manager not to restart the app at the next login (Linux).
void stay_out_of_session_restore();

// Registers every font compiled in under :/fonts/ and returns how many
// loaded. Call after QGuiApplication is created.
int32_t load_bundled_fonts();

// The family of the system's UI font (Segoe UI, Cantarell, .AppleSystemUIFont).
rust::String system_ui_font();
// How many font families are installed; the first call makes Qt's list of them.
int32_t installed_font_count();
// The installed families with the letters for `language` (a locale name),
// sorted for that language, without vertical CJK aliases, private, symbol
// and icon fonts, or the bundled Space Mono and Instrument Serif.
rust::Vec<rust::String> ui_font_families(rust::Str language);
// Whether a font family of that name is installed.
bool font_family_installed(rust::Str family);

class QQmlEngine;
class QQmlApplicationEngine;
class QWindow;

// Returns the real Windows OS build number (0 outside Windows).
uint32_t windows_build_number();

// Whether this OS build supports excluding NectarLink windows from screen capture.
bool hide_from_screen_capture_supported();
// Excludes (or restores) all top-level NectarLink windows from screen sharing and screenshots.
void set_hide_from_screen_capture(bool hide);
// Applies the current screen-capture exclusion policy to a single top-level window.
void apply_capture_exclusion(QWindow *window);

// Clears Qt pixmap/QML caches, compacts heaps, and asks Windows to trim unused
// pages from the process working set after windows are destroyed (tray mode).
void trim_memory_caches();

// Records the active QML engine so trim_memory_caches can run GC and clear
// component caches when windows are unloaded.
void register_qml_engine(QQmlEngine *engine);
void register_qml_app_engine(QQmlApplicationEngine &engine);
// Before the first window, once the app object is made (drawing.cpp): draws
// this run with the processor, or with the graphics card and opens the app
// again without it when its driver gives nothing to draw with.
void choose_drawing(bool without_card);
// Whether Qt Quick can draw with this PC's graphics driver, or Windows' own
// renderer without one, tried with no window (trial.cpp).
bool graphics_work();
// Loads the QML at `url`, whose window isn't shown, and runs the event loop
// for a second. Whether it made anything (trial.cpp).
bool loads_hidden(QQmlApplicationEngine &engine, rust::Str url);
// Debug builds only (`NECTARLINK_DEV_QML`, defined in app_helpers.cpp):
// makes `engine` load the app's QML from `dir`, a copy or checkout of
// desktop/app/qml, instead of the compiled module, and writes the module's
// qmldir for it into `gen_dir`. Before the engine's first load. False if
// `dir` has no App.qml or `gen_dir` can't be written.
bool dev_qml_install(QQmlApplicationEngine &engine, rust::Str dir, rust::Str gen_dir);

// Starts an OS-level drag-and-drop operation for a local file or text fallback
// so items dragged out of the Shelf can be dropped into Explorer or any app.
bool start_external_drag(rust::Str file_path, rust::Str text_fallback);
// The same for several files and folders at once (the phone's Files view,
// #1389), offered to copy.
bool start_external_drag_files(rust::Slice<const rust::String> paths);

// Installs the NectarLink and Qt translations for `language` (a locale name
// such as "zh_CN", or "" for the system's), replacing those installed before.
// `dir` is the folder holding the executable, where windeployqt and the
// packaging script stage the .qm files. Call after QGuiApplication is
// created and before the QML engine loads, so that every qsTr() resolves on
// the first pass; called again later, it retranslates the open windows.
// Returns true when NectarLink's own translation was found and installed.
bool install_translator(rust::Str dir, rust::Str language);
rust::Vec<rust::String> system_ui_languages();

// `text` in the installed language (Qt's translate), for the strings the app
// builds in Rust; `text` itself when there is no translation.
rust::String translate(rust::Str context, rust::Str text);
// Whether the app lays out right to left, and setting it (the open windows turn too).
bool app_layout_right_to_left();
void set_app_layout_right_to_left(bool right_to_left);

// What Qt made of a picture, for Rust to copy in one go: a rust::Vec only
// takes bytes one at a time. Either decoded pixels (32-bit ARGB, rows without
// gaps) or an encoded file. Empty when it failed.
class ImageBytes {
public:
    ImageBytes() = default;
    explicit ImageBytes(const QImage &pixels)
        : m_pixels(pixels.convertToFormat(QImage::Format_ARGB32))
    {
    }
    explicit ImageBytes(const QByteArray &file)
        : m_file(file)
    {
    }
    uint32_t width() const { return static_cast<uint32_t>(m_pixels.width()); }
    uint32_t height() const { return static_cast<uint32_t>(m_pixels.height()); }
    rust::Slice<const uint8_t> bytes() const
    {
        if (!m_pixels.isNull())
            return { m_pixels.constBits(), static_cast<size_t>(m_pixels.sizeInBytes()) };
        return { reinterpret_cast<const uint8_t *>(m_file.constData()), static_cast<size_t>(m_file.size()) };
    }
    void set_file(const QByteArray &file) { m_file = file; }

private:
    QImage m_pixels;
    QByteArray m_file;
};
std::unique_ptr<ImageBytes> empty_image_bytes();

// Decodes image bytes (PNG, JPEG, WebP, BMP, etc.) into pixels.
std::unique_ptr<ImageBytes> decode_image(rust::Slice<const uint8_t> bytes);

// Encodes `width` x `height` pixels (32-bit BGRA rows without gaps) as a JPEG
// at `quality` (0 to 100), without their transparency, or as a PNG with it.
std::unique_ptr<ImageBytes> encode_image(
    rust::Slice<const uint8_t> bgra, uint32_t width, uint32_t height, bool jpeg, int32_t quality);

// Re-encodes an image as a JPEG no more than `max_side` pixels on a side, at
// `quality` (0 to 100), upright and on white where it was transparent. Empty
// when it can't be read or written.
std::unique_ptr<ImageBytes> shrink_image_jpeg(rust::Slice<const uint8_t> bytes, int32_t max_side, int32_t quality);

// Re-encodes an image as a `width` x `height` JPEG at `quality`: scaled to
// cover that frame, its middle kept, upright and on black where it was
// transparent. Empty when it can't be read or written, or is too big to.
std::unique_ptr<ImageBytes> cover_image_jpeg(rust::Slice<const uint8_t> bytes, int32_t width, int32_t height, int32_t quality);

// The image formats Qt can read here, as lowercase file extensions (`jpg`,
// `png`). Run after the QGuiApplication exists, so the plugins are found.
rust::Vec<rust::String> readable_image_formats();

// Native macOS clipboard support: changeCount, privacy detection, and direct reading/writing.
int64_t mac_clipboard_change_count();
rust::String mac_clipboard_read_text(bool &is_private);
bool mac_clipboard_write_text(rust::Str text, bool is_private);
// The clipboard's data of `type` ("public.html", "public.rtf") as text; empty without any.
rust::String mac_clipboard_read_type(rust::Str type);
// Writes text with its HTML and RTF, each left out when empty.
bool mac_clipboard_write_rich(rust::Str text, rust::Str html, rust::Str rtf);
// How macOS lets this app read the clipboard (NSPasteboardAccessBehavior:
// 3 is never), or -1 where it has no such setting.
int32_t mac_clipboard_access();
void mac_set_dock_visible(bool visible);

int64_t mac_local_offset_ms(int64_t at_ms);
uint64_t mac_free_space(rust::Str path, bool &ok);

// Linux QSystemTrayIcon + QMenu, screen geometry, activation token, and QClipboard.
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
    bool hidden);
void linux_tray_set_hidden(bool hidden);
void linux_tray_set_tooltip(rust::Str tooltip);
void linux_tray_set_batteries(rust::Slice<const rust::String> rows);
void linux_tray_set_one_colour(bool one_colour, rust::Str icon_name, rust::Str icon_path);
void linux_tray_set_badge(bool waiting);
void linux_tray_set_sharing(rust::Str stop_label);
void linux_tray_set_pause_label(rust::Str label);
void linux_tray_set_find_phone_enabled(bool enabled);
void linux_tray_set_can_clear(bool can);
void linux_tray_set_island_hidden(bool hidden);
void linux_tray_teardown();
rust::String linux_tray_wait_action(uint32_t timeout_ms);
uint32_t linux_tray_double_click_ms();
bool linux_tray_is_available();
rust::Vec<int32_t> linux_tray_anchor();
// The media tray icon (#911), a second QSystemTrayIcon on Linux; nothing elsewhere.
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
    rust::Str open_label);
void linux_media_tray_hide();
rust::String linux_media_tray_wait_action(uint32_t timeout_ms);
void linux_media_tray_push_action(rust::Str action);

bool linux_work_area(int32_t &x, int32_t &y, int32_t &w, int32_t &h);
bool linux_screen_geometry(int32_t &x, int32_t &y, int32_t &w, int32_t &h);
void linux_set_activation_token(rust::Str token);

uint64_t linux_clipboard_sequence();
uint64_t linux_clipboard_wait_change(uint64_t last_seq, uint32_t timeout_ms);
void linux_clipboard_notify_external();
bool linux_clipboard_read(
    bool check_privacy,
    bool &is_private,
    bool &has_files,
    rust::String &text,
    rust::String &html,
    rust::String &rtf,
    ImageBytes &png);
// The clipboard's types, and its data of one of them, as Qt has them.
rust::Vec<rust::String> linux_clipboard_formats();
rust::Vec<uint8_t> linux_clipboard_data(rust::Str format);
rust::Vec<rust::String> linux_clipboard_read_files();
bool linux_clipboard_write_text(rust::Str text, rust::Str html, rust::Str rtf, bool is_private);
bool linux_clipboard_write_image_png(rust::Slice<const uint8_t> png, rust::Slice<const uint8_t> jpeg);
bool linux_clipboard_write_files(rust::Slice<const rust::String> paths);

// Quitting (#814). Watches for Qt starting to end the app, and for the
// session ending, so no window holds its close back then.
void watch_app_quit();
// Keeps the second press of a double click that closed one of our windows from
// the window underneath (#1653). Windows only; nothing elsewhere.
void guard_closing_clicks();
// Qt has started to end the app (QEvent::Quit or aboutToQuit).
bool app_quit_in_progress();
// The app is ending or the session is: NativeWindow ignores closeGuard.
bool close_guard_suspended();
// A native menu (an empty item is a separator) at (x, y) in the visible
// top-level window named `owner`, or at the pointer without one. Returns the
// index of the item picked, or -1. Blocks until it closes (Linux, macOS).
int32_t popup_menu_at(rust::Str owner, int32_t x, int32_t y, rust::Slice<const rust::String> items);
// macOS: the app menu's Quit (and Cmd+Q) goes through the app's own quit,
// which asks first when something live would stop.
void mac_install_app_menu(rust::Str quit_label);
