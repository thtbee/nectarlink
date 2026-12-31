// SPDX-License-Identifier: MPL-2.0
//! What a PC takes from an iPhone over Bluetooth, handed in by its app, and
//! what the iPhone's app is told of it.

use std::sync::{Arc, Mutex};

use nectarlink_core::{
    CallCommand, CallState, Error, FeatureState, MediaAction, MediaPlayer, Notification,
    features::UpgradeAction,
    iphone_bridge::{BridgeCommand, CALL_PREFIX, IphoneBridge, PLAYER, VOLUME_STEPS},
};
use nectarlink_protocol::{
    capabilities,
    messages::{BridgePart, BridgeState, NotificationAction, PowerLevel},
};
use tokio::sync::oneshot;

use super::*;

/// The PC's app: keeps what it's asked for and says how it went.
#[derive(Default)]
struct App {
    asked: Mutex<Vec<BridgeCommand>>,
    listed: Mutex<usize>,
    fails: Mutex<Option<Error>>,
}

impl App {
    fn asked(&self) -> Vec<BridgeCommand> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    fn listed(&self) -> usize {
        std::mem::take(&mut *self.listed.lock().unwrap())
    }
}

impl IphoneBridge for App {
    fn run(&self, _phone: DeviceId, command: BridgeCommand) -> oneshot::Receiver<Result<(), Error>> {
        self.asked.lock().unwrap().push(command);
        let (said, hears) = oneshot::channel();
        let _ = said.send(self.fails.lock().unwrap().take().map_or(Ok(()), Err));
        hears
    }

    fn list_again(&self, _phone: DeviceId) {
        *self.listed.lock().unwrap() += 1;
    }
}

const ON: BridgeState = BridgeState {
    ancs: BridgePart::On,
    ams: BridgePart::On,
    battery: BridgePart::On,
    map: BridgePart::Off,
    pbap: BridgePart::Off,
    hfp: BridgePart::Off,
};

/// A PC that can have a bridge, and an iPhone paired with it.
async fn paired() -> (TestDevice, TestDevice, Arc<App>, DeviceId, DeviceId) {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let caps = [capabilities::BRIDGE_IOS, capabilities::CALL_SHOW, capabilities::NOTIFY_SHOW];
    pc.node.update_power(PowerLevel::NotApplicable, caps.map(str::to_owned).to_vec()).await;
    let mut phone = start_iphone_in(tempfile::tempdir().unwrap()).await;
    pair_qr(&mut pc, &mut phone).await;
    let app = Arc::new(App::default());
    pc.node.set_iphone_bridge(app.clone());
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    (pc, phone, app, pc_id, phone_id)
}

fn note(key: &str) -> Notification {
    Notification {
        key: key.into(),
        app: "com.apple.MobileSMS".into(),
        app_name: "Messages".into(),
        title: Some("Anna".into()),
        text: Some("Hi".into()),
        sub: None,
        when: 1_798_106_400_000,
        actions: vec![NotificationAction {
            id: "positive".into(),
            title: "Mark as Read".into(),
            reply: false,
        }],
        silent: false,
        sounded: true,
        ongoing: false,
        icon: None,
        image: None,
        live: None,
        conversation: None,
        lock_screen: Default::default(),
    }
}

fn state(node: &Node, peer: DeviceId, feature: &str) -> FeatureState {
    node.capabilities(peer).unwrap().state(feature).unwrap()
}

fn is_locked(state: FeatureState, action: UpgradeAction) -> bool {
    matches!(state, FeatureState::Locked { upgrade } if upgrade.action == action)
}

