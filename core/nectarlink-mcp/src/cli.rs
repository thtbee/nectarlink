// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `mcp`, `do`, `actions` and `events`: an AI agent's
//! way into the running NectarLink app. These never start a node of their
//! own; the app checks every call (docs/agents/README.md).

use std::time::Duration;

use crate::{AppClient, Mode, client::app_dir};
use anyhow::Result;
use serde_json::{Value, json};

/// Exit codes for `nectarlink do`, so scripts can tell what happened.
fn exit_code(reply: &Value) -> i32 {
    if reply.get("ok").and_then(Value::as_bool) == Some(true) {
        return 0;
    }
    match reply.pointer("/error/code").and_then(Value::as_str).unwrap_or("") {
        "APP_NOT_RUNNING" | "AGENT_ACCESS_OFF" | "APP_NOT_READY" => 3,
        "UNAUTHENTICATED" | "CLIENT_PAUSED" | "SCOPE_DENIED" | "READ_ONLY" | "DENIED"
        | "DEVICE_NOT_ALLOWED" => 4,
        "CONFIRM_DENIED" | "CONFIRM_TIMEOUT" | "CONFIRMATION_PENDING" => 5,
        "RATE_LIMITED" => 6,
        "DEVICE_OFFLINE" | "UNSUPPORTED" => 7,
        "INVALID_ARGUMENTS" | "UNKNOWN_ACTION" | "DEVICE_AMBIGUOUS" | "DEVICE_NOT_FOUND" => 2,
        _ => 1,
    }
}

fn connect(agent: &str, channel: &str) -> Result<AppClient, Value> {
    let dir = app_dir().ok_or_else(|| json!({ "ok": false, "error": { "code": "APP_NOT_RUNNING", "message": "No data folder for NectarLink on this PC." } }))?;
    AppClient::connect(&dir, agent, channel).map_err(|e| e.to_json())
}

/// `nectarlink mcp`: serves MCP on stdin and stdout.
pub async fn mcp(agent: &str, dispatch: bool, toolsets: &[String]) -> Result<i32> {
    let agent = agent.to_owned();
    let connect: crate::Connect = std::sync::Arc::new(move || match app_dir() {
        Some(d) => AppClient::connect(&d, &agent, "mcp-stdio"),
        None => Err(crate::ClientError::AppNotRunning),
    });
    let mode = if dispatch { Mode::Dispatch } else { Mode::Tools };
    crate::serve_stdio(connect, mode, toolsets.to_vec()).await?;
    Ok(0)
}

/// `nectarlink do <action>`: runs one action and prints the JSON answer.
pub async fn run(
    agent: &str,
    action: &str,
    args: Option<&str>,
    device: Option<&str>,
    pretty: bool,
) -> Result<i32> {
    let reply = match connect(agent, "cli") {
        Err(e) => e,
        Ok(client) => {
            let mut args = match args {
                Some(text) => match serde_json::from_str::<Value>(text) {
                    Ok(v @ Value::Object(_)) => v,
                    _ => {
                        let e = json!({ "ok": false, "error": { "code": "INVALID_ARGUMENTS", "message": "--args must be a JSON object." } });
                        print(&e, pretty)?;
                        return Ok(2);
                    }
                },
                None => json!({}),
            };
            if let (Some(d), Some(map)) = (device, args.as_object_mut()) {
                map.insert("device".into(), json!(d));
            }
            client.call(action, args).await.unwrap_or_else(|e| e)
        }
    };
    print(&reply, pretty)?;
    Ok(exit_code(&reply))
}

/// `nectarlink actions`: what this agent may do.
pub async fn list(agent: &str, pretty: bool) -> Result<i32> {
    let reply = match connect(agent, "cli") {
        Err(e) => e,
        Ok(client) => match client.actions().await {
            Ok(list) => json!({ "ok": true, "result": { "actions": list.iter().map(|a| json!({
                "id": a["id"], "title": a["title"], "description": a["description"], "confirm": a["confirm"],
                "input_schema": a["input_schema"],
            })).collect::<Vec<_>>() } }),
            Err(e) => e,
        },
    };
    print(&reply, pretty)?;
    Ok(exit_code(&reply))
}

