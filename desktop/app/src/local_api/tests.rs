// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

#[test]
fn bearer_tokens_are_read_without_slicing_inside_a_character() {
    assert_eq!(bearer_token("Bearer abc"), Some("abc"));
    assert_eq!(bearer_token("  bearer   abc  "), Some("abc"));
    assert_eq!(bearer_token("123456é"), None);
    assert_eq!(bearer_token("Basic abc"), None);
    assert_eq!(bearer_token("Bear"), None);
}

use super::*;

async fn raw_http_call(addr: SocketAddr, raw_request: &str) -> (u16, Value) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw_request.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();
    let mut resp = String::new();
    stream.read_to_string(&mut resp).await.unwrap();
    let (head, body) = resp.split_once("\r\n\r\n").unwrap();
    let status_line = head.lines().next().unwrap();
    let code: u16 = status_line.split_whitespace().nth(1).unwrap().parse().unwrap();
    let json: Value = serde_json::from_str(body).unwrap();
    (code, json)
}

#[tokio::test]
async fn hello_shows_the_app_knows_the_token() {
    use nectarlink_actions::{hello::api_proof, store::token_hash};
    let token = generate_token().expect("secure random");
    let (addr, mut handle) = start_on_port(0, token.clone()).await.unwrap();
    let nonce = "00112233445566778899aabbccddeeff";
    let hello = |nonce: &str, more: &str| {
        format!("GET /v1/hello?nonce={nonce} HTTP/1.1\r\nHost: 127.0.0.1\r\n{more}\r\n")
    };
    let (code, body) = raw_http_call(addr, &hello(nonce, "")).await;
    assert_eq!(code, 200);
    let proof = api_proof(&token_hash(&token), nonce, addr.port()).unwrap();
    assert_eq!(body, json!({ "ok": true, "proof": proof }));
    let (code, body) = raw_http_call(addr, &hello("0011", "")).await;
    assert_eq!((code, &body["error"]), (400, &json!("invalid_nonce")));
    let (code, body) = raw_http_call(addr, &hello(nonce, "Origin: https://example.org\r\n")).await;
    assert_eq!((code, &body["error"]), (403, &json!("forbidden")));
    handle.stop();
}

#[test]
fn generates_64_hex_char_token_and_persists_api_token_json() {
    let dir = tempfile::tempdir().unwrap();
    let tok = generate_token().expect("secure random");
    assert_eq!(tok.len(), 64);
    assert!(tok.chars().all(|c| c.is_ascii_hexdigit()));

    let created = ensure_token_file(dir.path(), 53320).unwrap();
    assert_eq!(created.port, 53320);
    assert_eq!(created.token.len(), 64);

    let loaded = read_token_file(dir.path()).unwrap();
    assert_eq!(loaded, created);

    // Calling ensure_token_file again preserves the existing token.
    let again = ensure_token_file(dir.path(), 54000).unwrap();
    assert_eq!(again.token, created.token);
    assert_eq!(again.port, 54000);

    remove_token_file(dir.path());
    assert!(read_token_file(dir.path()).is_none());
}

