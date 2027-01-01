// SPDX-License-Identifier: MPL-2.0
//! The phone actions end to end: a real phone node and PC node in one
//! process, paired, with the gateway on the PC and a fake host that approves.
//! Photos, phone storage and quick settings go over the real protocol.

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use nectarlink_actions::{
    Access, ActionHost, Caller, Code, ConfirmRequest, Decision, Gateway, Grant, Scope, Store, Switches,
    deck::DeckTile, host::BoxFuture,
};
use nectarlink_core::{
    DeckAction, DeviceId, DeviceInfo, DeviceKind, FolderStorage, LinkState, MediaPlayer, Node, NodeConfig,
    NodeEvent, Notification, PhoneToggleValue, PhoneToggles, PhotoAlbum, PhotoItem, PhotoThumb,
    PlainKeyProtector, Platform, StorageEntry, StorageError, StorageReadFile, StorageWriteDone,
};
use serde_json::{Value, json};
use tempfile::TempDir;

/// A phone with two photos and a folder of files.
#[derive(Debug)]
struct Phone {
    storage: FolderStorage,
    set: Mutex<Vec<(String, PhoneToggleValue)>>,
    deleted: Mutex<Vec<String>>,
}

impl Platform for Phone {
    fn photo_albums(&self) -> Result<Vec<PhotoAlbum>, String> {
        Ok(vec![PhotoAlbum { id: "cam".into(), name: "Camera".into(), count: 2, cover: None }])
    }
    fn photo_list(
        &self,
        _album: Option<&str>,
        _before: Option<(i64, &str)>,
        _limit: u32,
    ) -> Result<Vec<PhotoItem>, String> {
        let item = |id: &str, date| PhotoItem {
            id: id.into(),
            name: format!("{id}.jpg"),
            date,
            size: 1000,
            width: 4,
            height: 3,
            duration: None,
            album: Some("cam".into()),
            edited: None,
            live: false,
        };
        Ok(vec![item("p2", 2_000), item("p1", 1_000)])
    }
    fn photo_thumbs(&self, ids: &[String]) -> Result<Vec<PhotoThumb>, String> {
        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0, 1, 0, 1, 1, 1, 0x11, 0, 0xFF, 0xD9];
        Ok(ids.iter().map(|id| PhotoThumb { id: id.clone(), data: jpeg.clone() }).collect())
    }
    fn photo_delete(&self, ids: &[String]) -> Result<u32, String> {
        self.deleted.lock().unwrap().extend(ids.iter().cloned());
        Ok(ids.len() as u32)
    }
    fn set_phone_toggle(&self, id: &str, value: &PhoneToggleValue) -> Result<(), String> {
        self.set.lock().unwrap().push((id.to_owned(), value.clone()));
        Ok(())
    }
    fn storage_list(&self, path: &str) -> Result<Vec<StorageEntry>, StorageError> {
        self.storage.list(path)
    }
    fn storage_open_read(&self, path: &str) -> Result<StorageReadFile, StorageError> {
        self.storage.open_read(path)
    }
    fn storage_write(
        &self,
        path: &str,
        staged: &std::path::Path,
        modified: Option<i64>,
    ) -> Result<StorageWriteDone, StorageError> {
        self.storage.write(path, staged, modified)
    }
    fn storage_mkdir(&self, path: &str) -> Result<(), StorageError> {
        self.storage.mkdir(path)
    }
    fn storage_rename(&self, from: &str, to: &str, replace: bool) -> Result<(), StorageError> {
        self.storage.rename(from, to, replace)
    }
    fn storage_delete(&self, path: &str, confirmed: bool) -> Result<(), StorageError> {
        self.storage.delete(path, confirmed)
    }
}

/// Approves everything, saves into a temp folder and has one Deck tile,
/// which runs a command.
#[derive(Debug)]
struct Host {
    save: PathBuf,
    asked: Mutex<Vec<ConfirmRequest>>,
    pressed: Mutex<Vec<String>>,
    transfers: Mutex<Vec<Value>>,
    notes: Mutex<Vec<(DeviceId, Notification)>>,
    history: Mutex<Vec<(DeviceId, Notification)>>,
    hidden_apps: Mutex<BTreeSet<String>>,
    hidden_keys: Mutex<BTreeSet<(DeviceId, String)>>,
    confirm_delay: Mutex<Duration>,
    answer: Mutex<Decision>,
}

impl Host {
    fn new(save: PathBuf) -> Host {
        Host {
            save,
            asked: Mutex::new(Vec::new()),
            pressed: Mutex::new(Vec::new()),
            transfers: Mutex::new(Vec::new()),
            notes: Mutex::new(Vec::new()),
            history: Mutex::new(Vec::new()),
            hidden_apps: Mutex::new(BTreeSet::new()),
            hidden_keys: Mutex::new(BTreeSet::new()),
            confirm_delay: Mutex::new(Duration::ZERO),
            // "Always allow" where it's offered, to show when it isn't kept.
            answer: Mutex::new(Decision::AllowAlways),
        }
    }
}

impl ActionHost for Host {
    fn api_on(&self) -> bool {
        true
    }
    fn confirm(&self, request: ConfirmRequest, _expires_s: u64) -> BoxFuture<Decision> {
        self.asked.lock().unwrap().push(request);
        let delay = *self.confirm_delay.lock().unwrap();
        let answer = *self.answer.lock().unwrap();
        Box::pin(async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            answer
        })
    }
    fn notifications(&self) -> Vec<(DeviceId, Notification)> {
        self.notes.lock().unwrap().clone()
    }
    fn notification_history(&self) -> Vec<(DeviceId, Notification)> {
        self.history.lock().unwrap().clone()
    }
    fn is_app_hidden(&self, app: &str) -> bool {
        self.hidden_apps.lock().unwrap().contains(app)
    }
    fn is_notification_hidden(&self, device: DeviceId, key: &str) -> bool {
        self.hidden_keys.lock().unwrap().contains(&(device, key.to_owned()))
    }
    fn media_players(&self) -> Vec<(Option<DeviceId>, MediaPlayer)> {
        Vec::new()
    }
    fn pc_clipboard_read(&self) -> Result<String, String> {
        Ok(String::new())
    }
    fn pc_clipboard_write(&self, _text: &str) -> Result<(), String> {
        Ok(())
    }
    fn pc_lock(&self) -> Result<(), String> {
        Ok(())
    }
    fn transfers(&self) -> Vec<Value> {
        self.transfers.lock().unwrap().clone()
    }
    fn calls(&self) -> Vec<(DeviceId, Value)> {
        Vec::new()
    }
    fn save_dir(&self) -> Option<PathBuf> {
        Some(self.save.clone())
    }
    fn deck_tile(&self, tile: &str) -> Option<DeckTile> {
        (tile == "backup").then(|| DeckTile {
            label: "Back up".into(),
            action: DeckAction::RunCommand { command: "backup.bat".into() },
        })
    }
    fn deck_run(&self, tile: &str) -> Result<(), String> {
        self.pressed.lock().unwrap().push(tile.to_owned());
        Ok(())
    }
}

fn config(dir: &TempDir, name: &str, kind: DeviceKind) -> NodeConfig {
    nectarlink_core::stay_on_loopback();
    let mut cfg = NodeConfig::new(
        dir.path().to_path_buf(),
        DeviceInfo {
            name: name.into(),
            kind,
            os: if kind == DeviceKind::Phone { "android" } else { "windows" }.into(),
            os_ver: "14".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        },
        "0.1.0-agents",
    );
    cfg.lan_discovery = false;
    cfg.away_mode = false;
    cfg.localsend_port = 0;
    cfg.key_protector = Some(Arc::new(PlainKeyProtector));
    cfg
}

