// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `PhoneFiles`: the phone's files for the Files view of the Photos page
//! (`PhoneFilesPane.qml`), as JSON lists QML reads.

use std::{path::PathBuf, pin::Pin};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QList, QString, QStringList, QUrl};

use crate::{phone_files, state::Changes};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// The phone shown.
        #[qproperty(QString, device)]
        /// Which view of the Photos page is up, "photos" or "files", kept
        /// while the app runs.
        #[qproperty(QString, section)]
        /// The folder's state: "idle", "loading", "ready", "offline", "off",
        /// "unsupported" or "failed".
        #[qproperty(QString, status)]
        /// Listed again while what's there stays shown.
        #[qproperty(bool, refreshing)]
        #[qproperty(bool, connected)]
        /// Whether the phone takes changes (uploads, renames, new folders, deletes).
        #[qproperty(bool, can_write, cxx_name = "canWrite")]
        /// The folder shown ("" for the phone's storage).
        #[qproperty(QString, folder)]
        /// The folders from the root to it (JSON: `[{ "name", "path" }]`).
        #[qproperty(QString, crumbs)]
        /// The phone's storage and the known folders it has (JSON, as `crumbs`).
        #[qproperty(QString, places)]
        /// What the folder holds, sorted and searched (JSON).
        #[qproperty(QString, rows)]
        /// How many rows show, are in the folder, and are hidden.
        #[qproperty(i32, shown)]
        #[qproperty(i32, total)]
        #[qproperty(i32, hidden)]
        /// "name", "date", "size" or "kind".
        #[qproperty(QString, sort)]
        #[qproperty(bool, descending)]
        #[qproperty(QString, query)]
        #[qproperty(bool, show_hidden, cxx_name = "showHidden")]
        /// The job running: "open", "save", "upload", "delete", "rename",
        /// "newFolder", "move", or "" for none.
        #[qproperty(QString, job)]
        /// The one file it's for ("" for several).
        #[qproperty(QString, job_name, cxx_name = "jobName")]
        #[qproperty(i32, job_files, cxx_name = "jobFiles")]
        #[qproperty(i32, job_files_done, cxx_name = "jobFilesDone")]
        #[qproperty(f64, job_bytes, cxx_name = "jobBytes")]
        #[qproperty(f64, job_bytes_done, cxx_name = "jobBytesDone")]
        #[qproperty(bool, job_waiting, cxx_name = "jobWaiting")]
        /// Files the phone has no trash for, waiting to be deleted for good or kept.
        #[qproperty(i32, untrashable)]
        /// Why the path typed in the path bar wasn't opened ("" for nothing to say).
        #[qproperty(QString, path_problem, cxx_name = "pathProblem")]
        /// Bumped whenever loaded thumbnails for the folder shown change.
        #[qproperty(i32, thumb_revision, cxx_name = "thumbRevision")]
        /// The phone's paths whose copies are here to drag onto the PC, as a
        /// JSON list (#1389).
        #[qproperty(QString, drag_ready, cxx_name = "dragReady")]
        type PhoneFiles = super::PhoneFilesRust;
    }

    impl cxx_qt::Threading for PhoneFiles {}
    impl cxx_qt::Initialize for PhoneFiles {}

    unsafe extern "RustQt" {
        /// Shows a phone's files: its storage the first time, the folder
        /// shown again after that.
        #[qinvokable]
        fn open(self: &PhoneFiles, device: &QString);
        /// The Files view left the screen.
        #[qinvokable]
        fn hide(self: &PhoneFiles);
        /// Lists a folder of the phone ("" for its storage).
        #[qinvokable]
        #[cxx_name = "openFolder"]
        fn open_folder(self: &PhoneFiles, path: &QString);
        #[qinvokable]
        fn refresh(self: &PhoneFiles);
        /// Opens a folder typed or pasted in the path bar: "" when it's
        /// asked for, or why it can't be a path. A folder the phone hasn't
        /// got says so in `pathProblem`.
        #[qinvokable]
        #[cxx_name = "goToPath"]
        fn go_to_path(self: &PhoneFiles, text: &QString) -> QString;
        /// The path bar was left or typed in again.
        #[qinvokable]
        #[cxx_name = "clearPathProblem"]
        fn clear_path_problem(self: &PhoneFiles);
        /// Sorts by a key; the same key again turns the order round.
        #[qinvokable]
        #[cxx_name = "sortBy"]
        fn sort_by(self: &PhoneFiles, key: &QString);
        /// Shows only the names in the folder with this in them.
        #[qinvokable]
        fn search(self: &PhoneFiles, query: &QString);
        /// Shows or hides dot files and Android's own folders.
        #[qinvokable]
        #[cxx_name = "revealHidden"]
        fn reveal_hidden(self: &PhoneFiles, show: bool);
        /// Opens a file in this PC's app for it (a folder opens in the list).
        #[qinvokable]
        #[cxx_name = "openFile"]
        fn open_file(self: &PhoneFiles, path: &QString);
        /// Saves files and folders to a folder (a URL), or "" for where
        /// received files go.
        #[qinvokable]
        #[cxx_name = "saveItems"]
        fn save_items(self: &PhoneFiles, paths: &QStringList, folder_url: &QString);
        /// Sends files and folders on this PC (URLs) to the folder shown.
        #[qinvokable]
        fn upload(self: &PhoneFiles, urls: &QStringList);
        /// Renames an entry: "" when it goes ahead, or why it can't.
        #[qinvokable]
        fn rename(self: &PhoneFiles, path: &QString, name: &QString) -> QString;
        /// A free name for a new folder in the folder shown.
        #[qinvokable]
        #[cxx_name = "newFolderName"]
        fn new_folder_name(self: &PhoneFiles) -> QString;
        /// Makes a folder in the folder shown: "" when it goes ahead, or why it can't.
        #[qinvokable]
        #[cxx_name = "newFolder"]
        fn new_folder(self: &PhoneFiles, name: &QString) -> QString;
        /// Deletes entries: media to the phone's trash, the rest for good
        /// when `forGood`.
        #[qinvokable]
        #[cxx_name = "deleteItems"]
        fn delete_items(self: &PhoneFiles, paths: &QStringList, for_good: bool);
        /// Moves entries picked in another folder to the folder shown, on the phone.
        #[qinvokable]
        #[cxx_name = "moveItems"]
        fn move_items(self: &PhoneFiles, paths: &QStringList);
        #[qinvokable]
        #[cxx_name = "deleteUntrashable"]
        fn delete_untrashable(self: &PhoneFiles);
        #[qinvokable]
        #[cxx_name = "keepUntrashable"]
        fn keep_untrashable(self: &PhoneFiles);
        /// Stops the job running.
        #[qinvokable]
        fn stop(self: &PhoneFiles);
        /// The loaded `file:` URL for a thumbnail in the folder shown, or `""`.
        #[qinvokable]
        #[cxx_name = "thumbFor"]
        fn thumb_for(self: &PhoneFiles, path: &QString) -> QString;
        /// Requests a thumbnail for a visible photo or video row (`""` while loading,
        /// or a `file:` URL right away when already loaded).
        #[qinvokable]
        #[cxx_name = "needThumb"]
        fn need_thumb(self: &PhoneFiles, path: &QString) -> QString;
        /// Cancels any queued or in-flight thumbnail request for a row leaving view.
        #[qinvokable]
        #[cxx_name = "dropThumb"]
        fn drop_thumb(self: &PhoneFiles, path: &QString);
        /// Brings the files and folders at `paths` over, so they can be
        /// dragged onto the PC (a job, with its progress and Stop).
        #[qinvokable]
        #[cxx_name = "prepareDrag"]
        fn prepare_drag(self: &PhoneFiles, paths: &QStringList);
        /// The system drag of `paths`, once they're here: whether they were
        /// dropped somewhere. Call it outside a pointer event's delivery
        /// (`Qt.callLater`): it runs its own event loop until the drop.
        #[qinvokable]
        #[cxx_name = "startDrag"]
        fn start_drag(self: &PhoneFiles, paths: &QStringList) -> bool;
    }
}

