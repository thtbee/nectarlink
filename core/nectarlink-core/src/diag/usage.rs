// SPDX-License-Identifier: MPL-2.0
//! The daily count (`tools/report-worker`, `/v1/ping`): once a UTC day,
//! each install says its version, platform, OS and phone model or graphics,
//! and how its features did the day before. Nothing personal: the service
//! adds it to daily totals and throws it away.
//!
//! It also carries the install's count ID ([`count_id`]): 128 random bits
//! made the first time a count goes, only for this count, so the service can
//! tell how many installs there are. It isn't derived from or linked to the
//! device's key or its pairing install IDs, and goes nowhere else: not in
//! reports, not to paired devices. It's made only while the count is on,
//! and [`forget`] deletes it when the count is turned off, so turning it on
//! again makes a new one. A reinstall that clears the app's data does too.

use std::{collections::BTreeMap, fs, path::Path};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{health, send};

/// Zero bits the daily count's proof needs: a few milliseconds. Fewer in
/// tests, which run unoptimized.
pub const PROOF_BITS: u32 = if cfg!(test) { 8 } else { 16 };
const FILE: &str = "count.json";
/// Where the install's count ID is kept, beside [`FILE`].
const ID_FILE: &str = "count-id";

/// What an install says about itself in the daily count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Install {
    pub app: String,
    /// `stable`, `nightly` or `dev`.
    pub channel: String,
    /// `windows`, `linux`, `macos` or `android`.
    pub platform: String,
    /// `Windows 11`, `Android 16`.
    pub os: String,
    /// A phone's maker and model, or a PC's graphics.
    pub hardware: String,
}

#[derive(Serialize)]
struct Wire<'a> {
    v: u32,
    app: &'a str,
    channel: &'a str,
    platform: &'a str,
    os: String,
    hardware: String,
    features: BTreeMap<String, BTreeMap<String, u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Sent {
    day: String,
}