/// `nectarlink events`: prints events as JSON lines, following them until
/// stopped (or once with `once`). Waits again after a dropped connection.
pub async fn events(agent: &str, kinds: &[String], since: Option<u64>, once: bool) -> Result<i32> {
    let mut client = match connect(agent, "cli") {
        Ok(c) => c,
        Err(e) => {
            print(&e, false)?;
            return Ok(exit_code(&e));
        }
    };
    let mut cursor = since;
    loop {
        let mut args = json!({ "wait_s": if once { 0 } else { 45 }, "limit": 100 });
        if let Some(c) = cursor {
            args["since"] = json!(c);
        }
        if !kinds.is_empty() {
            args["kinds"] = json!(kinds);
        }
        let reply = match client.call("events.wait", args).await {
            Ok(r) => r,
            Err(e) => {
                if once {
                    print(&e, false)?;
                    return Ok(exit_code(&e));
                }
                // The app may be restarting, perhaps on another port.
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                if let Ok(found) = connect(agent, "cli") {
                    client = found;
                }
                continue;
            }
        };
        if reply.get("ok").and_then(Value::as_bool) != Some(true) {
            if let Some(wait) = retry_after(&reply).filter(|_| !once) {
                tokio::time::sleep(wait).await;
                continue;
            }
            print(&reply, false)?;
            return Ok(exit_code(&reply));
        }
        let result = &reply["result"];
        if result.get("missed_some").and_then(Value::as_bool) == Some(true) {
            eprintln!("Some older events were dropped before they could be read.");
        }
        let events = result.get("events").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        for e in events {
            print(e, false)?;
        }
        cursor = result.get("next_since").and_then(Value::as_u64).or(cursor);
        if once {
            return Ok(0);
        }
        // A phone that posts several a second: take them together, so following
        // them stays inside the limit on calls.
        if !events.is_empty() {
            tokio::time::sleep(GATHER).await;
        }
    }
}

/// How long to let events gather after an answer that had some: at most 100
/// calls a minute, of the 120 reads an agent may make.
const GATHER: Duration = Duration::from_millis(600);

/// How long to wait before asking again after a passing error: as long as the
/// app says, or a few seconds. `None` when asking again won't help.
fn retry_after(reply: &Value) -> Option<Duration> {
    let error = reply.get("error")?;
    if error.get("retryable").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let ms = error.pointer("/details/retry_after_ms").and_then(Value::as_u64).unwrap_or(3_000);
    Some(Duration::from_millis(ms.clamp(100, 60_000)))
}

/// Prints one line of JSON. Whoever reads it may stop (`| head -1`): that ends
/// the command quietly.
pub(crate) fn print(v: &Value, pretty: bool) -> Result<()> {
    use std::io::Write;
    let text = if pretty { serde_json::to_string_pretty(v) } else { serde_json::to_string(v) };
    let mut out = std::io::stdout().lock();
    match writeln!(out, "{}", text.unwrap_or_default()).and_then(|()| out.flush()) {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => std::process::exit(0),
        written => Ok(written?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passing_error_is_waited_out() {
        let limited = json!({ "ok": false, "error": { "code": "RATE_LIMITED", "retryable": true,
            "details": { "retry_after_ms": 1_500 } } });
        assert_eq!(retry_after(&limited), Some(Duration::from_millis(1_500)));
        let starting = json!({ "ok": false, "error": { "code": "APP_NOT_READY", "retryable": true } });
        assert_eq!(retry_after(&starting), Some(Duration::from_secs(3)));
        let denied = json!({ "ok": false, "error": { "code": "SCOPE_DENIED", "retryable": false } });
        assert_eq!(retry_after(&denied), None);
    }

    #[test]
    fn exit_codes_say_what_happened() {
        assert_eq!(exit_code(&json!({ "ok": true, "result": {} })), 0);
        assert_eq!(exit_code(&json!({ "ok": false, "error": { "code": "CONFIRM_DENIED" } })), 5);
        assert_eq!(exit_code(&json!({ "ok": false, "error": { "code": "SCOPE_DENIED" } })), 4);
        assert_eq!(exit_code(&json!({ "ok": false, "error": { "code": "APP_NOT_RUNNING" } })), 3);
        assert_eq!(exit_code(&json!({ "ok": false, "error": { "code": "WHATEVER" } })), 1);
    }
}