#[derive(Default)]
pub struct PhoneFilesRust {
    device: QString,
    section: QString,
    status: QString,
    refreshing: bool,
    connected: bool,
    can_write: bool,
    folder: QString,
    crumbs: QString,
    places: QString,
    rows: QString,
    shown: i32,
    total: i32,
    hidden: i32,
    sort: QString,
    descending: bool,
    query: QString,
    show_hidden: bool,
    job: QString,
    job_name: QString,
    job_files: i32,
    job_files_done: i32,
    job_bytes: f64,
    job_bytes_done: f64,
    job_waiting: bool,
    untrashable: i32,
    path_problem: QString,
    thumb_revision: i32,
    drag_ready: QString,
    /// What was last shown, to skip refreshes that change nothing.
    last: Option<phone_files::View>,
}

fn count(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

fn strings(list: &QStringList) -> Vec<String> {
    QList::<QString>::from(list).iter().map(String::from).filter(|s| !s.is_empty()).collect()
}

/// A local path from a `file:` URL (or a path as it is).
fn local_path(url: &str) -> Option<PathBuf> {
    let raw = QUrl::from(&QString::from(url))
        .to_local_file()
        .map(|p| String::from(&p))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| url.to_owned());
    let raw = raw.trim();
    (!raw.is_empty()).then(|| PathBuf::from(raw))
}

