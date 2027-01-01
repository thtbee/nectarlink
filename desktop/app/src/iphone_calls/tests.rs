// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the line says, as any phone's calls.

use super::*;

const NOW: i64 = 1_798_113_600_000;

fn phone() -> Phone {
    Phone::new(Saved { device: String::new(), address: String::new(), worked: false })
}

fn call(id: &str, stage: Stage, number: &str) -> Call {
    Call { id: id.into(), stage, number: number.into(), name: String::new() }
}

fn nobody(_: &str) -> Option<String> {
    None
}

/// State, incoming, missed, since.
fn said(news: &[CallState]) -> Vec<(&str, bool, bool, Option<i64>)> {
    news.iter().map(|c| (c.state.as_str(), c.incoming, c.missed, c.since)).collect()
}

#[test]
fn a_call_is_told_from_its_ring_to_its_end() {
    let mut p = phone();
    let anna = |number: &str| (number == "+1555").then(|| "Anna".to_owned());
    let news = p.take(vec![call("/c1", Stage::Ringing, "+1555")], NOW, &anna);
    assert_eq!(said(&news), [("ringing", true, false, None)]);
    assert_eq!((news[0].name.as_deref(), news[0].id.as_str()), (Some("Anna"), "hfp:/c1"));
    assert!(news[0].controls.is_none() && news[0].is_valid());
    assert_eq!(p.take(vec![call("/c1", Stage::Ringing, "+1555")], NOW, &anna), [], "nothing new");
    let news = p.take(vec![call("/c1", Stage::Active, "+1555")], NOW + 5, &anna);
    assert_eq!(said(&news), [("active", true, false, Some(NOW + 5))]);
    let news = p.take(vec![call("/c1", Stage::Held, "+1555")], NOW + 9, &anna);
    assert_eq!(news[0].since, Some(NOW + 5), "it goes on since then");
    assert!(news[0].controls.unwrap().held && news[0].controls.unwrap().can_hold);
    p.muted = true;
    let news = p.take(Vec::new(), NOW + 10, &anna);
    assert_eq!(said(&news), [("ended", true, false, Some(NOW + 5))]);
    assert!(!p.muted, "the next call starts with sound");
}

#[test]
fn missed_declined_and_dialed_calls_are_told_apart() {
    let mut p = phone();
    p.take(vec![call("/c1", Stage::Ringing, "")], NOW, &nobody);
    let news = p.take(Vec::new(), NOW, &nobody);
    assert_eq!(said(&news), [("ended", true, true, None)]);
    assert_eq!(news[0].number, None, "withheld");
    p.take(vec![call("/c2", Stage::Ringing, "1")], NOW, &nobody);
    p.calls[0].ended_here = true;
    assert!(!p.take(Vec::new(), NOW, &nobody)[0].missed);
    let news = p.take(vec![call("/c3", Stage::Calling, "2")], NOW, &nobody);
    assert_eq!(said(&news), [("active", false, false, None)]);
    assert!(!news[0].controls.unwrap().can_hold, "nobody answered yet");
    assert!(!p.take(Vec::new(), NOW, &nobody)[0].missed);
}

/// One that rings while another goes on: both are told, each by itself.
#[test]
fn two_calls_are_two() {
    let mut p = phone();
    p.take(vec![call("/c1", Stage::Active, "1")], NOW, &nobody);
    let news = p.take(vec![call("/c1", Stage::Active, "1"), call("/c2", Stage::Ringing, "2")], NOW, &nobody);
    assert_eq!(said(&news), [("ringing", true, false, None)]);
    let news = p.take(vec![call("/c1", Stage::Held, "1"), call("/c2", Stage::Active, "2")], NOW, &nobody);
    assert_eq!(news.len(), 2);
}

#[test]
fn commands_go_to_the_line_that_has_the_call() {
    let on = |id: &str, command| act(&BridgeCommand::Call { id: id.into(), command });
    assert!(matches!(on("hfp:/c1", CallCommand::Answer), Some(Ok(Act::Answer(id))) if id == "/c1"));
    assert!(matches!(on("hfp:/c1", CallCommand::Decline), Some(Ok(Act::HangUp(_)))));
    assert!(matches!(on("hfp:/c1", CallCommand::Dtmf('#')), Some(Ok(Act::Tones(t))) if t == "#"));
    assert!(matches!(on("hfp:/c1", CallCommand::Speaker(true)), Some(Err(Error::Unsupported))));
    assert!(on("app:ancs:1", CallCommand::Answer).is_none(), "the notification's own");
    assert!(act(&BridgeCommand::Dismiss("x".into())).is_none());
    assert!(matches!(act(&BridgeCommand::Dial("1".into())), Some(Ok(Act::Dial(_)))));
}

#[test]
fn how_it_stands_follows_the_line() {
    let mut p = phone();
    assert_eq!(p.part(), BridgePart::Setup);
    p.line = Some(Line::NoService);
    assert_eq!(p.part(), BridgePart::Blocked, "an older PipeWire");
    (p.line, p.saved.worked) = (Some(Line::Away), true);
    assert_eq!(p.part(), BridgePart::On, "it comes back by itself");
}

/// All of it is asked for from async code, where waiting for a system call ends
/// the app. Nobody has this address: with or without Bluetooth, PipeWire or a
/// bus at all, it's said how the line stands and nothing hangs.
#[tokio::test]
async fn opening_and_closing_the_line_waits_for_nothing() {
    let phone = DeviceId([0x5c; 32]);
    let saved = || Saved { device: phone.to_string(), address: "02:00:00:00:00:01".into(), worked: false };
    let started = std::time::Instant::now();
    open(phone, saved());
    open(phone, saved());
    let id = format!("{HANDS_FREE_PREFIX}/c1");
    let on_call = |command| BridgeCommand::Call { id: id.clone(), command };
    let answered = run(phone, &on_call(CallCommand::Answer)).expect("one for the line");
    let muted = run(DeviceId([0x5d; 32]), &on_call(CallCommand::Speaker(true))).expect("one for the line");
    assert!(started.elapsed() < std::time::Duration::from_secs(1), "it waited: {:?}", started.elapsed());
    let answered = tokio::time::timeout(std::time::Duration::from_secs(60), answered).await;
    assert!(matches!(answered, Ok(Ok(Err(Error::Offline)))), "{answered:?}");
    assert!(matches!(muted.await, Ok(Err(Error::Unsupported))));
    let stands = async {
        while phones().get(&phone).is_some_and(|p| p.line.is_none()) {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(60), stands).await.expect("how the line stands");
    let old = phones().remove(&phone);
    tokio::task::spawn_blocking(move || drop(old)).await.unwrap();
}