async fn online(events: &mut tokio::sync::broadcast::Receiver<NodeEvent>, target: DeviceId) {
    loop {
        match events.recv().await {
            Ok(NodeEvent::LinkChanged { device, link: LinkState::Online { .. } }) if device == target => {
                return;
            }
            Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
            Err(e) => panic!("events closed: {e}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn photos_storage_and_quick_settings_through_the_gateway() {
    let (phone_dir, pc_dir, files, save) =
        (TempDir::new().unwrap(), TempDir::new().unwrap(), TempDir::new().unwrap(), TempDir::new().unwrap());
    std::fs::create_dir_all(files.path().join("Download")).unwrap();
    std::fs::write(files.path().join("Download").join("notes.txt"), "Buy oats. Your code is 482913.")
        .unwrap();
    std::fs::write(files.path().join("Download").join("cat.png"), [0x89, b'P', b'N', b'G']).unwrap();
    let platform = Arc::new(Phone {
        storage: FolderStorage::new(files.path().to_path_buf())
            .with_trash_dir(phone_dir.path().join("trash")),
        set: Mutex::new(Vec::new()),
        deleted: Mutex::new(Vec::new()),
    });
    let mut phone_cfg = config(&phone_dir, "Test Phone", DeviceKind::Phone);
    phone_cfg.capabilities.push(nectarlink_core::STORAGE_READ.into());
    phone_cfg.capabilities.push(nectarlink_core::STORAGE_WRITE.into());
    phone_cfg.capabilities.push(nectarlink_core::PHOTOS_READ.into());
    for t in [nectarlink_core::TOGGLES_READ, nectarlink_core::TOGGLES_DND, nectarlink_core::TOGGLES_RINGER] {
        phone_cfg.capabilities.push(t.into());
    }
    let phone = Node::start(phone_cfg, platform.clone()).await.unwrap();
    let mut pc_cfg = config(&pc_dir, "Test PC", DeviceKind::Desktop);
    pc_cfg.capabilities.push(nectarlink_core::TOGGLES_SHOW.into());
    let pc = Node::start(pc_cfg, Arc::new(nectarlink_core::NoopPlatform)).await.unwrap();
    let (mut phone_events, mut pc_events) = (phone.events(), pc.events());
    let uri = pc.pairing_start_qr().await.unwrap();
    phone.pairing_join(&uri.to_uri()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(online(&mut phone_events, pc.device_id()), online(&mut pc_events, phone.device_id()));
    })
    .await
    .expect("paired and connected");
    // Phone storage is off for a PC until the user turns it on, on both sides.
    pc.set_device_toggle(phone.device_id(), "storage", true).unwrap();
    phone.set_device_toggle(pc.device_id(), "storage", true).unwrap();
    phone
        .toggles_changed(PhoneToggles {
            dnd: false,
            ringer: "ring".into(),
            flashlight: Some(false),
            volume: 40,
            brightness: 60,
            wifi: true,
            bluetooth: false,
            location: None,
            ring_volume: None,
            notification_volume: None,
            alarm_volume: None,
            auto_brightness: None,
        })
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        while pc.phone_toggles(phone.device_id()).is_none() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the PC got the phone's quick settings");

    let store = Arc::new(Store::in_memory().unwrap());
    let grants: BTreeSet<Grant> =
        [Scope::Devices, Scope::Files, Scope::Photos, Scope::Storage, Scope::PhoneSettings]
            .into_iter()
            .map(|s| Grant::new(s, Access::Write))
            .collect();
    let (_client, token) = store.create_client("e2e", "E2E", "cli", &grants).unwrap();
    let host = Arc::new(Host::new(save.path().to_path_buf()));
    let gw = Gateway::new(host.clone(), store);
    gw.set_switches(Switches { enabled: true, read_only: false });
    gw.set_node(Some(Arc::new(pc.clone())));
    let caller = Caller { token, channel: "cli".into() };
    let call = |action: &'static str, args: Value| {
        let (gw, caller) = (&gw, &caller);
        async move { gw.invoke(caller, action, args).await }
    };

    // Photos.
    let albums = call("photos.albums", json!({})).await.unwrap();
    assert_eq!(albums["albums"][0]["name"], "Camera");
    let list = call("photos.list", json!({ "limit": 10 })).await.unwrap();
    assert_eq!(list["items"][0]["id"], "p2");
    let thumbs = call("photos.thumbnails", json!({ "ids": ["p1", "p2"] })).await.unwrap();
    assert_eq!(thumbs["_images"].as_array().unwrap().len(), 2);
    assert_eq!(thumbs["_images"][0]["mime"], "image/jpeg");
    assert_eq!(thumbs["_images"][0]["data"], "/9j/wAALCAABAAEBAREA/9k=");
    let gone = call("photos.delete", json!({ "ids": ["p1"] })).await.unwrap();
    assert_eq!(gone["moved_to_trash"], 1);
    let asked = host.asked.lock().unwrap().last().cloned().unwrap();
    assert_eq!(asked.photos, Some((phone.device_id(), vec!["p1".to_owned()])), "the window can show it");
    assert_eq!(*platform.deleted.lock().unwrap(), ["p1"]);

    // Phone storage.
    let listed = call("storage.list", json!({ "path": "Download" })).await.unwrap();
    let names: Vec<_> = listed["entries"].as_array().unwrap().iter().map(|e| e["name"].clone()).collect();
    assert!(names.contains(&json!("notes.txt")) && names.contains(&json!("cat.png")), "{names:?}");
    let text = call("storage.read", json!({ "path": "Download/notes.txt" })).await.unwrap();
    let body = text["text"].as_str().unwrap();
    assert!(body.starts_with("Buy oats.") && !body.contains("482913"), "{body}");
    let picture = call("storage.read", json!({ "path": "Download/cat.png" })).await.unwrap();
    assert_eq!(picture["_images"][0]["mime"], "image/png");
    let saved = call("storage.save", json!({ "path": "Download/notes.txt" })).await.unwrap();
    let expected_body = "Buy oats. Your code is 482913.";
    let transfer_id = saved["transfer_id"].as_str().unwrap().to_owned();
    assert!(!transfer_id.is_empty());
    assert_eq!(saved["name"], "notes.txt");
    assert_eq!(saved["size"], expected_body.len());
    let done = wait_transfer(&gw, &caller, &transfer_id, "done").await;
    assert_eq!(done["names"], json!(["notes.txt"]));
    assert_eq!(done["bytes_total"], expected_body.len());
    assert_eq!(done["bytes_done"], expected_body.len());
    let saved_path = PathBuf::from(done["saved"][0].as_str().unwrap());
    assert_eq!(std::fs::read_to_string(&saved_path).unwrap(), expected_body);
    assert!(saved_path.starts_with(save.path()));
    #[cfg(windows)]
    {
        let mut stream = saved_path.clone().into_os_string();
        stream.push(":Zone.Identifier");
        assert!(std::fs::read_to_string(stream).unwrap().contains("ZoneId=3"), "marked as from elsewhere");
    }
    let again = call("storage.save", json!({ "path": "Download/notes.txt" })).await.unwrap();
    let again_id = again["transfer_id"].as_str().unwrap().to_owned();
    assert_ne!(again_id, transfer_id);
    let again_done = wait_transfer(&gw, &caller, &again_id, "done").await;
    assert_ne!(again_done["saved"][0], done["saved"][0], "a second copy gets its own name");
    let left: Vec<_> = std::fs::read_dir(save.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".nectarlink-part"))
        .collect();
    assert!(left.is_empty(), "no part files left: {left:?}");
    call("storage.mkdir", json!({ "path": "Download/Agent" })).await.unwrap();
    let upload = call(
        "storage.upload",
        json!({ "source": saved_path.to_string_lossy(), "path": "Download/Agent/copy.txt" }),
    )
    .await
    .unwrap();
    wait_transfer(&gw, &caller, upload["transfer_id"].as_str().unwrap(), "done").await;
    assert!(files.path().join("Download").join("Agent").join("copy.txt").is_file());
    call("storage.rename", json!({ "from": "Download/Agent/copy.txt", "to": "Download/Agent/moved.txt" }))
        .await
        .unwrap();
    assert!(files.path().join("Download").join("Agent").join("moved.txt").is_file());
    call("storage.delete", json!({ "path": "Download/Agent" })).await.unwrap();
    assert!(!files.path().join("Download").join("Agent").exists());
    let escape = call("storage.list", json!({ "path": "../.." })).await.unwrap_err();
    assert_eq!(escape.code, Code::InvalidArguments);

    // Quick settings.
    let settings = call("phone.settings", json!({})).await.unwrap();
    assert_eq!(settings["volume"], 40);
    call("phone.settings_set", json!({ "setting": "dnd", "on": true })).await.unwrap();
    call("phone.settings_set", json!({ "setting": "ringer", "mode": "vibrate" })).await.unwrap();
    let bad = call("phone.settings_set", json!({ "setting": "volume" })).await.unwrap_err();
    assert_eq!(bad.code, Code::InvalidArguments);
    let set = platform.set.lock().unwrap().clone();
    assert_eq!(set[0], ("dnd".into(), PhoneToggleValue::Bool(true)));
    assert_eq!(set[1], ("ringer".into(), PhoneToggleValue::Mode("vibrate".into())));

    // With the device's own storage permission off, the gateway says no first.
    pc.set_device_toggle(phone.device_id(), "storage", false).unwrap();
    let off = call("storage.list", json!({ "path": "" })).await.unwrap_err();
    assert_eq!(off.code, Code::Denied);
    // It says which switch, as the app calls it.
    let (switch, page) = Scope::Storage.device_switch().unwrap();
    assert!(switch.starts_with("Show the phone in "), "{switch}");
    assert!(off.message.contains(switch), "{}", off.message);
    let what_to_do = off.user_action.unwrap();
    assert!(
        what_to_do.contains(switch) && what_to_do.contains(&format!("Settings > {page}")),
        "{what_to_do}"
    );

    pc.shutdown().await;
    phone.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn chat_actions_and_notification_writes_respect_hidden_apps_and_toggle() {
    use nectarlink_protocol::messages::{
        NotificationAction, NotificationChatMessage, NotificationConversation,
    };

    let (phone_dir, pc_dir) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let phone = Node::start(
        config(&phone_dir, "Test Phone", DeviceKind::Phone),
        Arc::new(nectarlink_core::NoopPlatform),
    )
    .await
    .unwrap();
    let pc =
        Node::start(config(&pc_dir, "Test PC", DeviceKind::Desktop), Arc::new(nectarlink_core::NoopPlatform))
            .await
            .unwrap();
    let (mut phone_events, mut pc_events) = (phone.events(), pc.events());
    let uri = pc.pairing_start_qr().await.unwrap();
    phone.pairing_join(&uri.to_uri()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(online(&mut phone_events, pc.device_id()), online(&mut pc_events, phone.device_id()));
    })
    .await
    .expect("paired and connected");

    let chat_note = |key: &str, app: &str, title: &str, text: &str| Notification {
        key: key.into(),
        app: app.into(),
        app_name: app.into(),
        title: Some(title.into()),
        text: Some(text.into()),
        sub: None,
        when: 1_700_000_000_000,
        actions: vec![NotificationAction { id: "reply".into(), title: "Reply".into(), reply: true }],
        silent: false,
        ongoing: false,
        sounded: false,
        lock_screen: Default::default(),
        icon: None,
        image: None,
        live: None,
        conversation: Some(NotificationConversation {
            v: 1,
            id: None,
            unnamed: false,
            title: title.into(),
            group: false,
            avatar: None,
            messages: vec![NotificationChatMessage {
                sender: Some(title.into()),
                text: text.into(),
                time: 1_700_000_000_000,
                self_sent: false,
                avatar: None,
            }],
        }),
    };
    phone.notification_posted(chat_note("k-show", "com.visible", "Alice", "hello")).await;
    phone.notification_posted(chat_note("k-hidden", "com.hidden", "Bob", "secret")).await;

    tokio::time::timeout(Duration::from_secs(10), async {
        while pc.chat_threads(phone.device_id()).len() < 2 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("both chat threads stored on PC");

    let host = Arc::new(Host::new(pc_dir.path().to_path_buf()));
    host.hidden_apps.lock().unwrap().insert("com.hidden".into());
    host.hidden_keys.lock().unwrap().insert((phone.device_id(), "k-hidden".into()));

    let store = Arc::new(Store::in_memory().unwrap());
    let grants: BTreeSet<Grant> =
        [Grant::new(Scope::Messages, Access::Write), Grant::new(Scope::Notifications, Access::Write)]
            .into_iter()
            .collect();
    let (_client, token) = store.create_client("e2e", "E2E", "cli", &grants).unwrap();
    let gw = Gateway::new(host.clone(), store);
    gw.set_switches(Switches { enabled: true, read_only: false });
    gw.set_node(Some(Arc::new(pc.clone())));
    let caller = Caller { token, channel: "cli".into() };

    let listed = gw.invoke(&caller, "chat.threads", json!({})).await.unwrap();
    let threads = listed["threads"].as_array().unwrap();
    assert_eq!(threads.len(), 1);
    let thread = threads[0]["id"].as_str().unwrap().to_owned();
    assert!(!thread.to_lowercase().contains("alice"), "the title is only in `title`: {thread}");
    assert_eq!(threads[0]["title"], "Alice");

    // By the ID just given, and by one an agent kept from before.
    for id in [thread.as_str(), "chat:com.visible:alice"] {
        let msgs = gw.invoke(&caller, "chat.messages", json!({ "thread": id })).await.unwrap();
        assert_eq!(msgs["messages"].as_array().unwrap().len(), 1, "{id}");
    }
    let unknown = format!("chat-{}", "0".repeat(32));
    assert_eq!(
        gw.invoke(&caller, "chat.messages", json!({ "thread": unknown })).await.unwrap_err().code,
        Code::NotFound
    );

    let hidden_msgs =
        gw.invoke(&caller, "chat.messages", json!({ "thread": "chat:com.hidden:bob" })).await.unwrap_err();
    assert_eq!(hidden_msgs.code, Code::NotFound);

    let hidden_reply = gw
        .invoke(&caller, "chat.reply", json!({ "thread": "chat:com.hidden:bob", "text": "hi" }))
        .await
        .unwrap_err();
    assert_eq!(hidden_reply.code, Code::NotFound);

    let hidden_dismiss =
        gw.invoke(&caller, "notification.dismiss", json!({ "key": "k-hidden" })).await.unwrap_err();
    assert_eq!(hidden_dismiss.code, Code::NotFound);

    let hidden_action = gw
        .invoke(&caller, "notification.action", json!({ "key": "k-hidden", "action": "reply" }))
        .await
        .unwrap_err();
    assert_eq!(hidden_action.code, Code::NotFound);

    let hidden_note_reply = gw
        .invoke(&caller, "notification.reply", json!({ "key": "k-hidden", "action": "reply", "text": "hi" }))
        .await
        .unwrap_err();
    assert_eq!(hidden_note_reply.code, Code::NotFound);

    // The window says who gets it and through what first, then exactly the
    // text that goes out, whatever an agent puts in it.
    host.notes
        .lock()
        .unwrap()
        .push((phone.device_id(), chat_note("k-show", "com.visible", "Alice\n\n\u{202E}", "hello")));
    let sneaky = format!("{}ok\u{E0041}\u{202E} 👩\u{200D}👧", "\n".repeat(20));
    let sent = format!("{}ok 👩\u{200D}👧", "\n".repeat(20));
    // What the phone makes of it doesn't matter here.
    let listed = gw.invoke(&caller, "notifications.list", json!({})).await.unwrap();
    let key = listed["notifications"][0]["key"].as_str().unwrap().to_owned();
    assert_ne!(key, "k-show");
    let _ = gw.invoke(&caller, "chat.reply", json!({ "thread": thread, "text": sneaky })).await;
    let _ = gw
        .invoke(&caller, "notification.reply", json!({ "key": key, "action": "reply", "text": sneaky }))
        .await;
    let lines = |lines: &[(&str, &str)]| -> Vec<(String, String)> {
        lines.iter().map(|(label, value)| ((*label).to_owned(), (*value).to_owned())).collect()
    };
    {
        let mut asked = host.asked.lock().unwrap();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0].target, lines(&[("to", "Alice"), ("app", "com.visible")]));
        assert_eq!(asked[0].details, lines(&[("message", &sent)]));
        assert_eq!(
            asked[1].target,
            lines(&[("notification", "Alice"), ("app", "com.visible"), ("button", "Reply")])
        );
        assert_eq!(asked[1].details, lines(&[("message", &sent), ("text", "hello")]));
        asked.clear();
    }
    // The key and the ID an agent kept from before still name the same ones.
    let _ =
        gw.invoke(&caller, "chat.reply", json!({ "thread": "chat:com.visible:alice", "text": "hi" })).await;
    let _ = gw
        .invoke(&caller, "notification.reply", json!({ "key": "k-show", "action": "reply", "text": "hi" }))
        .await;
    {
        let mut asked = host.asked.lock().unwrap();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0].target, lines(&[("to", "Alice"), ("app", "com.visible")]));
        asked.clear();
    }
    // A button that isn't there, and a notification that's gone, aren't asked about.
    for args in [json!({ "key": "k-show", "action": "nope" }), json!({ "key": "k-gone", "action": "reply" })]
    {
        assert_eq!(gw.invoke(&caller, "notification.action", args).await.unwrap_err().code, Code::NotFound);
    }

    // Turning off the device's notifications toggle also gates chat.* actions.
    pc.set_device_toggle(phone.device_id(), "notifications", false).unwrap();
    assert_eq!(gw.invoke(&caller, "chat.threads", json!({})).await.unwrap_err().code, Code::Denied);
    assert_eq!(
        gw.invoke(&caller, "chat.messages", json!({ "thread": "chat:com.visible:alice" }))
            .await
            .unwrap_err()
            .code,
        Code::Denied
    );
    assert_eq!(
        gw.invoke(&caller, "chat.reply", json!({ "thread": "chat:com.visible:alice", "text": "hi" }))
            .await
            .unwrap_err()
            .code,
        Code::Denied
    );
    assert!(
        host.asked.lock().unwrap().is_empty(),
        "rejected hidden/denied writes must fail before prompting for confirmation"
    );

    pc.shutdown().await;
    phone.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_command_tile_always_asks_and_follows_the_commands_switch() {
    let (phone_dir, pc_dir) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let phone = Node::start(
        config(&phone_dir, "Test Phone", DeviceKind::Phone),
        Arc::new(nectarlink_core::NoopPlatform),
    )
    .await
    .unwrap();
    let pc =
        Node::start(config(&pc_dir, "Test PC", DeviceKind::Desktop), Arc::new(nectarlink_core::NoopPlatform))
            .await
            .unwrap();
    let (mut phone_events, mut pc_events) = (phone.events(), pc.events());
    let uri = pc.pairing_start_qr().await.unwrap();
    phone.pairing_join(&uri.to_uri()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(online(&mut phone_events, pc.device_id()), online(&mut pc_events, phone.device_id()));
    })
    .await
    .expect("paired and connected");

    let store = Arc::new(Store::in_memory().unwrap());
    let grants: BTreeSet<Grant> = [Grant::new(Scope::Deck, Access::Write)].into_iter().collect();
    let (client, token) = store.create_client("e2e", "E2E", "cli", &grants).unwrap();
    let host = Arc::new(Host::new(pc_dir.path().to_path_buf()));
    let gw = Gateway::new(host.clone(), store.clone());
    gw.set_switches(Switches { enabled: true, read_only: false });
    gw.set_node(Some(Arc::new(pc.clone())));
    let caller = Caller { token, channel: "cli".into() };
    let press = || {
        let (gw, caller) = (&gw, &caller);
        async move { gw.invoke(caller, "deck.run", json!({ "tile": "backup" })).await }
    };

    // Deck commands are off for every device until the user turns them on,
    // as for a phone pressing the tile.
    let off = press().await.unwrap_err();
    assert_eq!(off.code, Code::Denied);
    assert!(host.asked.lock().unwrap().is_empty(), "refused before asking");

    pc.set_device_toggle(phone.device_id(), nectarlink_core::DECK_COMMANDS_TOGGLE, true).unwrap();
    press().await.unwrap();
    press().await.unwrap();
    {
        let asked = host.asked.lock().unwrap();
        assert_eq!(asked.len(), 2, "asked every time, though the user chose \"Always allow\"");
        assert!(asked.iter().all(|r| !r.can_remember));
        assert_eq!(
            asked[0].details,
            [
                ("Tile".to_owned(), "Back up".to_owned()),
                ("Does".to_owned(), "Runs a command".to_owned()),
                ("Command".to_owned(), "backup.bat".to_owned()),
            ]
        );
    }
    assert_eq!(*host.pressed.lock().unwrap(), ["backup", "backup"]);

    // An agent that may use no device with the switch on may not.
    let mut limited = store.client(&client.id).unwrap().unwrap();
    limited.devices = Some(BTreeSet::new());
    store.update_client(&limited).unwrap();
    assert_eq!(press().await.unwrap_err().code, Code::Denied);
    assert_eq!(host.pressed.lock().unwrap().len(), 2);

    pc.shutdown().await;
    phone.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_go_unasked_only_from_folders_the_user_chose() {
    let (phone_dir, pc_dir, sources) =
        (TempDir::new().unwrap(), TempDir::new().unwrap(), TempDir::new().unwrap());
    let phone = Node::start(
        config(&phone_dir, "Test Phone", DeviceKind::Phone),
        Arc::new(nectarlink_core::NoopPlatform),
    )
    .await
    .unwrap();
    let pc =
        Node::start(config(&pc_dir, "Test PC", DeviceKind::Desktop), Arc::new(nectarlink_core::NoopPlatform))
            .await
            .unwrap();
    let (mut phone_events, mut pc_events) = (phone.events(), pc.events());
    let uri = pc.pairing_start_qr().await.unwrap();
    phone.pairing_join(&uri.to_uri()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(online(&mut phone_events, pc.device_id()), online(&mut pc_events, phone.device_id()));
    })
    .await
    .expect("paired and connected");
    pc.set_device_toggle(phone.device_id(), "files", true).unwrap();

    let file = |folder: &str, name: &str| {
        let folder = sources.path().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(name), "x").unwrap();
        folder.join(name).to_string_lossy().into_owned()
    };
    let (report, notes) = (file("Reports", "report.pdf"), file("Reports", "notes.txt"));
    let (plan, draft) = (file("Work", "plan.txt"), file("Work", "draft.txt"));

    let store = Arc::new(Store::in_memory().unwrap());
    let grants: BTreeSet<Grant> = [Grant::new(Scope::Files, Access::Write)].into_iter().collect();
    let (client, token) = store.create_client("e2e", "E2E", "cli", &grants).unwrap();
    // However it was always allowed: that isn't about folders.
    store.change_client(&client.id, |c| c.remembered.extend(["files.send".to_owned()])).unwrap();
    let host = Arc::new(Host::new(pc_dir.path().to_path_buf()));
    let gw = Gateway::new(host.clone(), store.clone());
    gw.set_switches(Switches { enabled: true, read_only: false });
    gw.set_node(Some(Arc::new(pc.clone())));
    let caller = Caller { token, channel: "cli".into() };
    let send = |paths: &[&str]| {
        let (gw, caller, args) = (&gw, &caller, json!({ "paths": paths }));
        async move { gw.invoke(caller, "files.send", args).await }
    };
    let asked = || host.asked.lock().unwrap().len();

    // Sent once: the next one from there is asked about again.
    *host.answer.lock().unwrap() = Decision::Allow;
    send(&[&report]).await.unwrap();
    send(&[&notes]).await.unwrap();
    assert_eq!(asked(), 2);
    {
        let request = host.asked.lock().unwrap()[0].clone();
        assert!(request.outside && request.can_remember);
        assert_eq!(request.client, "E2E");
        let folder = sources.path().join("Reports").canonicalize().unwrap();
        let folder = nectarlink_actions::folders::shown(&folder);
        assert_eq!(
            request.target,
            [("file".to_owned(), "report.pdf".to_owned()), ("folder".to_owned(), folder)]
        );
    }
    assert!(store.send_folders().unwrap().is_empty());

    // Always from this folder: that one, and no other.
    *host.answer.lock().unwrap() = Decision::AllowAlways;
    send(&[&report]).await.unwrap();
    assert_eq!(store.send_folders().unwrap().len(), 1);
    send(&[&notes]).await.unwrap();
    assert_eq!(asked(), 3, "in the folder now");

    // The same file twice, or beside the folder it's in, is sent once.
    assert_eq!(send(&[&notes, &notes]).await.unwrap()["files"], 1);
    let reports = sources.path().join("Reports").to_string_lossy().into_owned();
    assert_eq!(send(&[&notes, &reports]).await.unwrap()["files"], 2);
    assert_eq!(asked(), 3);

    // From two folders there's nothing to allow for good, whatever the answer.
    send(&[&notes, &plan]).await.unwrap();
    assert!(!host.asked.lock().unwrap()[3].can_remember);
    assert_eq!(store.send_folders().unwrap().len(), 1);

    // A no says why it was asked.
    *host.answer.lock().unwrap() = Decision::Deny;
    let no = send(&[&draft]).await.unwrap_err();
    assert_eq!(no.code, Code::ConfirmDenied);
    assert!(no.message.contains("isn't in a folder agents may send from"), "{}", no.message);

    // Taken off the list, it's asked about again.
    let folder = store.send_folders().unwrap().remove(0);
    assert!(store.remove_send_folder(&folder).unwrap());
    assert_eq!(send(&[&report]).await.unwrap_err().code, Code::ConfirmDenied);
    assert_eq!(asked(), 6);

    // What holds keys is refused, chosen folder or not.
    nectarlink_actions::folders::add(&store, &folder).unwrap();
    let key = file("Reports", "server.pem");
    assert_eq!(send(&[&key]).await.unwrap_err().code, Code::Denied);
    assert_eq!(asked(), 6);

    // The local automation API is held to the same folders and has its own row in the log.
    let device = phone.device_id().to_string();
    let api = |action: &'static str, more: Value| {
        let (gw, mut args) = (&gw, more);
        args["device"] = json!(device);
        async move { gw.api(action, args).await.map(|permit| (permit.files.clone(), permit.done(true))) }
    };
    let (files, ()) = api("files.send", json!({ "paths": [report] })).await.unwrap();
    assert_eq!(files, [PathBuf::from(&report).canonicalize().unwrap()]);
    assert_eq!(asked(), 6, "from a chosen folder");
    assert_eq!(api("files.send", json!({ "paths": [key] })).await.unwrap_err().code, Code::Denied);
    assert_eq!(api("files.send", json!({ "paths": [draft] })).await.unwrap_err().code, Code::ConfirmDenied);
    *host.answer.lock().unwrap() = Decision::AllowAlways;
    api("files.send", json!({ "paths": [draft] })).await.unwrap();
    api("files.send", json!({ "paths": [plan] })).await.unwrap();
    assert_eq!(asked(), 8, "its folder is chosen now");
    {
        let request = host.asked.lock().unwrap()[7].clone();
        assert!(request.api && request.outside && request.can_remember);
    }
    // A link can be allowed for good here, a text never.
    for _ in 0..2 {
        api("link.open", json!({ "url": "https://example.org" })).await.unwrap();
        api("sms.send", json!({ "to": ["+15550100"], "body": "hi\u{E0041}" })).await.unwrap();
    }
    assert_eq!(asked(), 11);
    assert_eq!(host.asked.lock().unwrap()[10].action, "sms.send");
    let rows = store.activity(Some(nectarlink_actions::store::API_CLIENT), 20).unwrap();
    assert_eq!((rows[0].action.as_str(), rows[0].channel.as_str()), ("sms.send", "api"));
    assert_eq!(rows.iter().filter(|row| row.decision == "confirm_denied").count(), 1);
    assert_eq!(rows.len(), 9);

    pc.shutdown().await;
    phone.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn devices_list_and_transfers_list_enforce_device_allowlist_and_files_toggle() {
    let (phone_dir, pc_dir) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let phone = Node::start(
        config(&phone_dir, "Test Phone", DeviceKind::Phone),
        Arc::new(nectarlink_core::NoopPlatform),
    )
    .await
    .unwrap();
    let pc =
        Node::start(config(&pc_dir, "Test PC", DeviceKind::Desktop), Arc::new(nectarlink_core::NoopPlatform))
            .await
            .unwrap();
    let (mut phone_events, mut pc_events) = (phone.events(), pc.events());
    let uri = pc.pairing_start_qr().await.unwrap();
    phone.pairing_join(&uri.to_uri()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(online(&mut phone_events, pc.device_id()), online(&mut pc_events, phone.device_id()));
    })
    .await
    .expect("paired and connected");

    let store = Arc::new(Store::in_memory().unwrap());
    let grants: BTreeSet<Grant> =
        [Grant::new(Scope::Devices, Access::Read), Grant::new(Scope::Files, Access::Read)]
            .into_iter()
            .collect();
    let (client, token) = store.create_client("e2e", "E2E", "cli", &grants).unwrap();
    let host = Arc::new(Host::new(pc_dir.path().to_path_buf()));
    let localsend_peer = DeviceId([9; 32]);
    *host.transfers.lock().unwrap() = vec![
        json!({ "id": "t-paired", "device": phone.device_id().to_string(), "names": ["photo.jpg"] }),
        json!({ "id": "t-localsend", "device": localsend_peer.to_string(), "names": ["drop.pdf"] }),
    ];
    let gw = Gateway::new(host, store.clone());
    gw.set_switches(Switches { enabled: true, read_only: false });
    gw.set_node(Some(Arc::new(pc.clone())));
    let caller = Caller { token, channel: "cli".into() };

    let devices_out = gw.invoke(&caller, "devices.list", json!({})).await.unwrap();
    assert_eq!(devices_out["devices"].as_array().unwrap().len(), 1);
    let transfers_out = gw.invoke(&caller, "transfers.list", json!({})).await.unwrap();
    assert_eq!(transfers_out["transfers"].as_array().unwrap().len(), 2);

    // Turning off `files` for the paired phone hides its transfers while keeping devices.list and LocalSend offers.
    pc.set_device_toggle(phone.device_id(), "files", false).unwrap();
    let devices_out = gw.invoke(&caller, "devices.list", json!({})).await.unwrap();
    assert_eq!(devices_out["devices"].as_array().unwrap().len(), 1);
    let transfers_out = gw.invoke(&caller, "transfers.list", json!({})).await.unwrap();
    let list = transfers_out["transfers"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"], "t-localsend");

    // Restricting `client.devices` hides disallowed paired phones and unpaired LocalSend transfers alike.
    pc.set_device_toggle(phone.device_id(), "files", true).unwrap();
    let mut limited = store.client(&client.id).unwrap().unwrap();
    limited.devices = Some([DeviceId([8; 32]).to_string()].into_iter().collect());
    store.update_client(&limited).unwrap();
    let devices_out = gw.invoke(&caller, "devices.list", json!({})).await.unwrap();
    assert!(devices_out["devices"].as_array().unwrap().is_empty());
    let transfers_out = gw.invoke(&caller, "transfers.list", json!({})).await.unwrap();
    assert!(transfers_out["transfers"].as_array().unwrap().is_empty());

    pc.shutdown().await;
    phone.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn transfer_control_and_transfer_accept_enforce_device_allowlist_and_files_toggle() {
    let (phone_dir, pc_dir) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let phone = Node::start(
        config(&phone_dir, "Test Phone", DeviceKind::Phone),
        Arc::new(nectarlink_core::NoopPlatform),
    )
    .await
    .unwrap();
    let pc =
        Node::start(config(&pc_dir, "Test PC", DeviceKind::Desktop), Arc::new(nectarlink_core::NoopPlatform))
            .await
            .unwrap();
    let (mut phone_events, mut pc_events) = (phone.events(), pc.events());
    let uri = pc.pairing_start_qr().await.unwrap();
    phone.pairing_join(&uri.to_uri()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(online(&mut phone_events, pc.device_id()), online(&mut pc_events, phone.device_id()));
    })
    .await
    .expect("paired and connected");

    let store = Arc::new(Store::in_memory().unwrap());
    let grants: BTreeSet<Grant> = [Grant::new(Scope::Files, Access::Write)].into_iter().collect();
    let (client, token) = store.create_client("e2e", "E2E", "cli", &grants).unwrap();
    let host = Arc::new(Host::new(pc_dir.path().to_path_buf()));
    let unpaired_peer = DeviceId([9; 32]);
    *host.transfers.lock().unwrap() = vec![
        json!({ "id": "t-paired", "device": phone.device_id().to_string(), "names": ["photo.jpg"] }),
        json!({ "id": "t-localsend", "device": unpaired_peer.to_string(), "names": ["drop.pdf"] }),
    ];
    let gw = Gateway::new(host, store.clone());
    gw.set_switches(Switches { enabled: true, read_only: false });
    gw.set_node(Some(Arc::new(pc.clone())));
    let caller = Caller { token, channel: "cli".into() };

    let missing =
        gw.invoke(&caller, "transfer.control", json!({ "id": "t-missing", "action": "cancel" })).await;
    assert_eq!(missing.unwrap_err().code, Code::NotFound);

    pc.set_device_toggle(phone.device_id(), "files", false).unwrap();
    let denied =
        gw.invoke(&caller, "transfer.control", json!({ "id": "t-paired", "action": "cancel" })).await;
    assert_eq!(denied.unwrap_err().code, Code::Denied);

    pc.set_device_toggle(phone.device_id(), "files", true).unwrap();
    gw.invoke(&caller, "transfer.control", json!({ "id": "t-paired", "action": "cancel" })).await.unwrap();

    let mut limited = store.client(&client.id).unwrap().unwrap();
    limited.devices = Some([phone.device_id().to_string()].into_iter().collect());
    store.update_client(&limited).unwrap();

    let other_ctrl =
        gw.invoke(&caller, "transfer.control", json!({ "id": "t-localsend", "action": "cancel" })).await;
    assert_eq!(other_ctrl.unwrap_err().code, Code::DeviceNotAllowed);

    let accept = gw.invoke(&caller, "transfer.accept", json!({ "id": "t-localsend" })).await;
    assert_eq!(accept.unwrap_err().code, Code::DeviceNotAllowed);

    pc.shutdown().await;
    phone.shutdown().await;
}