impl cxx_qt::Initialize for qobject::PhoneFiles {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("PhoneFiles");
        self.as_mut().set_section(QString::from("photos"));
        self.as_mut().set_status(QString::from("idle"));
        self.as_mut().set_crumbs(QString::from("[]"));
        self.as_mut().set_places(QString::from("[]"));
        self.as_mut().set_rows(QString::from("[]"));
        self.as_mut().set_drag_ready(QString::from("[]"));
        self.as_mut().set_sort(QString::from("name"));
        super::subscribe(self.qt_thread(), Changes::PHONE_FILES | Changes::CAPABILITIES, Self::update_view);
        self.update_view();
    }
}

impl qobject::PhoneFiles {
    fn update_view(mut self: Pin<&mut Self>) {
        let view = phone_files::view();
        if self.rust().last.as_ref() == Some(&view) {
            return;
        }
        let last = self.as_mut().rust_mut().last.take();
        let differs =
            |f: fn(&phone_files::View) -> &serde_json::Value| last.as_ref().is_none_or(|l| f(l) != f(&view));
        self.as_mut().set_device(QString::from(&view.device.map(|d| d.to_string()).unwrap_or_default()));
        self.as_mut().set_status(QString::from(view.status.as_str()));
        self.as_mut().set_refreshing(view.refreshing);
        self.as_mut().set_connected(view.connected);
        self.as_mut().set_can_write(view.can_write);
        self.as_mut().set_folder(QString::from(&view.folder));
        if differs(|v| &v.crumbs) {
            self.as_mut().set_crumbs(QString::from(&view.crumbs.to_string()));
        }
        if differs(|v| &v.places) {
            self.as_mut().set_places(QString::from(&view.places.to_string()));
        }
        // The rows come printed: compared as text, set only when they change.
        if last.as_ref().is_none_or(|l| l.rows != view.rows) {
            self.as_mut().set_rows(QString::from(view.rows.as_str()));
        }
        self.as_mut().set_shown(count(view.shown));
        self.as_mut().set_total(count(view.total));
        self.as_mut().set_hidden(count(view.hidden));
        self.as_mut().set_sort(QString::from(view.sort.as_str()));
        self.as_mut().set_descending(view.descending);
        self.as_mut().set_query(QString::from(&view.query));
        self.as_mut().set_show_hidden(view.show_hidden);
        self.as_mut().set_job(QString::from(view.job.map_or("", |j| j.as_str())));
        self.as_mut().set_job_name(QString::from(&view.job_name));
        self.as_mut().set_job_files(count(view.job_files));
        self.as_mut().set_job_files_done(count(view.job_files_done));
        self.as_mut().set_job_bytes(view.job_bytes as f64);
        self.as_mut().set_job_bytes_done(view.job_bytes_done as f64);
        self.as_mut().set_job_waiting(view.job_waiting);
        self.as_mut().set_untrashable(count(view.untrashable));
        self.as_mut().set_path_problem(QString::from(&view.path_problem));
        self.as_mut().set_thumb_revision((view.thumb_revision & 0x7fff_ffff) as i32);
        if last.as_ref().is_none_or(|l| l.drag_ready != view.drag_ready) {
            let ready = serde_json::to_string(&view.drag_ready).unwrap_or_else(|_| "[]".into());
            self.as_mut().set_drag_ready(QString::from(&ready));
        }
        self.as_mut().rust_mut().last = Some(view);
    }