/// The day's count to POST to `{REPORT_SERVICE}/v1/ping`, with its proof
/// (`X-Proof`), or `None` when today's went out already or there's no
/// diagnostics folder. Includes yesterday's feature health from `dir`, and
/// the install's count ID (made now if it's the first). Call it only while
/// the count is on.
pub fn due(dir: &Path, install: &Install, now: u64) -> Option<(String, String)> {
    let today = day_of(now);
    let sent: Sent =
        fs::read(dir.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if sent.day == today {
        return None;
    }
    let yesterday = day_of(now.saturating_sub(86_400));
    let features = health::days(dir)
        .into_iter()
        .find(|d| d.day == yesterday)
        .map(|mut d| {
            // A code that ran out only means a pairing screen was open for a
            // while. It stays in the counts a report shows.
            if let Some(pairing) = d.counts.get_mut("pairing") {
                pairing.remove(health::Code::Expired.as_str());
            }
            d.counts
                .into_iter()
                .filter(|(_, codes)| !codes.is_empty())
                .take(16)
                .map(|(f, codes)| (f, codes.into_iter().take(16).collect()))
                .collect()
        })
        .unwrap_or_default();
    let wire = Wire {
        v: 1,
        app: &install.app,
        channel: &install.channel,
        platform: &install.platform,
        os: plain(&install.os),
        hardware: plain(&install.hardware),
        features,
        id: count_id(dir),
    };
    let body = serde_json::to_string(&wire).ok()?;
    let hash: String = Sha256::digest(body.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let proof = send::prove(&hash, now, PROOF_BITS);
    Some((body, proof))
}

/// [`due`] while the count is `on`. Off, nothing goes and the count ID is
/// forgotten ([`forget`]).
pub fn due_if(on: bool, dir: &Path, install: &Install, now: u64) -> Option<(String, String)> {
    if !on {
        forget(dir);
        return None;
    }
    due(dir, install, now)
}

/// This install's count ID: 128 random bits as 32 lowercase hex, made the
/// first time and kept in `dir`. `None` when it can't be kept: a new one each
/// day would count as a new install each day.
fn count_id(dir: &Path) -> Option<String> {
    if dir.as_os_str().is_empty() {
        return None;
    }
    let path = dir.join(ID_FILE);
    if let Ok(kept) = fs::read_to_string(&path)
        && is_count_id(kept.trim())
    {
        return Some(kept.trim().to_owned());
    }
    let id = format!("{:032x}", rand::random::<u128>());
    fs::create_dir_all(dir).ok()?;
    fs::write(&path, &id).ok()?;
    Some(id)
}

fn is_count_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The count was turned off: its ID goes, so a count turned on again later
/// can't be tied to the earlier ones.
pub fn forget(dir: &Path) {
    if !dir.as_os_str().is_empty() {
        let _ = fs::remove_file(dir.join(ID_FILE));
    }
}

/// Notes that today's count went out (or was refused for good).
pub fn sent(dir: &Path, now: u64) {
    let _ = fs::create_dir_all(dir);
    if let Ok(json) = serde_json::to_vec(&Sent { day: day_of(now) }) {
        let _ = fs::write(dir.join(FILE), json);
    }
}

/// What the service takes: letters, digits, spaces and `._()+/-`, at most 60.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric() || " ._()+/-".contains(*c))
        .take(60)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn day_of(secs: u64) -> String {
    let (y, m, d) = super::layer::civil_from_days((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install() -> Install {
        Install {
            app: "0.1.6".into(),
            channel: "stable".into(),
            platform: "android".into(),
            os: "Android 16 (API 36)".into(),
            hardware: "Google Pixel 9 \"Pro\" <x>".into(),
        }
    }

    #[test]
    fn once_a_day_with_yesterdays_health() {
        let dir = tempfile::tempdir().unwrap();
        let now = 1_795_000_000;
        let (body, proof) = due(dir.path(), &install(), now).unwrap();
        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(json["v"], 1);
        assert_eq!(json["platform"], "android");
        assert_eq!(json["os"], "Android 16 (API 36)");
        assert_eq!(json["hardware"], "Google Pixel 9 Pro x");
        assert_eq!(json["features"], serde_json::json!({}));
        let hash: String = Sha256::digest(body.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        let (t, n) = proof.split_once('.').unwrap();
        let digest = Sha256::digest(format!("{hash}|{t}|{n}").as_bytes());
        let first = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
        assert!(first.leading_zeros() >= PROOF_BITS);

        sent(dir.path(), now);
        assert!(due(dir.path(), &install(), now + 60).is_none());
        assert!(due(dir.path(), &install(), now + 86_400).is_some());
    }

    #[test]
    fn pairing_codes_that_ran_out_stay_here() {
        let dir = tempfile::tempdir().unwrap();
        let now = 1_795_000_000;
        let write = |counts: &str| {
            let day = day_of(now - 86_400);
            let file = format!(r#"{{"days":[{{"day":"{day}","counts":{counts}}}]}}"#);
            fs::write(dir.path().join("health.json"), file).unwrap();
        };
        let features = || {
            let (body, _) = due(dir.path(), &install(), now).unwrap();
            serde_json::from_str::<serde_json::Value>(&body).unwrap()["features"].clone()
        };
        write(r#"{"pairing":{"expired":9,"no_answer":2},"unclean_exit":{"shutdown":1}}"#);
        assert_eq!(
            features(),
            serde_json::json!({ "pairing": { "no_answer": 2 }, "unclean_exit": { "shutdown": 1 } })
        );
        write(r#"{"pairing":{"expired":9}}"#);
        assert_eq!(features(), serde_json::json!({}));
    }

    fn id_in(body: &str) -> Option<String> {
        let json: serde_json::Value = serde_json::from_str(body).unwrap();
        json.get("id").map(|id| id.as_str().unwrap().to_owned())
    }

    #[test]
    fn the_count_id_is_made_once_and_sent_every_day() {
        let dir = tempfile::tempdir().unwrap();
        let now = 1_795_000_000;
        assert!(!dir.path().join(ID_FILE).exists(), "nothing before a count goes");
        let (first, _) = due(dir.path(), &install(), now).unwrap();
        let id = id_in(&first).expect("the count carries its ID");
        assert!(is_count_id(&id), "{id}");
        assert_eq!(fs::read_to_string(dir.path().join(ID_FILE)).unwrap(), id);
        sent(dir.path(), now);
        let (next, _) = due(dir.path(), &install(), now + 86_400).unwrap();
        assert_eq!(id_in(&next).as_deref(), Some(id.as_str()), "the same ID the next day");

        // Another install has another one.
        let other = tempfile::tempdir().unwrap();
        let (theirs, _) = due(other.path(), &install(), now).unwrap();
        assert_ne!(id_in(&theirs), Some(id.clone()));
    }

    #[test]
    fn turning_the_count_off_forgets_its_id() {
        let dir = tempfile::tempdir().unwrap();
        let now = 1_795_000_000;
        let (body, _) = due(dir.path(), &install(), now).unwrap();
        let id = id_in(&body).unwrap();
        forget(dir.path());
        assert!(!dir.path().join(ID_FILE).exists());
        // Turned on again: a new one, which can't be tied to the old.
        let (again, _) = due(dir.path(), &install(), now + 86_400).unwrap();
        assert_ne!(id_in(&again).unwrap(), id);
        // Forgetting twice, or with nothing kept, is fine.
        forget(dir.path());
        forget(dir.path());
    }

    #[test]
    fn nothing_goes_and_no_id_is_kept_while_the_count_is_off() {
        let dir = tempfile::tempdir().unwrap();
        let now = 1_795_000_000;
        // Off from the start (the F-Droid build): no ID is ever made.
        assert!(due_if(false, dir.path(), &install(), now).is_none());
        assert!(!dir.path().join(ID_FILE).exists());
        // On: the count goes with its ID.
        let (body, _) = due_if(true, dir.path(), &install(), now).unwrap();
        let id = id_in(&body).unwrap();
        // Turned off: nothing goes the next day, and the ID is gone.
        assert!(due_if(false, dir.path(), &install(), now + 86_400).is_none());
        assert!(!dir.path().join(ID_FILE).exists());
        // On again: a new ID.
        let (again, _) = due_if(true, dir.path(), &install(), now + 86_400).unwrap();
        assert_ne!(id_in(&again).unwrap(), id);
    }

    #[test]
    fn a_damaged_id_is_replaced_and_one_that_cant_be_kept_isnt_sent() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(ID_FILE), "not an id").unwrap();
        let id = count_id(dir.path()).unwrap();
        assert!(is_count_id(&id));
        assert_eq!(count_id(dir.path()).as_deref(), Some(id.as_str()));
        // No folder to keep it in: no ID (a new one a day would look like new installs).
        assert_eq!(count_id(Path::new("")), None);
        let file = dir.path().join("a-file");
        fs::write(&file, "x").unwrap();
        assert_eq!(count_id(&file), None);
    }

    #[test]
    fn the_count_id_never_goes_in_a_report() {
        use crate::diag::report::{Area, Report, local_part};
        let dir = tempfile::tempdir().unwrap();
        let (body, _) = due(dir.path(), &install(), 1_795_000_000).unwrap();
        let id = id_in(&body).unwrap();
        let mut report = Report::new(Area::Other, "", "it stopped", true);
        report.devices.push(local_part(dir.path(), dir.path(), Default::default(), Vec::new(), true));
        assert!(!report.render().contains(&id));
    }

    #[test]
    fn the_count_id_is_its_own() {
        // Random, so unrelated to anything else the device has: two counts
        // made from the same facts in two places differ only by it.
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let now = 1_795_000_000;
        let (one, _) = due(a.path(), &install(), now).unwrap();
        let (two, _) = due(b.path(), &install(), now).unwrap();
        let strip = |body: &str| {
            let mut json: serde_json::Value = serde_json::from_str(body).unwrap();
            json.as_object_mut().unwrap().remove("id");
            json
        };
        assert_eq!(strip(&one), strip(&two));
        assert_ne!(id_in(&one), id_in(&two));
    }
}
