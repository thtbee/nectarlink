// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Qt calls that cxx-qt-lib doesn't wrap (see `cpp/app_helpers.cpp`).

#[cxx::bridge]
pub mod ffi {
    unsafe extern "C++" {
        include!("app_helpers.h");
        include!("video_view.h");
        include!("cxx-qt-lib/qguiapplication.h");
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QGuiApplication = cxx_qt_lib::QGuiApplication;
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;

        #[allow(dead_code)]
        fn create_qt_app() -> UniquePtr<QGuiApplication>;

        #[cfg(target_os = "linux")]
        fn register_qt_main_thread();

        /// The latest picture of a video stream (32-bit BGRX rows), for
        /// `VideoView`s showing it. Any thread.
        fn video_frame(stream: &str, width: u32, height: u32, bgrx: &[u8]);
        /// The latest GPU-shared picture of a video stream (Windows D3D11
        /// RGBA8 NT handle + keyed mutex). Returns `false` if GPU presentation
        /// is unavailable so the caller can fall back to `video_frame`.
        #[allow(dead_code)]
        fn video_gpu_frame(stream: &str, width: u32, height: u32, epoch: u64, handle: usize) -> bool;
        /// The graphics card (its LUID) that draws the stream's window, or
        /// any stream's while its own hasn't drawn; 0 when none has. Windows
        /// only. Any thread.
        #[allow(dead_code)]
        fn video_card(stream: &str) -> u64;
        /// The stream ended: its views go blank. Any thread.
        fn video_clear(stream: &str);

        /// Must run before `QGuiApplication` is created. Qt's messages go to
        /// `qml.log` in `log_dir`, beside the app's own log.
        fn prepare_qt(log_dir: &str);
        /// Like `prepare_qt`, without the QML log file: for the installer
        /// and uninstaller, which mustn't create the app's data folder.
        fn prepare_qt_without_log();
        /// Like `prepare_qt`, for `--ui-check`: Qt's messages go to stderr
        /// instead of the log file, and QML warnings and errors are counted.
        fn prepare_qt_for_ui_check();
        /// Sets the variables Qt reads, once. The `prepare_qt` ones do it too;
        /// on Linux `main` calls it before it starts any thread.
        #[cfg(target_os = "linux")]
        fn set_qt_environment();

        /// Draws the app at `percent` of its normal size. Before the app object is
        /// made. `QT_SCALE_FACTOR` set by hand wins.
        fn set_ui_scale(percent: i32);
        /// Draws text with the system's own renderer (hinted to whole pixels)
        /// when `native`, else with Qt's (#460, #785). For windows and items
        /// made from then on.
        fn set_text_render_type(native: bool);
        /// Steps animations at the screen's own rate, or on Qt's 16 ms timer
        /// when off. After the app object is made; can change at any time.
        fn pace_animations(on: bool);
        /// A step of a switch between the main window's pages, for the frame
        /// log. Nothing while that's off.
        fn mark_page_switch(phase: &str, pages: &str);
        /// How long nothing in the app has moved, in ms: no animation, video
        /// or window, and no wheel, touch or mouse button.
        fn still_for_ms() -> i32;
        /// Whether QML's unused memory is freed in one go.
        fn qml_collects_at_once() -> bool;
        /// Windows' own title bars take these colors (0xRRGGBB; below zero, the
        /// system's), now and on windows opened later. Windows 11 only.
        fn tint_title_bars(surface: i32, text: i32);
        /// Turns off the animation Windows and macOS give a window as it opens
        /// and closes, now and on windows opened later, or gives it back to
        /// the system. Nothing on Linux.
        fn still_windows(on: bool);
        /// The highest device pixel ratio of the screens (App size included),
        /// or 1 before the app object is made (#1163).
        fn app_pixel_ratio() -> f64;
        /// How many QML warnings and errors there were since
        /// `prepare_qt_for_ui_check`.
        fn qml_problem_count() -> i32;
        fn add_app_icon_image(size: i32, rgba: &[u8]);
        fn apply_app_icon();
        fn keep_running_without_windows();
        /// Qt logical work area for the given Shelf rectangle (primary if it is empty).
        fn shelf_work_area(x: i32, y: i32, width: i32, height: i32) -> Vec<i32>;
        /// Frees what the hidden Qt Quick window with this object name no
        /// longer shows, and drops its native window; Qt makes a new one when
        /// it shows again.
        fn drop_hidden_surface(object_name: &str);
        /// Primary work area and current pointer in the same logical coordinates.
        #[cfg(windows)]
        fn shelf_edge_sample() -> Vec<i32>;
        /// Whether Qt is on Wayland and LayerShellQt is there for this Qt
        /// (Linux). Loads it, so ask only on a desktop with layer-shell.
        #[allow(dead_code)]
        fn linux_layer_shell_ready() -> bool;
        /// Promotes Wayland overlay windows (Island, Shelf, Laser) to
        /// wlr-layer-shell and keeps Island anchors in sync (Linux).
        #[allow(dead_code)]
        fn linux_attach_layer_shell_overlays();
        /// Watches for Qt ending the app and for the session ending, so no
        /// window holds its close back then (#814). After the app is made.
        fn watch_app_quit();
        /// Keeps the second press of a double click that closed one of our windows
        /// from the window underneath (#1653, Windows). After the app is made.
        fn guard_closing_clicks();
        /// Qt has started to end the app (a quit event, from us or the system).
        fn app_quit_in_progress() -> bool;
        /// A native menu at `(x, y)` in the visible window named `owner` (an
        /// empty item is a separator): the index picked, or -1. Linux, macOS.
        #[allow(dead_code)]
        fn popup_menu_at(owner: &str, x: i32, y: i32, items: &[String]) -> i32;
        /// macOS: the app menu's Quit and Cmd+Q ask to quit like every other
        /// Quit. Elsewhere it does nothing.
        fn mac_install_app_menu(quit_label: &str);
        /// Asks the desktop's session manager not to start the app again at
        /// the next login: Start at login does that (Linux).
        fn stay_out_of_session_restore();
        /// Registers the fonts compiled in under `:/fonts/`; returns how
        /// many loaded.
        fn load_bundled_fonts() -> i32;
        /// The family of the system's UI font (#733). After the app is made.
        fn system_ui_font() -> String;
        /// How many font families are installed. The first call makes Qt's list of them.
        fn installed_font_count() -> i32;
        /// The installed font families that have the letters for `language`
        /// (a locale name such as "zh_CN"), sorted for it, without symbol
        /// and icon fonts or the app's own mono and serif (#733).
        fn ui_font_families(language: &str) -> Vec<String>;
        /// Whether a font family of that name is installed (#733).
        fn font_family_installed(family: &str) -> bool;
        /// Clears Qt pixmap caches and trims the process working set.
        fn trim_memory_caches();
        /// Records the active QML engine so `trim_memory_caches` can run GC and
        /// clear component caches.
        fn register_qml_app_engine(engine: Pin<&mut QQmlApplicationEngine>);
        /// Before the first window, once the app object is made: draws this run
        /// with the processor, or with the graphics card and opens the app again
        /// without it when its driver gives nothing to draw with (not on Windows,
        /// where Qt goes over to Windows' own renderer).
        fn choose_drawing(without_card: bool);
        /// Whether Qt Quick can draw here: loads the graphics driver as the
        /// first window does, with no window (`--trial`).
        fn graphics_work() -> bool;
        /// Loads the QML at `url`, whose window isn't shown, and runs the event
        /// loop for a second. Whether it made anything (`--trial`).
        fn loads_hidden(engine: Pin<&mut QQmlApplicationEngine>, url: &str) -> bool;
        /// Debug builds only (`dev_qml`): makes `engine` load the app's QML
        /// from `dir` instead of the compiled module, with the module's
        /// qmldir written into `gen_dir`. Before the engine's first load.
        /// False if `dir` has no `App.qml` or `gen_dir` can't be written.
        #[cfg(debug_assertions)]
        fn dev_qml_install(engine: Pin<&mut QQmlApplicationEngine>, dir: &str, gen_dir: &str) -> bool;
        /// Starts a native OS drag-and-drop operation for a local file or text.
        fn start_external_drag(file_path: &str, text_fallback: &str) -> bool;
        /// The same for several local files and folders at once, to copy.
        fn start_external_drag_files(paths: &[String]) -> bool;
        /// Whether this OS build supports excluding NectarLink windows from screen capture.
        fn hide_from_screen_capture_supported() -> bool;
        /// Excludes (or restores) all top-level NectarLink windows from screen sharing and screenshots.
        fn set_hide_from_screen_capture(hide: bool);

        /// Installs the NectarLink and Qt translations for `language` (a
        /// locale name, or "" for the system's), looking in `dir` for the
        /// .qm files and replacing those installed before. Run after the
        /// `QGuiApplication` exists; before any QML engine loads, or later to
        /// retranslate the open windows. Returns true when NectarLink's own
        /// translation was installed.
        fn install_translator(dir: &str, language: &str) -> bool;
        /// The languages the user prefers, in order (`de-DE`, `en-US`).
        fn system_ui_languages() -> Vec<String>;

        /// `text` in the installed language (`QCoreApplication::translate`).
        fn translate(context: &str, text: &str) -> String;
        /// Whether the app lays out right to left
        /// (`QGuiApplication::layoutDirection`).
        #[allow(dead_code)]
        fn app_layout_right_to_left() -> bool;
        /// Lays the app out from right to left, or from left to right, the
        /// open windows too (`QGuiApplication::setLayoutDirection`).
        fn set_app_layout_right_to_left(right_to_left: bool);

        /// What Qt made of a picture: decoded pixels, or an encoded file.
        /// [`crate::qt_image`] copies it out. Empty when it failed.
        type ImageBytes;
        #[allow(dead_code)]
        fn width(self: &ImageBytes) -> u32;
        #[allow(dead_code)]
        fn height(self: &ImageBytes) -> u32;
        fn bytes(self: &ImageBytes) -> &[u8];
        #[allow(dead_code)]
        fn empty_image_bytes() -> UniquePtr<ImageBytes>;

        /// Decodes image bytes into 32-bit pixels, B, G, R, A in memory.
        #[allow(dead_code)]
        fn decode_image(bytes: &[u8]) -> UniquePtr<ImageBytes>;

        /// Encodes B, G, R, A pixels as a PNG, or as a JPEG at `quality`
        /// (0 to 100) without their transparency.
        #[allow(dead_code)]
        fn encode_image(
            bgra: &[u8],
            width: u32,
            height: u32,
            jpeg: bool,
            quality: i32,
        ) -> UniquePtr<ImageBytes>;

        /// Re-encodes an image as a JPEG of at most `max_side` pixels a side
        /// at `quality` (0 to 100); empty when Qt can't read or write it.
        fn shrink_image_jpeg(bytes: &[u8], max_side: i32, quality: i32) -> UniquePtr<ImageBytes>;

        /// Re-encodes an image as a `width` × `height` JPEG at `quality`,
        /// scaled to cover that frame with its middle kept (the phone
        /// picture's custom image); empty when Qt can't read or write it.
        fn cover_image_jpeg(bytes: &[u8], width: i32, height: i32, quality: i32) -> UniquePtr<ImageBytes>;

        /// The image formats Qt can read here, as lowercase file extensions.
        /// Run after the `QGuiApplication` exists.
        fn readable_image_formats() -> Vec<String>;

        #[allow(dead_code)]
        fn mac_clipboard_change_count() -> i64;

        #[allow(dead_code)]
        fn mac_clipboard_read_text(is_private: &mut bool) -> String;

        #[allow(dead_code)]
        fn mac_clipboard_write_text(text: &str, is_private: bool) -> bool;

        /// The clipboard's data of `kind` ("public.html", "public.rtf") as
        /// text; empty without any.
        #[allow(dead_code)]
        fn mac_clipboard_read_type(kind: &str) -> String;

        /// Writes text with its HTML and RTF, each left out when empty.
        #[allow(dead_code)]
        fn mac_clipboard_write_rich(text: &str, html: &str, rtf: &str) -> bool;

        /// How macOS lets this app read the clipboard
        /// (`NSPasteboardAccessBehavior`: 3 is never), or -1 where it has no
        /// such setting.
        #[allow(dead_code)]
        fn mac_clipboard_access() -> i32;

        /// Shows or hides the Dock icon (macOS; does nothing elsewhere).
        #[allow(dead_code)]
        fn mac_set_dock_visible(visible: bool);

        #[allow(dead_code)]
        fn mac_local_offset_ms(at_ms: i64) -> i64;

        #[allow(dead_code)]
        fn mac_free_space(path: &str, ok: &mut bool) -> u64;

        #[allow(dead_code)]
        #[allow(clippy::too_many_arguments)]
        fn linux_tray_setup(
            icon_path: &str,
            tooltip: &str,
            open_label: &str,
            now_playing_label: &str,
            command_palette_label: &str,
            shelf_label: &str,
            take_photo_label: &str,
            scan_document_label: &str,
            find_phone_label: &str,
            open_link_label: &str,
            pause_notifications_label: &str,
            clear_notifications_label: &str,
            show_island_label: &str,
            quit_label: &str,
            hidden: bool,
        );

        #[allow(dead_code)]
        fn linux_tray_set_hidden(hidden: bool);

        #[allow(dead_code)]
        fn linux_tray_set_tooltip(tooltip: &str);

        #[allow(dead_code)]
        fn linux_tray_set_batteries(rows: &[String]);

        /// The theme icon `icon_name` when `one_colour` (the color one,
        /// `icon_path`, if the theme doesn't have it), else the color one.
        #[allow(dead_code)]
        fn linux_tray_set_one_colour(one_colour: bool, icon_name: &str, icon_path: &str);

        /// Puts the unread dot on the tray icon, or takes it off.
        #[allow(dead_code)]
        fn linux_tray_set_badge(waiting: bool);

        /// Marks the tray icon and shows `stop_label` in its menu while a phone
        /// views this PC; an empty label takes both away.
        #[allow(dead_code)]
        fn linux_tray_set_sharing(stop_label: &str);

        #[allow(dead_code)]
        fn linux_tray_set_pause_label(label: &str);

        #[allow(dead_code)]
        fn linux_tray_set_find_phone_enabled(enabled: bool);

        #[allow(dead_code)]
        fn linux_tray_set_can_clear(can: bool);

        #[allow(dead_code)]
        fn linux_tray_set_island_hidden(hidden: bool);

        #[allow(dead_code)]
        fn linux_tray_teardown();

        /// The tray's next click or menu pick, or "" after `timeout_ms` without
        /// one (`u32::MAX` waits as long as it takes) and once it's torn down.
        #[allow(dead_code)]
        fn linux_tray_wait_action(timeout_ms: u32) -> String;

        /// The desktop's double-click time in milliseconds, for telling one
        /// click on the tray icon from two (#914).
        #[allow(dead_code)]
        fn linux_tray_double_click_ms() -> u32;

        #[allow(dead_code)]
        fn linux_tray_is_available() -> bool;

        #[allow(dead_code)]
        fn linux_tray_anchor() -> Vec<i32>;

        /// Shows or updates the media tray icon (#911): the theme icon
        /// `icon_name` (the SVG at `icon_path` if the theme lacks it), its
        /// tooltip and its menu. Linux; nothing elsewhere.
        #[allow(dead_code)]
        #[allow(clippy::too_many_arguments)]
        fn linux_media_tray_show(
            icon_name: &str,
            icon_path: &str,
            tooltip: &str,
            previous_label: &str,
            previous_enabled: bool,
            play_pause_label: &str,
            play_pause_enabled: bool,
            next_label: &str,
            next_enabled: bool,
            open_label: &str,
        );

        /// Removes the media tray icon.
        #[allow(dead_code)]
        fn linux_media_tray_hide();

        /// The media tray icon's next click or menu pick ("" after
        /// `timeout_ms` without one).
        #[allow(dead_code)]
        fn linux_media_tray_wait_action(timeout_ms: u32) -> String;

        /// Queues a click or menu pick for `linux_media_tray_wait_action`, from
        /// the media tray item that isn't Qt's (`linux/media_sni.rs`).
        #[allow(dead_code)]
        fn linux_media_tray_push_action(action: &str);

        #[allow(dead_code)]
        fn linux_work_area(x: &mut i32, y: &mut i32, w: &mut i32, h: &mut i32) -> bool;

        #[allow(dead_code)]
        fn linux_screen_geometry(x: &mut i32, y: &mut i32, w: &mut i32, h: &mut i32) -> bool;

        #[allow(dead_code)]
        fn linux_set_activation_token(token: &str);

        #[allow(dead_code)]
        fn linux_clipboard_sequence() -> u64;

        #[allow(dead_code)]
        fn linux_clipboard_wait_change(last_seq: u64, timeout_ms: u32) -> u64;

        #[allow(dead_code)]
        #[allow(clippy::too_many_arguments)]
        fn linux_clipboard_read(
            check_privacy: bool,
            is_private: &mut bool,
            has_files: &mut bool,
            text: &mut String,
            html: &mut String,
            rtf: &mut String,
            png: Pin<&mut ImageBytes>,
        ) -> bool;

        /// The clipboard's types, as Qt has them. It sees another app's clipboard on Wayland
        /// only while one of our windows has the focus.
        #[allow(dead_code)]
        fn linux_clipboard_formats() -> Vec<String>;

        /// The clipboard's data of one type; empty without any.
        #[allow(dead_code)]
        fn linux_clipboard_data(format: &str) -> Vec<u8>;

        #[allow(dead_code)]
        fn linux_clipboard_read_files() -> Vec<String>;

        #[allow(dead_code)]
        fn linux_clipboard_write_text(text: &str, html: &str, rtf: &str, is_private: bool) -> bool;

        #[allow(dead_code)]
        fn linux_clipboard_write_image_png(png: &[u8], jpeg: &[u8]) -> bool;

        #[allow(dead_code)]
        fn linux_clipboard_write_files(paths: &[String]) -> bool;
    }
}
