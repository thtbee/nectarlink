// SPDX-License-Identifier: MPL-2.0
//! A golden copy of every action agents can use (`registry.json`): its ID and
//! tool name, words, permission, risk, confirmation and JSON schemas, as the
//! gateway, the MCP server and the CLI offer them, plus the scopes and the
//! presets. A change to it is a change to the agent API. After an intended
//! change, run the test with `NECTARLINK_BLESS=1` to rewrite the file.

use std::path::PathBuf;

use nectarlink_actions::{ActionDef, Scope, Toolset, registry};
use serde_json::{Value, json};

fn action_json(a: &ActionDef) -> Value {
    json!({
        "id": a.id,
        "tool": a.tool_name(),
        "title": a.title,
        "description": a.description,
        "toolset": a.toolset.as_str(),
        "scope": a.scope.as_str(),
        "access": a.access.as_str(),
        "grant": a.grant().to_text(),
        "risk": format!("{:?}", a.risk),
        "confirm": a.confirm.as_str(),
        "rate": format!("{:?}", a.rate),
        "target": format!("{:?}", a.target),
        "tainted": a.tainted,
        "idempotent": a.idempotent,
        "openWorld": a.open_world,
        "readOnlyHint": a.read_only_hint(),
        "destructiveHint": a.destructive_hint(),
        "input": (a.input)(),
        "output": (a.output)(),
    })
}

fn registry_json() -> Value {
    json!({
        "server": nectarlink_actions::SERVER,
        "toolsets": Toolset::ALL.map(Toolset::as_str),
        "scopes": Scope::ALL.map(|s| json!({ "scope": s.as_str(), "deviceToggle": s.device_toggle() })),
        "presets": {
            "readOnly": nectarlink_actions::preset_read_only(),
            "everyday": nectarlink_actions::preset_everyday(),
        },
        "actions": registry::all().iter().map(action_json).collect::<Vec<_>>(),
    })
}

fn ids(registry: &Value) -> Vec<&str> {
    registry["actions"]
        .as_array()
        .expect("actions")
        .iter()
        .map(|a| a["id"].as_str().expect("an id"))
        .collect()
}

#[test]
fn the_registry_matches_its_golden_copy() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/it/registry.json");
    let now = registry_json();
    if std::env::var_os("NECTARLINK_BLESS").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(&now).unwrap() + "\n").unwrap();
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();

    // Piece by piece first, so a failure names what changed.
    assert_eq!(ids(&now), ids(&golden), "the action IDs or their order changed");
    for (now, golden) in now["actions"].as_array().unwrap().iter().zip(golden["actions"].as_array().unwrap())
    {
        assert_eq!(now, golden, "{} changed", now["id"]);
    }
    for key in ["server", "toolsets", "scopes", "presets"] {
        assert_eq!(now[key], golden[key], "{key} changed");
    }
    assert_eq!(now, golden);
}