/// Both sides say the same: set it up, then it works with its limits, and only
/// for this iPhone.
#[tokio::test(flavor = "multi_thread")]
async fn both_devices_know_how_the_bridge_stands() {
    let (pc, phone, _app, pc_id, phone_id) = paired().await;
    eventually("the PC's capability on the iPhone", || {
        is_locked(state(&phone.node, pc_id, "notifications.mirror"), UpgradeAction::SetUpBluetooth)
    })
    .await;
    for id in ["notifications.mirror", "calls.alerts", "calls.control", "media.phone_control"] {
        assert!(is_locked(state(&pc.node, phone_id, id), UpgradeAction::SetUpBluetooth), "{id}");
    }

    pc.node.set_bridge_state(phone_id, ON);
    eventually("the state on the iPhone", || phone.node.bridge_state(pc_id) == ON).await;
    for (node, peer) in [(&pc.node, phone_id), (&phone.node, pc_id)] {
        assert_eq!(
            state(node, peer, "notifications.mirror"),
            FeatureState::Partial { limit: "notifications.limit.bluetooth", upgrade: None }
        );
    }
    pc.node.set_device_toggle(phone_id, "media", false).unwrap();
    assert!(is_locked(
        state(&pc.node, phone_id, "media.phone_control"),
        UpgradeAction::EnableDeviceToggle("media")
    ));

    // It stays that way while the iPhone's app is closed.
    phone.node.suspend(Duration::from_secs(4)).await;
    eventually("asleep on the PC", || pc.node.is_asleep(&phone_id)).await;
    assert!(matches!(state(&pc.node, phone_id, "notifications.mirror"), FeatureState::Partial { .. }));
    // And an iPhone that comes back is told what changed meanwhile.
    pc.node.set_bridge_state(phone_id, BridgeState { ancs: BridgePart::Blocked, ..ON });
    phone.node.resume().await;
    eventually("the new state on the iPhone", || phone.node.bridge_state(pc_id).ancs == BridgePart::Blocked)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notifications_go_on_like_any_other_phones_and_back_over_bluetooth() {
    let (mut pc, phone, app, _, phone_id) = paired().await;
    pc.node.set_bridge_state(phone_id, ON);
    // With the app closed: nothing here needs it.
    phone.node.suspend(Duration::from_secs(4)).await;
    eventually("asleep on the PC", || pc.node.is_asleep(&phone_id)).await;

    pc.node.bridge_notifications(phone_id, vec![note("ancs:old")]);
    wait_for(&mut pc, "the list", |e| match e {
        NodeEvent::NotificationsReset { items, .. } if items.len() == 1 => Some(()),
        _ => None,
    })
    .await;
    pc.node.bridge_notification(phone_id, note("ancs:new"));
    let new = wait_for(&mut pc, "the new one", |e| match e {
        NodeEvent::NotificationPosted { device, notification } if *device == phone_id => {
            Some(notification.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(new, note("ancs:new"));

    pc.node.dismiss_notification(phone_id, new.key.clone()).await.unwrap();
    pc.node.run_notification_action(phone_id, new.key.clone(), "positive".into(), None).await.unwrap();
    assert_eq!(
        app.asked(),
        [
            BridgeCommand::Dismiss(new.key.clone()),
            BridgeCommand::Action { key: new.key.clone(), action: "positive".into() }
        ]
    );
    *app.fails.lock().unwrap() = Some(Error::NotFound);
    assert!(matches!(pc.node.dismiss_notification(phone_id, new.key).await, Err(Error::NotFound)));
}

/// While this PC holds notifications back (it's locked, and its user wants
/// none then), nothing of an iPhone's gets in, and it's all there afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn held_back_or_turned_off_nothing_comes_in() {
    let (mut pc, _phone, app, _, phone_id) = paired().await;
    pc.node.set_bridge_state(phone_id, ON);
    pc.node.hold_notifications(true).await;
    pc.node.bridge_notification(phone_id, note("ancs:secret"));
    pc.node.bridge_notifications(phone_id, vec![note("ancs:secret")]);
    assert_eq!(app.listed(), 0);
    pc.node.hold_notifications(false).await;
    assert_eq!(app.listed(), 1, "asked for what came meanwhile");

    pc.node.set_device_toggle(phone_id, "notifications", false).unwrap();
    pc.node.bridge_notification(phone_id, note("ancs:off"));
    pc.node.set_device_toggle(phone_id, "notifications", true).unwrap();
    assert_eq!(app.listed(), 1);
    pc.node.bridge_notification(phone_id, note("ancs:on"));
    let first = wait_for(&mut pc, "a notification", |e| match e {
        NodeEvent::NotificationPosted { notification, .. } => Some(notification.key.clone()),
        _ => None,
    })
    .await;
    assert_eq!(first, "ancs:on");
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_and_music_are_steered_over_bluetooth() {
    let (mut pc, _phone, app, _, phone_id) = paired().await;
    let id = format!("{CALL_PREFIX}1");
    let call = CallState {
        id: id.clone(),
        state: "ringing".into(),
        incoming: true,
        number: None,
        name: Some("Anna".into()),
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: Some("Phone".into()),
        quiet: None,
        silenced: false,
    };
    pc.node.bridge_call(phone_id, call.clone());
    let shown = wait_for(&mut pc, "the call", |e| match e {
        NodeEvent::Call { call, .. } => Some(call.clone()),
        _ => None,
    })
    .await;
    assert_eq!(shown, call);
    pc.node.call_command(phone_id, id.clone(), CallCommand::Answer).await.unwrap();

    let player = MediaPlayer {
        id: PLAYER.into(),
        app: "Music".into(),
        title: Some("A song".into()),
        artist: None,
        album: None,
        playing: true,
        duration: None,
        position: None,
        actions: vec!["pause".into(), VOLUME_STEPS.into(), "dance".into()],
        art_key: None,
        art: None,
    };
    pc.node.bridge_media(phone_id, Some(player));
    let actions = wait_for(&mut pc, "the player", |e| match e {
        NodeEvent::MediaChanged { players, .. } => Some(players[0].actions.clone()),
        _ => None,
    })
    .await;
    assert_eq!(actions, ["pause", VOLUME_STEPS]);
    pc.node.media_command(phone_id, PLAYER.into(), MediaAction::Pause, None).await.unwrap();
    pc.node.bridge_volume(phone_id, true).await.unwrap();
    assert_eq!(
        app.asked(),
        [
            BridgeCommand::Call { id: id.clone(), command: CallCommand::Answer },
            BridgeCommand::Media(MediaAction::Pause),
            BridgeCommand::Volume { up: true },
        ]
    );
    // Turned off here, nothing is pressed on the iPhone.
    pc.node.set_device_toggle(phone_id, "calls", false).unwrap();
    pc.node.set_device_toggle(phone_id, "media", false).unwrap();
    let refused = pc.node.call_command(phone_id, id, CallCommand::Decline).await;
    assert!(matches!(refused, Err(Error::Denied)));
    assert!(matches!(pc.node.bridge_volume(phone_id, false).await, Err(Error::Denied)));
    assert_eq!(app.asked(), []);
}

/// Bluetooth gives a number only: whether it charges shows in where it goes.
#[tokio::test(flavor = "multi_thread")]
async fn the_battery_is_followed_while_the_app_is_closed() {
    let (mut pc, phone, _app, _, phone_id) = paired().await;
    pc.node.bridge_battery(phone_id, 10);
    phone.node.suspend(Duration::from_secs(4)).await;
    eventually("asleep on the PC", || pc.node.is_asleep(&phone_id)).await;
    for (level, charging) in [(50, false), (51, true), (51, true), (50, false), (200, false)] {
        pc.node.bridge_battery(phone_id, level);
        if level > 100 {
            continue;
        }
        let battery = wait_for(&mut pc, "the level", |e| match e {
            NodeEvent::Battery { battery, .. } => Some(battery.clone()),
            _ => None,
        })
        .await;
        assert_eq!((battery.level, battery.charging), (level, charging));
    }
}