#[tokio::test]
async fn enforces_bearer_auth_blocks_origin_header_and_serves_v1_routes() {
    let token = generate_token().expect("secure random");
    let (addr, mut handle) = start_on_port(0, token.clone()).await.unwrap();

    // 1. Missing Authorization header -> 401 Unauthorized.
    let (code, body) = raw_http_call(addr, "GET /v1/devices HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
    assert_eq!(code, 401);
    assert_eq!(body["ok"], false);
    assert_eq!(body["error"], "unauthorized");

    // 2. Wrong Bearer token -> 401 Unauthorized.
    let (code, body) = raw_http_call(
        addr,
        "GET /v1/devices HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer deadbeef\r\n\r\n",
    )
    .await;
    assert_eq!(code, 401);
    assert_eq!(body["error"], "unauthorized");

    // 3. Request with Origin header (even with valid token) -> 403 Forbidden.
    let (code, body) = raw_http_call(
        addr,
        &format!(
            "GET /v1/devices HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.example\r\nAuthorization: Bearer {token}\r\n\r\n"
        ),
    )
    .await;
    assert_eq!(code, 403);
    assert_eq!(body["ok"], false);
    assert_eq!(body["error"], "forbidden");

    // 4. Valid GET /v1/devices -> 200 OK.
    let (code, body) = raw_http_call(
        addr,
        &format!("GET /v1/devices HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\r\n"),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(body["ok"], true);
    assert!(body["devices"].is_array());
    assert_eq!(body["api"], API_LEVEL);
    assert_eq!(body["privateMessages"], false);
    assert!(body["notificationPolicy"].is_null());

    // 5. Valid POST /v1/clipboard and GET /v1/clipboard -> 200 OK.
    let clip_body = r#"{"text":"hello from local api"}"#;
    let (code, body) = raw_http_call(
        addr,
        &format!(
            "POST /v1/clipboard HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{clip_body}",
            clip_body.len()
        ),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(body["ok"], true);
    assert_eq!(body["sent"], false, "no phone took it");

    let (code, body) = raw_http_call(
        addr,
        &format!("GET /v1/clipboard HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\r\n"),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(body["ok"], true);
    assert_eq!(body["text"], "hello from local api");

    // 6. Notifications and messages stay closed until their own switch is on.
    for path in ["/v1/notifications", "/v1/messages"] {
        let (code, body) = raw_http_call(
            addr,
            &format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\r\n"),
        )
        .await;
        assert_eq!(code, 403, "{path}");
        assert_eq!(body["error"], "not_allowed", "{path}");
    }
    // So do the pages with a phone's messages, calls and photos.
    let post = |path: &str, body: &str| {
        format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    };
    let phone = DeviceId([7; 32]).to_string();
    let page = |page: &str| json!({ "device": phone, "page": page }).to_string();
    for private in ["messages", "calls", "photos"] {
        let (code, body) = raw_http_call(addr, &post("/v1/page", &page(private))).await;
        assert_eq!(code, 403, "{private}");
        assert_eq!(body["error"], "not_allowed", "{private}");
    }
    // And a widget's notifications, and its buttons for one.
    let (code, body) = raw_http_call(
        addr,
        &format!("GET /v1/widget?notifications=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\r\n"),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(body.get("notifications"), Some(&Value::Null), "said, not left out");
    for action in ["dismiss", "reply"] {
        let press = json!({ "action": action, "device": phone, "key": "k" });
        let (code, body) = raw_http_call(addr, &post("/v1/widget", &press.to_string())).await;
        assert_eq!(code, 403, "{action}");
        assert_eq!(body["error"], "not_allowed", "{action}");
    }
    // With it on, they answer (nothing paired in tests), and a device that
    // isn't paired is an error, not every device.
    let off = private_epoch();
    set_private(true);
    let get = |path: &str| {
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\r\n")
    };
    let (code, body) = raw_http_call(addr, &get("/v1/devices")).await;
    assert_eq!(code, 200);
    assert_eq!(body["privateMessages"], true);
    assert_eq!(body["privateReadEpoch"], json!(private_epoch().unwrap().to_string()));
    // Tests have no app state to read hidden apps from, so there is no policy
    // to send; privacy.rs tests the policy itself.
    assert!(body["notificationPolicy"].is_null());
    for private in ["messages", "calls", "photos"] {
        let (code, body) = raw_http_call(addr, &post("/v1/page", &page(private))).await;
        assert_eq!(code, 409, "{private}");
        assert_eq!(body["error"], "unavailable", "{private}");
    }
    let (code, body) = raw_http_call(addr, &get("/v1/notifications?limit=5")).await;
    assert_eq!(code, 200);
    assert_eq!(body["notifications"], json!([]));
    let (_, body) = raw_http_call(addr, &get("/v1/widget?notifications=1")).await;
    assert_eq!(body["notifications"], json!([]));
    let (_, body) = raw_http_call(addr, &get("/v1/widget")).await;
    assert_eq!(body.get("notifications"), None, "only when asked for");
    let (code, body) = raw_http_call(addr, &get("/v1/messages")).await;
    assert_eq!(code, 200);
    assert_eq!(body["unreadTotal"], 0);
    assert_eq!(body["threads"], json!([]));
    let (code, body) = raw_http_call(addr, &get("/v1/messages?device=nobody")).await;
    assert_eq!(code, 404);
    assert_eq!(body["error"], "unknown_device");
    // Off and on again is a new time on: reads from before can tell.
    let on = private_epoch();
    set_private(false);
    assert!(private_epoch().is_none());
    set_private(true);
    assert!(private_epoch().is_some());
    assert_ne!(private_epoch(), on);
    assert_ne!(private_epoch(), off);
    set_private(false);
    assert!(private_epoch().is_none());

    // 7. Ringing and the camera need a phone; without one paired they say so.
    let (code, body) = raw_http_call(addr, &post("/v1/ring", "{}")).await;
    assert_eq!(code, 409);
    assert_eq!(body["error"], "no_device");
    let (code, body) = raw_http_call(addr, &post("/v1/camera", r#"{"mode":"scan"}"#)).await;
    assert_eq!(code, 409);
    assert_eq!(body["error"], "no_device");
    let (code, body) = raw_http_call(addr, &post("/v1/camera", r#"{"mode":"video"}"#)).await;
    assert_eq!(code, 400);
    assert_eq!(body["error"], "invalid_mode");

    // A phone that isn't paired is never swapped for another, and the
    // PC's clipboard stays as it was.
    for (path, payload) in [
        ("/v1/ring", r#"{"device":"not-a-phone"}"#),
        ("/v1/camera", r#"{"device":"not-a-phone"}"#),
        ("/v1/notify", r#"{"device":"not-a-phone","title":"Test"}"#),
        ("/v1/send", r#"{"device":"not-a-phone","url":"https://nectarlink.dev"}"#),
        ("/v1/clipboard", r#"{"device":"not-a-phone","text":"changed"}"#),
    ] {
        let (code, body) = raw_http_call(addr, &post(path, payload)).await;
        assert_eq!(code, 409, "{path}");
        assert_eq!(body["error"], "no_device", "{path}");
    }
    let (_, body) = raw_http_call(addr, &get("/v1/clipboard")).await;
    assert_eq!(body["text"], "hello from local api");

    // The level 2 routes check what they're asked before anything else.
    for (path, payload, error) in [
        ("/v1/session", "{", "invalid_json"),
        ("/v1/type", "{", "invalid_json"),
        ("/v1/phone-toggle", "{", "invalid_json"),
        ("/v1/page", "{", "invalid_json"),
        ("/v1/page-action", "{", "invalid_json"),
    ] {
        let (code, body) = raw_http_call(addr, &post(path, payload)).await;
        assert_eq!(code, 400, "{path}");
        assert_eq!(body["error"], error, "{path}");
    }
    let session = json!({ "device": phone, "kind": "screen", "on": true }).to_string();
    let (code, body) = raw_http_call(addr, &post("/v1/session", &session)).await;
    assert_eq!(code, 409);
    assert_eq!(body["error"], "no_device");
    let (code, body) = raw_http_call(addr, &get("/v1/sessions")).await;
    assert_eq!(code, 200);
    assert_eq!(body["devices"], json!([]));
    let unconfirmed =
        json!({ "device": phone, "action": "dial", "request_id": "http-test-request-0001", "text": "1" });
    let (code, body) = raw_http_call(addr, &post("/v1/page-action", &unconfirmed.to_string())).await;
    assert_eq!(code, 400);
    assert_eq!(body["error"], "invalid_action");
    // A widget's answer has a revision, and an old one is answered at once.
    for path in ["/v1/widget", "/v1/widget?since=0"] {
        let (mut code, mut body) = raw_http_call(addr, &get(path)).await;
        // Another test turning the API on or off meanwhile ends the wait.
        for _ in 0..20 {
            if code != 409 {
                break;
            }
            (code, body) = raw_http_call(addr, &get(path)).await;
        }
        assert_eq!(code, 200, "{path}");
        assert_eq!(body["devices"], json!([]), "{path}");
        assert_eq!(body["revision"].as_str().map(str::len), Some(16), "{path}");
    }
    let (code, body) = raw_http_call(addr, &post("/v1/page", &page("deck"))).await;
    assert_eq!(code, 200);
    assert_eq!(body["complete"], true);

    let notify_body = r#"{"title":"Build finished","body":"0 errors"}"#;
    let (code, body) = raw_http_call(
        addr,
        &format!(
            "POST /v1/notify HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{notify_body}",
            notify_body.len()
        ),
    )
    .await;
    // Nothing went out, and it says so.
    assert_eq!(code, 409);
    assert_eq!(body["error"], "unavailable");

    let send_body = r#"{"url":"https://nectarlink.dev"}"#;
    let (code, body) = raw_http_call(
        addr,
        &format!(
            "POST /v1/send HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{send_body}",
            send_body.len()
        ),
    )
    .await;
    // Nothing went out, and it says so.
    assert_eq!(code, 409);
    assert_eq!(body["error"], "unavailable");

    let (code, body) = raw_http_call(
        addr,
        &format!(
            "GET /v1/timeline?limit=10&q=test HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\r\n"
        ),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(body["ok"], true);
    assert!(body["items"].is_array());

    handle.stop();
}

#[tokio::test]
async fn an_empty_folder_alone_is_nothing_to_send() {
    let dir = tempfile::tempdir().unwrap();
    let payload = |more: Value| {
        let mut body = json!({ "paths": [dir.path()] });
        body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        serde_json::from_value::<SendPayload>(body).unwrap()
    };
    let nothing = (400, "Bad Request", json!({ "ok": false, "error": "nothing_to_send" }));
    assert_eq!(files_to_send(&payload(json!({}))).await.err(), Some(nothing.clone()));
    assert_eq!(files_to_send(&payload(json!({ "text": " ", "url": "" }))).await.err(), Some(nothing));
    // The text or the link still goes.
    for more in [json!({ "text": "notes" }), json!({ "url": "https://nectarlink.org" })] {
        assert_eq!(files_to_send(&payload(more)).await.map(|files| files.len()), Ok(0));
    }
    std::fs::write(dir.path().join("a.txt"), "a").unwrap();
    assert_eq!(files_to_send(&payload(json!({}))).await.map(|files| files.len()), Ok(1));
}

#[test]
fn a_named_phone_is_the_only_one_a_request_goes_to() {
    let work = DeviceId([1; 32]);
    let home = DeviceId([2; 32]);
    let pixel = DeviceId([3; 32]);
    let own = |device, name| Named { device, name, given: false };
    let given = |device, name| Named { device, name, given: true };
    let paired = [own(work, "Work Phone"), own(home, "Home Phone"), own(pixel, "Pixel")];
    let find = |query: &str| match_device(query, paired);
    assert_eq!(find(&home.to_string()), Some(home));
    assert_eq!(find(&format!(" {work} ")), Some(work));
    assert_eq!(find(&home.to_string()[..6]), Some(home));
    assert_eq!(find("home"), Some(home));
    assert_eq!(find("PIXEL"), Some(pixel));
    // Part of two names is neither.
    assert_eq!(find("phone"), None);
    assert_eq!(find("tablet"), None);
    assert_eq!(find(""), None);
    // A well-formed ID that isn't paired isn't a phone to send to.
    assert_eq!(find(&DeviceId([9; 32]).to_string()), None);
    // A phone that calls itself what a script calls another one doesn't get its requests.
    let pixels = [own(pixel, "Pixel"), own(home, "Pixel 9")];
    assert_eq!(match_device("pixel", pixels), None);
    assert_eq!(match_device("pixel 9", pixels), Some(home));
    // A whole name the user gave wins over the same words in another.
    let chosen = [own(work, "SM-S911B"), given(work, "Pixel"), own(home, "Pixel 9"), own(pixel, "pixel")];
    assert_eq!(match_device("pixel", chosen), Some(work));
    assert_eq!(match_device("pixel", [given(work, "Pixel"), given(home, "Pixel")]), None);
    // The name the user gave a phone finds it, and so does its own.
    let renamed = [own(pixel, "SM-S911B"), given(pixel, "Mum's phone"), own(home, "Pixel 9")];
    assert_eq!(match_device("mum's phone", renamed), Some(pixel));
    assert_eq!(match_device("SM-S911B", renamed), Some(pixel));
    let alike = [own(pixel, "Pixel"), given(pixel, "Mum's Pixel")];
    assert_eq!(match_device("pix", alike), Some(pixel), "two names of one phone");
}

fn timeline_entry(kind: nectarlink_core::TimelineKind) -> nectarlink_core::TimelineEntry {
    nectarlink_core::TimelineEntry {
        id: 1,
        kind,
        device_id: DeviceId([1; 32]),
        device_name: "Pixel".into(),
        incoming: true,
        timestamp: 1,
        title: String::new(),
        detail: String::new(),
        target: String::new(),
        size_bytes: 0,
        duration_secs: 0,
        ref_id: None,
        clip_available: false,
    }
}

#[test]
fn notes_and_photos_stay_out_of_the_timeline_until_private_reads_are_on() {
    use nectarlink_core::{TimelineEntry, TimelineKind, TimelinePage};
    let kinds = [
        TimelineKind::Message,
        TimelineKind::Photo,
        TimelineKind::File,
        TimelineKind::Message,
        TimelineKind::Link,
        TimelineKind::File,
    ];
    let entries: Vec<TimelineEntry> = kinds.iter().map(|kind| timeline_entry(*kind)).collect();
    let page = |offset: u32| {
        let rest = &entries[offset as usize..];
        Some(TimelinePage {
            entries: rest.iter().take(2).cloned().collect(),
            total: entries.len() as u32,
            has_more: rest.len() > 2,
        })
    };
    let kinds_of = |found: Vec<TimelineEntry>| found.iter().map(|e| e.kind).collect::<Vec<_>>();
    assert_eq!(kinds_of(timeline_entries(2, false, page)), [TimelineKind::File, TimelineKind::Link]);
    assert_eq!(kinds_of(timeline_entries(2, true, page)), [TimelineKind::Message, TimelineKind::Photo]);
    assert_eq!(timeline_entries(20, false, page).len(), 3);
}

#[test]
fn requests_take_device_ids_as_the_api_writes_them() {
    #[derive(Debug, Deserialize)]
    struct Named {
        #[serde(deserialize_with = "device_id")]
        device: DeviceId,
    }
    let id = DeviceId([7; 32]);
    let named: Named = serde_json::from_value(json!({ "device": id.to_string() })).unwrap();
    assert_eq!(named.device, id);
    assert!(serde_json::from_value::<Named>(json!({ "device": "Pixel" })).is_err());
    assert!(serde_json::from_value::<Named>(json!({ "device": id })).is_err());
}

#[test]
fn ringing_starts_unless_told_to_stop() {
    assert!(RingPayload::default().on);
    assert!(serde_json::from_str::<RingPayload>("{}").unwrap().on);
    let stop: RingPayload = serde_json::from_str(r#"{"device":"Pixel","on":false}"#).unwrap();
    assert!(!stop.on);
    assert_eq!(stop.device.as_deref(), Some("Pixel"));
    assert!(serde_json::from_str::<RingPayload>(r#"{"on":"false"}"#).is_err());
}

#[test]
fn a_charge_estimate_shows_only_while_charging() {
    let mut battery = nectarlink_core::Battery {
        level: 42,
        charging: true,
        full_in: Some(75),
        plugged: None,
        cell_bars: None,
        cell_type: None,
        wifi_bars: None,
        unplug_at: None,
        plug_in_at: None,
        saver: false,
    };
    assert_eq!(battery_json(&battery), json!({ "level": 42, "charging": true, "fullInMinutes": 75 }));
    for (charging, full_in) in [(false, Some(75)), (true, None), (true, Some(0))] {
        battery.charging = charging;
        battery.full_in = full_in;
        assert!(battery_json(&battery)["fullInMinutes"].is_null());
    }
}

#[tokio::test]
async fn pending_starts_respect_immediate_stop_port_changes_and_same_port_restart() {
    let dir = tempfile::tempdir().unwrap();
    let free_port = || async {
        let l = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        l.local_addr().unwrap().port()
    };
    let port_a = free_port().await;
    let port_b = free_port().await;

    // 1. Immediate stop invalidates a pending start before it publishes.
    let gen_stopped = begin_start(dir.path(), port_a).expect("initial start");
    stop();
    finish_start(dir.path().to_path_buf(), port_a, gen_stopped).await;
    assert!(read_token_file(dir.path()).is_none());
    assert!(running_slot().lock().unwrap_or_else(|e| e.into_inner()).handle.is_none());

    // 2. Rapid port change: newer port wins even if older start task finishes afterwards.
    let gen_a = begin_start(dir.path(), port_a).expect("start port_a");
    let gen_b = begin_start(dir.path(), port_b).expect("start port_b");
    finish_start(dir.path().to_path_buf(), port_b, gen_b).await;
    finish_start(dir.path().to_path_buf(), port_a, gen_a).await;
    let token = read_token_file(dir.path()).expect("token for port_b");
    assert_eq!(token.port, port_b);
    assert_eq!(
        running_slot().lock().unwrap_or_else(|e| e.into_inner()).handle.as_ref().map(|h| h.port),
        Some(port_b)
    );
    // Same-port start short-circuits while already running with valid token file.
    assert!(begin_start(dir.path(), port_b).is_none());

    // 3. Same-port stop + restart waits for previous listener shutdown and rebinds cleanly.
    stop();
    let gen_re = begin_start(dir.path(), port_b).expect("same-port restart");
    finish_start(dir.path().to_path_buf(), port_b, gen_re).await;
    let restarted = read_token_file(dir.path()).expect("restarted token");
    assert_eq!(restarted.port, port_b);
    assert_eq!(restarted.token, token.token, "tools may have kept it");
    assert_eq!(state(), ApiState::Listening);
    assert_eq!(
        running_slot().lock().unwrap_or_else(|e| e.into_inner()).handle.as_ref().map(|h| h.port),
        Some(port_b)
    );

    // 4. Another program has the port: Settings can say so, and no token is left for it.
    let other = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let taken = other.local_addr().unwrap().port();
    let gen_taken = begin_start(dir.path(), taken).expect("start on a taken port");
    assert_eq!(state(), ApiState::Starting);
    finish_start(dir.path().to_path_buf(), taken, gen_taken).await;
    assert_eq!(state(), ApiState::PortTaken);
    assert!(read_token_file(dir.path()).is_none());
    drop(other);
    let gen_free = begin_start(dir.path(), taken).expect("start once it's free");
    finish_start(dir.path().to_path_buf(), taken, gen_free).await;
    let fresh = read_token_file(dir.path()).expect("a new token");
    assert_ne!(fresh.token, token.token, "whoever had the port may know the old one");

    disable_and_remove_token(dir.path());
    drain_stopping().await;
    assert!(read_token_file(dir.path()).is_none());
    assert_eq!(state(), ApiState::Off);
}

/// Every route the API answers, by method and path. Routes only ever get
/// added within `/v1` (docs/api.md), so a change here is a change to the API.
const ROUTES: [(&str, &str); 19] = [
    ("GET", "/v1/devices"),
    ("POST", "/v1/send"),
    ("GET", "/v1/clipboard"),
    ("POST", "/v1/clipboard"),
    ("POST", "/v1/notify"),
    ("POST", "/v1/ring"),
    ("POST", "/v1/play-on-phone"),
    ("POST", "/v1/camera"),
    ("GET", "/v1/timeline"),
    ("GET", "/v1/notifications"),
    ("GET", "/v1/messages"),
    ("GET", "/v1/sessions"),
    ("POST", "/v1/session"),
    ("POST", "/v1/type"),
    ("POST", "/v1/phone-toggle"),
    ("POST", "/v1/page"),
    ("POST", "/v1/page-action"),
    ("GET", "/v1/widget"),
    ("POST", "/v1/widget"),
];

#[tokio::test]
async fn every_route_answers_and_nothing_else_does() {
    assert_eq!(API_LEVEL, 4);
    assert_eq!(DEFAULT_PORT, 53320);
    assert_eq!(TOKEN_FILE_NAME, "api-token.json");

    let request = |method: &str, path: &str, body: &[u8]| HttpRequest {
        method: method.into(),
        path: path.into(),
        query: HashMap::new(),
        headers: HashMap::new(),
        body: body.to_vec(),
    };
    let not_found = || (404, "Not Found", json!({ "ok": false, "error": "not_found" }));
    let invalid_json = (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" }));
    for (method, path) in ROUTES {
        // Every POST route reads its body first, so a body that isn't JSON
        // is answered the same way before anything else is looked at.
        let answer = route_request(request(method, path, b"{")).await;
        if method == "POST" {
            assert_eq!(answer, invalid_json, "{method} {path}");
        } else {
            assert_ne!(answer, not_found(), "{method} {path}");
        }
    }

    // Another method on a route's path, or a path close to one, isn't a route.
    let paths: std::collections::BTreeSet<&str> = ROUTES.iter().map(|(_, path)| *path).collect();
    for path in paths {
        for method in ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "get", "post"] {
            if !ROUTES.contains(&(method, path)) {
                let answer = route_request(request(method, path, b"{}")).await;
                assert_eq!(answer, not_found(), "{method} {path}");
            }
        }
    }
    for path in ["/", "/v1", "/v1/", "/v1/devices/", "/V1/devices", "/v2/devices", "/v1/device", "/devices"] {
        let answer = route_request(request("GET", path, b"")).await;
        assert_eq!(answer, not_found(), "GET {path}");
    }
}