/// A PC whose clipboard takes whatever arrives.
struct PcClipboard;

impl Platform for PcClipboard {
    fn set_clipboard(&self, _text: &str) -> Result<(), String> {
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn clipboard_history_shows_only_clips_from_devices_the_agent_may_use() {
    let (phone_dir, pc_dir) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let phone = Node::start(
        config(&phone_dir, "Test Phone", DeviceKind::Phone),
        Arc::new(nectarlink_core::NoopPlatform),
    )
    .await
    .unwrap();
    let pc =
        Node::start(config(&pc_dir, "Test PC", DeviceKind::Desktop), Arc::new(PcClipboard)).await.unwrap();
    let (mut phone_events, mut pc_events) = (phone.events(), pc.events());
    let uri = pc.pairing_start_qr().await.unwrap();
    phone.pairing_join(&uri.to_uri()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(online(&mut phone_events, pc.device_id()), online(&mut pc_events, phone.device_id()));
    })
    .await
    .expect("paired and connected");
    phone.send_clipboard(pc.device_id(), "dinner at eight".into()).await.unwrap();
    assert_eq!(pc.clipboard_history(None)[0].device_id, Some(phone.device_id()));

    let store = Arc::new(Store::in_memory().unwrap());
    let grants: BTreeSet<Grant> = [Grant::new(Scope::Clipboard, Access::Read)].into_iter().collect();
    let (client, token) = store.create_client("e2e", "E2E", "cli", &grants).unwrap();
    let gw = Gateway::new(Arc::new(Host::new(pc_dir.path().to_path_buf())), store.clone());
    gw.set_switches(Switches { enabled: true, read_only: false });
    gw.set_node(Some(Arc::new(pc.clone())));
    let caller = Caller { token, channel: "cli".into() };
    let texts = || {
        let (gw, caller) = (&gw, &caller);
        async move {
            let out = gw.invoke(caller, "clipboard.history", json!({})).await.unwrap();
            out["entries"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["text"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(texts().await, ["dinner at eight"]);

    // The phone's clipboard switch off hides what it sent earlier.
    pc.set_device_toggle(phone.device_id(), "clipboard", false).unwrap();
    assert!(texts().await.is_empty());
    pc.set_device_toggle(phone.device_id(), "clipboard", true).unwrap();
    assert_eq!(texts().await, ["dinner at eight"]);

    // So does limiting the agent to another device.
    let mut limited = store.client(&client.id).unwrap().unwrap();
    limited.devices = Some([DeviceId([8; 32]).to_string()].into_iter().collect());
    store.update_client(&limited).unwrap();
    assert!(texts().await.is_empty());

    pc.shutdown().await;
    phone.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn clipboard_history_mutations_enforce_device_allowlist_and_clipboard_toggle() {
    let (phone_dir, pc_dir) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let phone = Node::start(config(&phone_dir, "Test Phone", DeviceKind::Phone), Arc::new(PcClipboard))
        .await
        .unwrap();
    let pc =
        Node::start(config(&pc_dir, "Test PC", DeviceKind::Desktop), Arc::new(PcClipboard)).await.unwrap();
    let (mut phone_events, mut pc_events) = (phone.events(), pc.events());
    let uri = pc.pairing_start_qr().await.unwrap();
    phone.pairing_join(&uri.to_uri()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(online(&mut phone_events, pc.device_id()), online(&mut pc_events, phone.device_id()));
    })
    .await
    .expect("paired and connected");
    phone.send_clipboard(pc.device_id(), "phone secret".into()).await.unwrap();
    pc.send_clipboard(phone.device_id(), "pc note".into()).await.unwrap();
    let history = pc.clipboard_history(None);
    let phone_clip_id = history
        .iter()
        .find(|e| e.device_id == Some(phone.device_id()))
        .expect("phone clip recorded")
        .id
        .clone();
    let pc_clip_id =
        history.iter().find(|e| e.device_id.is_none() && !e.incoming).expect("pc clip recorded").id.clone();

    let store = Arc::new(Store::in_memory().unwrap());
    let grants: BTreeSet<Grant> = [Grant::new(Scope::Clipboard, Access::Write)].into_iter().collect();
    let (client, token) = store.create_client("e2e", "E2E", "cli", &grants).unwrap();
    let host = Arc::new(Host::new(pc_dir.path().to_path_buf()));
    let gw = Gateway::new(host.clone(), store.clone());
    gw.set_switches(Switches { enabled: true, read_only: false });
    gw.set_node(Some(Arc::new(pc.clone())));
    let caller = Caller { token, channel: "cli".into() };

    // Nonexistent and malformed ids fail before asking for confirmation.
    assert_eq!(
        gw.invoke(&caller, "clipboard.history_pin", json!({ "id": "clip_missing", "pinned": true }))
            .await
            .unwrap_err()
            .code,
        Code::NotFound
    );
    assert_eq!(
        gw.invoke(&caller, "clipboard.history_delete", json!({ "id": "clip_missing" }))
            .await
            .unwrap_err()
            .code,
        Code::NotFound
    );
    assert_eq!(
        gw.invoke(&caller, "clipboard.history_delete", json!({ "id": 123 })).await.unwrap_err().code,
        Code::InvalidArguments
    );
    assert!(host.asked.lock().unwrap().is_empty());

    // Clipboard toggle off hides the phone clip from pin and delete without prompting.
    pc.set_device_toggle(phone.device_id(), "clipboard", false).unwrap();
    assert_eq!(
        gw.invoke(&caller, "clipboard.history_pin", json!({ "id": phone_clip_id, "pinned": true }))
            .await
            .unwrap_err()
            .code,
        Code::NotFound
    );
    assert_eq!(
        gw.invoke(&caller, "clipboard.history_delete", json!({ "id": phone_clip_id }))
            .await
            .unwrap_err()
            .code,
        Code::NotFound
    );
    assert!(host.asked.lock().unwrap().is_empty(), "hidden clip must not ask for confirmation");
    assert!(
        pc.clipboard_history(None).iter().any(|e| e.id == phone_clip_id && !e.pinned),
        "hidden phone clip must stay unpinned and intact"
    );

    // Re-enabling clipboard while restricting `client.devices` to another device still blocks the phone clip,
    // while allowing this PC's own clip.
    pc.set_device_toggle(phone.device_id(), "clipboard", true).unwrap();
    let mut limited = store.client(&client.id).unwrap().unwrap();
    limited.devices = Some([DeviceId([8; 32]).to_string()].into_iter().collect());
    store.update_client(&limited).unwrap();
    assert_eq!(
        gw.invoke(&caller, "clipboard.history_pin", json!({ "id": phone_clip_id, "pinned": true }))
            .await
            .unwrap_err()
            .code,
        Code::NotFound
    );
    assert_eq!(
        gw.invoke(&caller, "clipboard.history_delete", json!({ "id": phone_clip_id }))
            .await
            .unwrap_err()
            .code,
        Code::NotFound
    );
    assert!(host.asked.lock().unwrap().is_empty());

    // Use a fresh client for the allowed/post-confirmation deletions so each client
    // stays within the 5/min sensitive rate-limit budget.
    let (client2, token2) = store.create_client("e2e-2", "E2E 2", "cli", &grants).unwrap();
    let mut limited2 = store.client(&client2.id).unwrap().unwrap();
    limited2.devices = Some([DeviceId([8; 32]).to_string()].into_iter().collect());
    store.update_client(&limited2).unwrap();
    let caller2 = Caller { token: token2, channel: "cli".into() };

    // This PC's own clip remains accessible for both pin and delete even when restricted to another device.
    gw.invoke(&caller2, "clipboard.history_pin", json!({ "id": pc_clip_id, "pinned": true })).await.unwrap();
    assert!(pc.clipboard_history(None).iter().any(|e| e.id == pc_clip_id && e.pinned));
    gw.invoke(&caller2, "clipboard.history_delete", json!({ "id": pc_clip_id })).await.unwrap();
    assert_eq!(host.asked.lock().unwrap().len(), 1);
    assert!(pc.clipboard_history(None).iter().all(|e| e.id != pc_clip_id));

    // Allowing the phone unlocks pin, and revoking its clipboard toggle while delete confirmation is open
    // still blocks deletion after approval.
    limited2.devices = Some([phone.device_id().to_string()].into_iter().collect());
    store.update_client(&limited2).unwrap();
    gw.invoke(&caller2, "clipboard.history_pin", json!({ "id": phone_clip_id, "pinned": true }))
        .await
        .unwrap();
    assert!(pc.clipboard_history(None).iter().any(|e| e.id == phone_clip_id && e.pinned));

    *host.confirm_delay.lock().unwrap() = Duration::from_millis(250);
    let delete_call = gw.invoke(&caller2, "clipboard.history_delete", json!({ "id": phone_clip_id }));
    let revoke_while_asking = async {
        for _ in 0..200 {
            if host.asked.lock().unwrap().len() >= 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(host.asked.lock().unwrap().len(), 2, "delete confirmation should be open");
        pc.set_device_toggle(phone.device_id(), "clipboard", false).unwrap();
    };
    let (revoked_res, ()) = tokio::join!(delete_call, revoke_while_asking);
    assert_eq!(revoked_res.unwrap_err().code, Code::NotFound);
    assert!(
        pc.clipboard_history(None).iter().any(|e| e.id == phone_clip_id),
        "clip must remain when clipboard toggle was turned off during confirmation"
    );

    *host.confirm_delay.lock().unwrap() = Duration::ZERO;
    pc.set_device_toggle(phone.device_id(), "clipboard", true).unwrap();
    gw.invoke(&caller2, "clipboard.history_delete", json!({ "id": phone_clip_id })).await.unwrap();
    assert_eq!(host.asked.lock().unwrap().len(), 3);
    assert!(pc.clipboard_history(None).iter().all(|e| e.id != phone_clip_id));

    pc.shutdown().await;
    phone.shutdown().await;
}

async fn find_transfer(gw: &Gateway, caller: &Caller, id: &str) -> Option<Value> {
    let out = gw.invoke(caller, "transfers.list", json!({})).await.unwrap();
    out["transfers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t.get("id").and_then(Value::as_str) == Some(id))
        .cloned()
}

async fn wait_transfer(gw: &Gateway, caller: &Caller, id: &str, want_state: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(t) = find_transfer(gw, caller, id).await
                && t.get("state").and_then(Value::as_str) == Some(want_state)
            {
                return t;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("transfer {id} did not reach state {want_state:?}"))
}

fn pipe_reader_as_file(reader: std::io::PipeReader) -> std::fs::File {
    #[cfg(windows)]
    {
        std::fs::File::from(std::os::windows::io::OwnedHandle::from(reader))
    }
    #[cfg(unix)]
    {
        std::fs::File::from(std::os::unix::io::OwnedFd::from(reader))
    }
}

/// Phone storage that streams selected paths from test-controlled pipes, plus
/// one oversized virtual file to test `SAVE_MAX`.
#[derive(Debug)]
struct SlowPhone {
    storage: FolderStorage,
    slow_size: u64,
    slow_writer: Mutex<Option<std::io::PipeWriter>>,
    cancel_size: u64,
    cancel_writer: Mutex<Option<std::io::PipeWriter>>,
}

impl Platform for SlowPhone {
    fn storage_list(&self, path: &str) -> Result<Vec<StorageEntry>, StorageError> {
        self.storage.list(path)
    }

    fn storage_open_read(&self, path: &str) -> Result<StorageReadFile, StorageError> {
        match path {
            "Download/slow.bin" => {
                let (reader, writer) = std::io::pipe().map_err(|e| StorageError::Failed(e.to_string()))?;
                *self.slow_writer.lock().unwrap() = Some(writer);
                Ok(StorageReadFile {
                    source: nectarlink_core::FileSource::File(pipe_reader_as_file(reader)),
                    size: self.slow_size,
                    modified: 1_700_000_000_000,
                })
            }
            "Download/cancel.bin" => {
                let (reader, writer) = std::io::pipe().map_err(|e| StorageError::Failed(e.to_string()))?;
                *self.cancel_writer.lock().unwrap() = Some(writer);
                Ok(StorageReadFile {
                    source: nectarlink_core::FileSource::File(pipe_reader_as_file(reader)),
                    size: self.cancel_size,
                    modified: 1_700_000_000_000,
                })
            }
            "Download/huge.bin" => {
                let (reader, writer) = std::io::pipe().map_err(|e| StorageError::Failed(e.to_string()))?;
                // Open until the test ends: a file that ends early breaks the read off.
                *self.cancel_writer.lock().unwrap() = Some(writer);
                Ok(StorageReadFile {
                    source: nectarlink_core::FileSource::File(pipe_reader_as_file(reader)),
                    size: 2 * 1024 * 1024 * 1024 + 1,
                    modified: 1_700_000_000_000,
                })
            }
            _ => self.storage.open_read(path),
        }
    }
}

/// Phone storage that takes its time to put an upload in its place.
#[derive(Debug)]
struct PhoneThatFinishesLater {
    storage: FolderStorage,
    finish: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl Platform for PhoneThatFinishesLater {
    fn storage_list(&self, path: &str) -> Result<Vec<StorageEntry>, StorageError> {
        self.storage.list(path)
    }

    fn storage_open_read(&self, path: &str) -> Result<StorageReadFile, StorageError> {
        self.storage.open_read(path)
    }

    fn storage_write(
        &self,
        path: &str,
        staged: &std::path::Path,
        modified: Option<i64>,
    ) -> Result<nectarlink_core::StorageWriteDone, StorageError> {
        let _ = self.finish.lock().unwrap().recv_timeout(Duration::from_secs(20));
        self.storage.write(path, staged, modified)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_upload_completes_past_action_timeout_and_can_be_cancelled() {
    let (phone_dir, pc_dir, files, save, sources) = (
        TempDir::new().unwrap(),
        TempDir::new().unwrap(),
        TempDir::new().unwrap(),
        TempDir::new().unwrap(),
        TempDir::new().unwrap(),
    );
    let (finish, finished) = std::sync::mpsc::channel();
    let platform = Arc::new(PhoneThatFinishesLater {
        storage: FolderStorage::new(files.path().to_path_buf()),
        finish: Mutex::new(finished),
    });
    let mut phone_cfg = config(&phone_dir, "Test Phone", DeviceKind::Phone);
    phone_cfg.capabilities.push(nectarlink_core::STORAGE_READ.into());
    phone_cfg.capabilities.push(nectarlink_core::STORAGE_WRITE.into());
    let phone = Node::start(phone_cfg, platform).await.unwrap();
    let pc =
        Node::start(config(&pc_dir, "Test PC", DeviceKind::Desktop), Arc::new(nectarlink_core::NoopPlatform))
            .await
            .unwrap();
    let (mut phone_events, mut pc_events) = (phone.events(), pc.events());
    let uri = pc.pairing_start_qr().await.unwrap();
    phone.pairing_join(&uri.to_uri()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(online(&mut phone_events, pc.device_id()), online(&mut pc_events, phone.device_id()));
    })
    .await
    .expect("paired and connected");
    pc.set_device_toggle(phone.device_id(), "storage", true).unwrap();
    phone.set_device_toggle(pc.device_id(), "storage", true).unwrap();

    let store = Arc::new(Store::in_memory().unwrap());
    let grants: BTreeSet<Grant> =
        [Scope::Storage, Scope::Files].into_iter().map(|s| Grant::new(s, Access::Write)).collect();
    let (client, token) = store.create_client("e2e", "E2E", "cli", &grants).unwrap();
    // Long enough for a question to the phone on a busy machine.
    let short_timeout = Duration::from_secs(3);
    let host = Arc::new(Host::new(save.path().to_path_buf()));
    let gw = Gateway::new(host.clone(), store.clone()).with_run_timeout(short_timeout);
    gw.set_switches(Switches { enabled: true, read_only: false });
    gw.set_node(Some(Arc::new(pc.clone())));
    let caller = Caller { token, channel: "cli".into() };
    let remembered = || store.client(&client.id).unwrap().unwrap().remembered;

    let payload: Vec<u8> = (0..(300 * 1024)).map(|i| (i % 251) as u8).collect();
    let source = sources.path().join("video.bin");
    std::fs::write(&source, &payload).unwrap();
    let upload = |to: &str| json!({ "source": source.to_string_lossy(), "path": to });

    // 1. The phone is still at it past the gateway's action timeout.
    let started = gw.invoke(&caller, "storage.upload", upload("Download/video.bin")).await.unwrap();
    let id = started["transfer_id"].as_str().unwrap().to_owned();
    assert_eq!(started["size"], payload.len());
    tokio::time::sleep(short_timeout + Duration::from_millis(200)).await;
    let running = find_transfer(&gw, &caller, &id).await.expect("visible in transfers.list");
    assert_eq!(running["state"], "running");
    assert_eq!(running["names"], json!(["video.bin"]));
    finish.send(()).unwrap();
    let done = wait_transfer(&gw, &caller, &id, "done").await;
    assert_eq!(done["bytes_done"], payload.len());
    assert_eq!(std::fs::read(files.path().join("Download").join("video.bin")).unwrap(), payload);
    // "Always from this folder" was about the folder, not about the phone.
    assert!(host.asked.lock().unwrap()[0].outside);
    assert_eq!(store.send_folders().unwrap().len(), 1);
    assert!(remembered().is_empty(), "{:?}", remembered());

    // 2. Cancelling answers at once, whatever the phone is doing.
    let started = gw.invoke(&caller, "storage.upload", upload("Download/other.bin")).await.unwrap();
    let id = started["transfer_id"].as_str().unwrap().to_owned();
    gw.invoke(&caller, "transfer.control", json!({ "id": id, "action": "cancel" })).await.unwrap();
    wait_transfer(&gw, &caller, &id, "cancelled").await;
    finish.send(()).unwrap();
    // From the folder now, it asked its own question: may it put files on the phone.
    {
        let asked = host.asked.lock().unwrap();
        assert_eq!(asked.len(), 2);
        assert!(!asked[1].outside && asked[1].can_remember);
    }
    assert!(remembered().contains("storage.upload"), "that answer is kept, as before");

    // 3. A name that's taken is refused, unless it's to be replaced: asked about each time.
    let taken = gw.invoke(&caller, "storage.upload", upload("Download/VIDEO.bin")).await.unwrap_err();
    assert_eq!(taken.code, Code::InvalidArguments);
    let mut replace = upload("Download/video.bin");
    replace["replace"] = json!(true);
    for asked in [3, 4] {
        std::fs::write(&source, vec![asked as u8; 2_000]).unwrap();
        finish.send(()).unwrap();
        let started = gw.invoke(&caller, "storage.upload", replace.clone()).await.unwrap();
        wait_transfer(&gw, &caller, started["transfer_id"].as_str().unwrap(), "done").await;
        let window = host.asked.lock().unwrap();
        assert_eq!(window.len(), asked);
        assert!(!window[asked - 1].can_remember);
        assert!(window[asked - 1].target.iter().any(|(label, _)| label == "replaces"));
    }

    // 4. What can't start says so right away.
    let missing = json!({ "source": sources.path().to_string_lossy(), "path": "Download/x.bin" });
    let not_a_file = gw.invoke(&caller, "storage.upload", missing).await.unwrap_err();
    assert_eq!(not_a_file.code, Code::InvalidArguments);

    pc.shutdown().await;
    phone.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_save_completes_past_action_timeout_and_can_be_cancelled() {
    use std::io::Write;

    let (phone_dir, pc_dir, files, save) =
        (TempDir::new().unwrap(), TempDir::new().unwrap(), TempDir::new().unwrap(), TempDir::new().unwrap());
    let payload: Vec<u8> = (0..(128 * 1024)).map(|i| (i % 251) as u8).collect();
    let cancel_size = 128 * 1024u64;
    let platform = Arc::new(SlowPhone {
        storage: FolderStorage::new(files.path().to_path_buf()),
        slow_size: payload.len() as u64,
        slow_writer: Mutex::new(None),
        cancel_size,
        cancel_writer: Mutex::new(None),
    });

    let mut phone_cfg = config(&phone_dir, "Test Phone", DeviceKind::Phone);
    phone_cfg.capabilities.push(nectarlink_core::STORAGE_READ.into());
    let phone = Node::start(phone_cfg, platform.clone()).await.unwrap();
    let pc =
        Node::start(config(&pc_dir, "Test PC", DeviceKind::Desktop), Arc::new(nectarlink_core::NoopPlatform))
            .await
            .unwrap();
    let (mut phone_events, mut pc_events) = (phone.events(), pc.events());
    let uri = pc.pairing_start_qr().await.unwrap();
    phone.pairing_join(&uri.to_uri()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(online(&mut phone_events, pc.device_id()), online(&mut pc_events, phone.device_id()));
    })
    .await
    .expect("paired and connected");
    pc.set_device_toggle(phone.device_id(), "storage", true).unwrap();
    phone.set_device_toggle(pc.device_id(), "storage", true).unwrap();

    let store = Arc::new(Store::in_memory().unwrap());
    let grants: BTreeSet<Grant> =
        [Scope::Storage, Scope::Files].into_iter().map(|s| Grant::new(s, Access::Write)).collect();
    let (_client, token) = store.create_client("e2e", "E2E", "cli", &grants).unwrap();
    // Short, but long enough for a busy machine to start a copy within it.
    let short_timeout = Duration::from_secs(2);
    let gw =
        Gateway::new(Arc::new(Host::new(save.path().to_path_buf())), store).with_run_timeout(short_timeout);
    gw.set_switches(Switches { enabled: true, read_only: false });
    gw.set_node(Some(Arc::new(pc.clone())));
    let caller = Caller { token, channel: "cli".into() };

    // 1. Copy that takes longer than the gateway's action timeout still finishes intact.
    let started = gw.invoke(&caller, "storage.save", json!({ "path": "Download/slow.bin" })).await.unwrap();
    let slow_id = started["transfer_id"].as_str().unwrap().to_owned();
    assert_eq!(started["name"], "slow.bin");
    assert_eq!(started["size"], payload.len());

    let mut slow_writer = platform.slow_writer.lock().unwrap().take().expect("slow pipe opened");
    let first_chunk = 2 * 1024;
    let first_bytes = payload[..first_chunk].to_vec();
    let mut slow_writer = tokio::task::spawn_blocking(move || {
        slow_writer.write_all(&first_bytes).unwrap();
        slow_writer.flush().unwrap();
        slow_writer
    })
    .await
    .unwrap();

    let running = find_transfer(&gw, &caller, &slow_id).await.expect("visible in transfers.list");
    assert_eq!(running["state"], "running");
    assert_eq!(running["names"], json!(["slow.bin"]));
    assert_eq!(running["bytes_total"], payload.len());

    // Stay in flight past the action timeout before sending the rest of the file.
    tokio::time::sleep(short_timeout + Duration::from_millis(200)).await;
    let still_running = find_transfer(&gw, &caller, &slow_id).await.expect("still listed");
    assert_eq!(still_running["state"], "running");

    let rest = payload[first_chunk..].to_vec();
    let finish_write = tokio::task::spawn_blocking(move || {
        slow_writer.write_all(&rest).unwrap();
        drop(slow_writer);
    });

    let done = wait_transfer(&gw, &caller, &slow_id, "done").await;
    finish_write.await.unwrap();
    assert_eq!(done["bytes_done"], payload.len());
    let saved_path = PathBuf::from(done["saved"][0].as_str().unwrap());
    assert_eq!(std::fs::read(&saved_path).unwrap(), payload);

    // 2. Cancelling a running storage.save stops the copy and removes its part file.
    let cancel_started =
        gw.invoke(&caller, "storage.save", json!({ "path": "Download/cancel.bin" })).await.unwrap();
    let cancel_id = cancel_started["transfer_id"].as_str().unwrap().to_owned();
    let mut cancel_writer = platform.cancel_writer.lock().unwrap().take().expect("cancel pipe opened");
    let cancel_writer = tokio::task::spawn_blocking(move || {
        cancel_writer.write_all(&[0xABu8; 2 * 1024]).unwrap();
        cancel_writer.flush().unwrap();
        cancel_writer
    })
    .await
    .unwrap();

    gw.invoke(&caller, "transfer.control", json!({ "id": cancel_id, "action": "cancel" })).await.unwrap();

    // Must transition to cancelled even while the phone's stream is still open/stalled.
    let cancelled = wait_transfer(&gw, &caller, &cancel_id, "cancelled").await;
    drop(cancel_writer);
    assert!(cancelled.get("saved").is_none());
    assert!(!save.path().join("cancel.bin").exists());
    let part_files: Vec<_> = std::fs::read_dir(save.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".nectarlink-part"))
        .collect();
    assert!(part_files.is_empty(), "no part files left after cancel: {part_files:?}");

    // 3. Files over SAVE_MAX and missing files still fail immediately.
    let too_big =
        gw.invoke(&caller, "storage.save", json!({ "path": "Download/huge.bin" })).await.unwrap_err();
    assert_eq!(too_big.code, Code::InvalidArguments);
    drop(platform.cancel_writer.lock().unwrap().take());
    let missing =
        gw.invoke(&caller, "storage.save", json!({ "path": "Download/missing.txt" })).await.unwrap_err();
    assert_eq!(missing.code, Code::NotFound);

    pc.shutdown().await;
    phone.shutdown().await;
}
