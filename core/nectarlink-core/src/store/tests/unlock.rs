// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn owed_unlock_forgets_cover_everyone_and_go_with_a_new_enrollment() {
    // From the version before: the table comes with the upgrade.
    let conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    for sql in &MIGRATIONS[..MIGRATIONS.len() - 1] {
        conn.execute_batch(sql).unwrap();
    }
    conn.pragma_update(None, "user_version", (MIGRATIONS.len() - 1) as i64).unwrap();
    let store = Store::init(conn).unwrap();
    let (phone, other) = (DeviceId([4; 32]), DeviceId([5; 32]));
    store.upsert_peer(&phone, &info("Pixel"), 1).unwrap();
    store.upsert_peer(&other, &info("Galaxy"), 1).unwrap();
    let owed = |peer: &DeviceId| {
        store
            .unlock_forget_pending(peer)
            .unwrap()
            .into_iter()
            .map(|o| (o.kind, o.user))
            .collect::<Vec<_>>()
    };
    let entry = |kind: &str, user: Option<&str>| (kind.to_owned(), user.map(str::to_owned));
    const A: &str = "S-1-5-21-1-2-3-1001";
    const B: &str = "S-1-5-21-1-2-3-1002";

    store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some(A)).unwrap();
    store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some(A)).unwrap();
    store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some(B)).unwrap();
    store.add_unlock_forget_pending(&phone, FORGET_LINUX, Some("1000")).unwrap();
    store.add_unlock_forget_pending(&other, FORGET_UNLOCK, Some(A)).unwrap();
    assert_eq!(owed(&phone).len(), 3, "once each");
    // An empty user never turns into everyone.
    store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some("")).unwrap();
    assert_eq!(owed(&phone).len(), 3);
    store.clear_unlock_forget_pending_for(&phone, FORGET_UNLOCK, "").unwrap();
    assert_eq!(owed(&phone).len(), 3);

    // Noted again: a new id, so a delivery of the older copy can't remove it.
    let first = store.unlock_forget_pending(&phone).unwrap()[0].clone();
    store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some(A)).unwrap();
    assert!(!store.unlock_forget_pending_has(first.id).unwrap());
    store.remove_unlock_forget_pending(first.id).unwrap();
    assert_eq!(owed(&phone).len(), 3, "the newer copy stays");

    // Everyone replaces single users of that kind, and covers later ones.
    store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, None).unwrap();
    store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some("S-1-5-21-1-2-3-1003")).unwrap();
    assert_eq!(owed(&phone), vec![entry(FORGET_LINUX, Some("1000")), entry(FORGET_UNLOCK, None)]);

    // Enrolling a user again drops what would undo it: that user's and everyone's.
    store.clear_unlock_forget_pending_for(&phone, FORGET_UNLOCK, A).unwrap();
    assert_eq!(owed(&phone), vec![entry(FORGET_LINUX, Some("1000"))]);
    store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some(B)).unwrap();
    store.clear_unlock_forget_pending_for(&phone, FORGET_UNLOCK, A).unwrap();
    assert_eq!(owed(&phone).len(), 2, "another user's stays");

    // Delivered: removed by id, the rest stays.
    let linux = store.unlock_forget_pending(&phone).unwrap()[0].clone();
    assert_eq!((linux.kind.as_str(), linux.user.as_deref()), (FORGET_LINUX, Some("1000")));
    assert!(store.unlock_forget_pending_has(linux.id).unwrap());
    store.remove_unlock_forget_pending(linux.id).unwrap();
    assert_eq!(owed(&phone), vec![entry(FORGET_UNLOCK, Some(B))]);

    // Turned back on: nothing owed. Other devices keep theirs.
    store.clear_unlock_forget_pending(&phone).unwrap();
    assert!(owed(&phone).is_empty());
    assert_eq!(owed(&other).len(), 1);
    // Unpaired: gone with the device.
    store.remove_peer(&other).unwrap();
    assert!(owed(&other).is_empty());
}