    pub fn open(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            phone_files::open(device);
        }
    }

    pub fn hide(&self) {
        phone_files::hide();
    }

    pub fn open_folder(&self, path: &QString) {
        phone_files::open_folder(String::from(path));
    }

    pub fn refresh(&self) {
        phone_files::refresh();
    }

    pub fn go_to_path(&self, text: &QString) -> QString {
        QString::from(&phone_files::go_to_path(String::from(text)))
    }

    pub fn clear_path_problem(&self) {
        phone_files::clear_path_problem();
    }

    pub fn sort_by(&self, key: &QString) {
        phone_files::set_sort(&String::from(key));
    }

    pub fn search(&self, query: &QString) {
        phone_files::set_query(String::from(query));
    }

    pub fn reveal_hidden(&self, show: bool) {
        phone_files::set_show_hidden(show);
    }

    pub fn open_file(&self, path: &QString) {
        phone_files::open_file(String::from(path));
    }

    pub fn save_items(&self, paths: &QStringList, folder_url: &QString) {
        let folder = String::from(folder_url);
        let folder = if folder.trim().is_empty() { None } else { local_path(&folder) };
        phone_files::save_items(strings(paths), folder);
    }

    pub fn upload(&self, urls: &QStringList) {
        phone_files::upload(strings(urls).iter().filter_map(|u| local_path(u.as_str())).collect());
    }

    pub fn rename(&self, path: &QString, name: &QString) -> QString {
        QString::from(&phone_files::rename(String::from(path), String::from(name)))
    }

    pub fn new_folder_name(&self) -> QString {
        QString::from(&phone_files::new_folder_name())
    }

    pub fn new_folder(&self, name: &QString) -> QString {
        QString::from(&phone_files::new_folder(String::from(name)))
    }

    pub fn delete_items(&self, paths: &QStringList, for_good: bool) {
        phone_files::delete_items(strings(paths), for_good);
    }

    pub fn move_items(&self, paths: &QStringList) {
        phone_files::move_items(strings(paths));
    }

    pub fn delete_untrashable(&self) {
        phone_files::delete_untrashable();
    }

    pub fn keep_untrashable(&self) {
        phone_files::keep_untrashable();
    }

    pub fn stop(&self) {
        phone_files::stop();
    }

    pub fn thumb_for(&self, path: &QString) -> QString {
        QString::from(&phone_files::thumb_for(&String::from(path)))
    }

    pub fn need_thumb(&self, path: &QString) -> QString {
        QString::from(&phone_files::need_thumb(String::from(path)))
    }

    pub fn drop_thumb(&self, path: &QString) {
        phone_files::drop_thumb(&String::from(path));
    }

    pub fn prepare_drag(&self, paths: &QStringList) {
        phone_files::prepare_drag(strings(paths));
    }

    pub fn start_drag(&self, paths: &QStringList) -> bool {
        let Some(copies) = phone_files::drag_copies(&strings(paths)) else { return false };
        let copies: Vec<String> = copies.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        // The drag runs its own event loop until the drop: the list's
        // refreshes wait for it to end.
        phone_files::set_dragging(true);
        let dropped = crate::bridge::native::ffi::start_external_drag_files(&copies);
        phone_files::set_dragging(false);
        dropped
    }
}
