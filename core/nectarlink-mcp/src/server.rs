// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The MCP server agents start over stdio (`nectarlink mcp --agent <name>`).
//! Tools are the app's actions; with `Mode::Dispatch` there are only three
//! (search, describe, run), for clients that cap how many tools they load.

use std::{
    borrow::Cow,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rmcp::{
    ErrorData, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
        ListResourceTemplatesResult, ListResourcesResult, ListToolsResult, PaginatedRequestParams,
        ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource, ResourceContents,
        ResourceTemplate, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
    },
    service::{RequestContext, RoleServer},
};
use serde_json::{Map, Value, json};

use crate::{AppClient, INSTRUCTIONS, client::ClientError, resources};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// One tool per action.
    Tools,
    /// Three tools that reach every action.
    Dispatch,
}

/// Finds the running app and the agent's token. The server asks again for
/// every call, so an app opened, restarted on another port, or given agent
/// access after the agent started is reached without restarting the agent.
pub type Connect = Arc<dyn Fn() -> Result<AppClient, ClientError> + Send + Sync>;

/// The groups of tools `--toolsets` takes (`Toolset` in `nectarlink-actions`).
const TOOLSETS: [&str; 13] = [
    "core",
    "notifications",
    "messages",
    "calls",
    "clipboard",
    "files",
    "media",
    "pc",
    "phone",
    "photos",
    "storage",
    "mirror",
    "deck",
];

/// The one tool there is while NectarLink can't be reached: it says why.
const STATUS_TOOL: &str = "nectarlink_status";
/// How often to look for the app while it can't be reached.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// Refuses a name that isn't a toolset: it would leave the agent without tools
/// and without a reason.
fn check_toolsets(toolsets: &[String]) -> anyhow::Result<()> {
    if let Some(unknown) = toolsets.iter().find(|t| !TOOLSETS.contains(&t.as_str())) {
        anyhow::bail!("There's no toolset named {unknown:?}. Toolsets: {}", TOOLSETS.join(", "));
    }
    Ok(())
}

/// Serves MCP on stdin and stdout until the client goes away.
pub async fn serve_stdio(connect: Connect, mode: Mode, toolsets: Vec<String>) -> anyhow::Result<()> {
    check_toolsets(&toolsets)?;
    let server = Server { connect, mode, toolsets, looking: Arc::default() };
    let running = server.serve(rmcp::transport::stdio()).await?;
    running.waiting().await?;
    Ok(())
}

#[derive(Clone)]
struct Server {
    connect: Connect,
    mode: Mode,
    toolsets: Vec<String>,
    /// Something is waiting for the app, to say the tools changed.
    looking: Arc<AtomicBool>,
}

impl Server {
    /// The app's actions for this agent; nothing when it can't be reached.
    async fn actions(&self) -> Vec<Value> {
        self.reachable_actions().await.unwrap_or_default()
    }

    /// The app's actions for this agent, or the answer that says why there are none.
    async fn reachable_actions(&self) -> Result<Vec<Value>, Value> {
        let list = (self.connect)().map_err(|e| e.to_json())?.actions().await?;
        Ok(list.into_iter().filter(|a| self.in_toolsets(a)).collect())
    }

    fn in_toolsets(&self, action: &Value) -> bool {
        self.toolsets.is_empty()
            || action
                .get("toolset")
                .and_then(Value::as_str)
                .is_some_and(|t| self.toolsets.iter().any(|s| s == t))
    }

    /// Looks for the app until it answers, then calls `found`: most clients ask
    /// for the tools once, and would keep an empty list until they restart.
    /// Only one of these runs at a time.
    fn look_for_app<F>(&self, every: Duration, found: impl FnOnce() -> F + Send + 'static)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        if self.looking.swap(true, Ordering::AcqRel) {
            return;
        }
        let server = self.clone();
        tokio::spawn(async move {
            while server.reachable_actions().await.is_err() {
                tokio::time::sleep(every).await;
            }
            server.looking.store(false, Ordering::Release);
            found().await;
        });
    }

    /// Why there's nothing to use yet, for [`STATUS_TOOL`].
    async fn status(&self) -> CallToolResult {
        match self.reachable_actions().await {
            Err(why) => to_result(why),
            Ok(actions) => to_result(json!({ "ok": true, "result": {
                "running": true,
                "actions": actions.len(),
                "note": "NectarLink is running. Ask for the list of tools again, or restart this agent, to use it.",
            } })),
        }
    }

    /// The ids of the actions this agent may use.
    async fn allowed_actions(&self) -> Vec<String> {
        self.actions()
            .await
            .iter()
            .filter_map(|a| a.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect()
    }

    async fn run(&self, action: &str, args: Value) -> CallToolResult {
        // Limited to some toolsets, the others aren't there at all, listed or not.
        if !self.toolsets.is_empty() {
            match self.reachable_actions().await {
                Err(why) => return to_result(why),
                Ok(list) if !list.iter().any(|a| a["id"] == action || a["tool"] == action) => {
                    return to_result(json!({ "ok": false, "error": { "code": "UNKNOWN_ACTION",
                        "message": "That action isn't in the toolsets this agent was started with." } }));
                }
                Ok(_) => {}
            }
        }
        let reply = match (self.connect)() {
            Ok(c) => c.call(action, args).await.unwrap_or_else(|e| e),
            Err(e) => e.to_json(),
        };
        to_result(reply)
    }
}

/// Takes the pictures out of an answer (`_images: [{ mime, data }]`, base64).
fn take_images(result: &mut Value) -> Vec<ContentBlock> {
    let Some(Value::Array(images)) = result.as_object_mut().and_then(|m| m.remove("_images")) else {
        return Vec::new();
    };
    images
        .into_iter()
        .filter_map(|i| {
            let data = i.get("data")?.as_str()?.to_owned();
            let mime = i.get("mime")?.as_str()?.to_owned();
            Some(ContentBlock::image(data, mime))
        })
        .collect()
}

/// The app's answer as a tool result: the JSON as structured content and as
/// text, pictures as images, marked as an error when it is one.
fn to_result(reply: Value) -> CallToolResult {
    if reply.get("ok").and_then(Value::as_bool) == Some(true) {
        let mut result = reply.get("result").cloned().unwrap_or(Value::Null);
        let images = take_images(&mut result);
        // Compact: the agent pays for every space it reads.
        let mut content = vec![ContentBlock::text(result.to_string())];
        content.extend(images);
        let mut r = CallToolResult::success(content);
        if result.is_object() {
            r.structured_content = Some(result);
        }
        r
    } else {
        let error = reply.get("error").cloned().unwrap_or(reply);
        let mut text = error.get("message").and_then(Value::as_str).unwrap_or("It didn't work.").to_owned();
        if let Some(code) = error.get("code").and_then(Value::as_str) {
            text = format!("{code}: {text}");
        }
        if let Some(what) = error.get("user_action").and_then(Value::as_str) {
            text.push_str(&format!("\nWhat the user can do: {what}"));
        }
        if let Some(details) = error.get("details") {
            text.push_str(&format!("\n{details}"));
        }
        let mut r = CallToolResult::error(vec![ContentBlock::text(text)]);
        r.structured_content = Some(json!({ "error": error }));
        r
    }
}

/// An action's input schema as a tool's; `asks`: the action may wait for the user.
fn schema(v: Option<&Value>, asks: bool) -> Arc<Map<String, Value>> {
    let mut map = v.and_then(Value::as_object).cloned().unwrap_or_default();
    // Clients only need the shape; the draft marker and the title confuse some.
    map.remove("$schema");
    map.remove("title");
    map.entry("type").or_insert(json!("object"));
    // An action that asks the user can take back a pending approval, also one
    // without arguments of its own.
    if asks && let Value::Object(props) = map.entry("properties").or_insert_with(|| json!({})) {
        props.insert(
            "confirmation_id".into(),
            json!({ "type": "string", "description": "Only to pick up a request still waiting for the user (from a CONFIRMATION_PENDING answer)." }),
        );
    }
    Arc::new(map)
}

fn tool_for(a: &Value) -> Option<Tool> {
    let name = a.get("tool")?.as_str()?.to_owned();
    let description = a.get("description").and_then(Value::as_str).unwrap_or("").to_owned();
    let asks = a.get("confirm").and_then(Value::as_str) != Some("never");
    let mut tool = Tool::new(Cow::Owned(name), Cow::Owned(description), schema(a.get("input_schema"), asks));
    tool.title = a.get("title").and_then(Value::as_str).map(str::to_owned);
    let flag = |k: &str| a.get(k).and_then(Value::as_bool);
    tool.annotations = Some(ToolAnnotations::from_raw(
        tool.title.clone(),
        flag("read_only"),
        flag("destructive"),
        flag("idempotent"),
        flag("open_world"),
    ));
    Some(tool)
}

fn status_tool() -> Tool {
    let input = json!({ "type": "object", "properties": {} });
    let mut tool = Tool::new(
        Cow::Borrowed(STATUS_TOOL),
        Cow::Borrowed(
            "NectarLink can't be reached right now. Says why, and what the user can do. Its other tools appear once it's there.",
        ),
        Arc::new(input.as_object().cloned().unwrap_or_default()),
    );
    tool.annotations =
        Some(ToolAnnotations::from_raw(None, Some(true), Some(false), Some(true), Some(false)));
    tool
}

fn dispatch_tools() -> Vec<Tool> {
    let search = json!({ "type": "object", "properties": {
        "query": { "type": "string", "description": "Words to look for, like 'text message' or 'notifications'." },
        "toolset": { "type": "string" } } });
    let describe = json!({ "type": "object", "required": ["id"], "properties": {
        "id": { "type": "string", "description": "An action id from actions_search, like sms.send." } } });
    let run = json!({ "type": "object", "required": ["id"], "properties": {
        "id": { "type": "string" },
        "args": { "type": "object", "description": "The action's arguments, as action_describe shows them." } } });
    let make = |name: &'static str, desc: &'static str, s: Value, read_only: bool| {
        let mut t = Tool::new(
            Cow::Borrowed(name),
            Cow::Borrowed(desc),
            Arc::new(s.as_object().cloned().unwrap_or_default()),
        );
        t.annotations = Some(ToolAnnotations::from_raw(
            None,
            Some(read_only),
            Some(!read_only),
            Some(false),
            Some(!read_only),
        ));
        t
    };
    vec![
        make(
            "actions_search",
            "Lists what you may do on the user's phone and PC through NectarLink. Start here.",
            search,
            true,
        ),
        make("action_describe", "Shows one action's arguments.", describe, true),
        make(
            "action_run",
            "Runs an action through NectarLink. Sensitive ones wait for the user to approve them.",
            run,
            false,
        ),
    ]
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_tool_list_changed()
            .enable_resources()
            .build();
        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new("nectarlink", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = match self.mode {
            Mode::Dispatch => dispatch_tools(),
            Mode::Tools => match self.reachable_actions().await {
                Ok(actions) => actions.iter().filter_map(tool_for).collect(),
                Err(_) => {
                    let peer = context.peer.clone();
                    self.look_for_app(LOOK_EVERY, || async move {
                        // A client that has gone away meanwhile has no use for it.
                        let _ = peer.notify_tool_list_changed().await;
                    });
                    vec![status_tool()]
                }
            },
        };
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let allowed = self.allowed_actions().await;
        let list = resources::FIXED
            .iter()
            .filter(|f| allowed.iter().any(|a| a == f.action))
            .map(|f| Resource::new(f.uri, f.name).with_title(f.title).with_mime_type("application/json"))
            .collect();
        Ok(ListResourcesResult::with_all_items(list))
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, ErrorData> {
        let allowed = self.allowed_actions().await;
        let list = resources::PER_DEVICE
            .iter()
            .filter(|p| allowed.iter().any(|a| a == p.action))
            .map(|p| {
                ResourceTemplate::new(p.template, p.name)
                    .with_title(p.title)
                    .with_description("{device} is a device id or name from nectarlink://devices.")
                    .with_mime_type("application/json")
            })
            .collect();
        Ok(ListResourceTemplatesResult::with_all_items(list))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let Some((action, args)) = resources::resolve(&request.uri) else {
            return Err(ErrorData::resource_not_found("No such NectarLink resource.", None));
        };
        let reply = match (self.connect)() {
            Ok(c) => c.call(action, args).await.unwrap_or_else(|e| e),
            Err(e) => e.to_json(),
        };
        if reply.get("ok").and_then(Value::as_bool) != Some(true) {
            let error = reply.get("error").cloned().unwrap_or(reply);
            let message =
                error.get("message").and_then(Value::as_str).unwrap_or("It didn't work.").to_owned();
            return Err(ErrorData::invalid_params(message, Some(json!({ "error": error }))));
        }
        let result = reply.get("result").cloned().unwrap_or(Value::Null);
        let text = ResourceContents::text(result.to_string(), request.uri).with_mime_type("application/json");
        Ok(ReadResourceResult::new(vec![text]).into())
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let args = request.arguments.map(Value::Object).unwrap_or(Value::Null);
        let result = match (self.mode, request.name.as_ref()) {
            (Mode::Dispatch, "actions_search") => {
                let query = args.get("query").and_then(Value::as_str).unwrap_or("").to_lowercase();
                let toolset = args.get("toolset").and_then(Value::as_str);
                let found: Vec<Value> = self
                    .actions()
                    .await
                    .into_iter()
                    .filter(|a| toolset.is_none_or(|t| a.get("toolset").and_then(Value::as_str) == Some(t)))
                    .filter(|a| {
                        query.is_empty()
                            || ["id", "title", "description"].iter().any(|k| {
                                a.get(*k).and_then(Value::as_str).is_some_and(|s| s.to_lowercase().contains(&query))
                            })
                    })
                    .map(|a| json!({ "id": a["id"], "title": a["title"], "description": a["description"], "confirm": a["confirm"] }))
                    .collect();
                to_result(json!({ "ok": true, "result": { "actions": found } }))
            }
            (Mode::Dispatch, "action_describe") => {
                let id = args.get("id").and_then(Value::as_str).unwrap_or("");
                match self.actions().await.into_iter().find(|a| a["id"] == id || a["tool"] == id) {
                    Some(a) => to_result(json!({ "ok": true, "result": a })),
                    None => to_result(
                        json!({ "ok": false, "error": { "code": "UNKNOWN_ACTION", "message": "No such action for this agent. Use actions_search." } }),
                    ),
                }
            }
            (Mode::Dispatch, "action_run") => {
                let id = args.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
                self.run(&id, args.get("args").cloned().unwrap_or(Value::Null)).await
            }
            (Mode::Tools, STATUS_TOOL) => self.status().await,
            (_, name) => self.run(name, args).await,
        };
        Ok(result.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// The app, for one call by the agent with `token`: shows it's the app, then
    /// answers with `body`.
    async fn answer_once(listener: tokio::net::TcpListener, token: &'static str, body: &'static str) {
        let port = listener.local_addr().unwrap().port();
        answer(&listener, |request| {
            let nonce = request.split("&nonce=").nth(1).unwrap().split(' ').next().unwrap();
            json!({ "ok": true, "result": { "proof": crate::client::app_proof(token, nonce, port) } })
                .to_string()
        })
        .await;
        answer(&listener, |_| body.to_owned()).await;
    }

    /// Answers one request on `listener`, after reading all of it.
    async fn answer(listener: &tokio::net::TcpListener, body: impl FnOnce(&str) -> String) {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = stream.read(&mut chunk).await.unwrap();
            request.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&request);
            if let Some((head, rest)) = text.split_once("\r\n\r\n") {
                let length = head
                    .lines()
                    .find_map(|l| l.strip_prefix("Content-Length: "))
                    .and_then(|l| l.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if n == 0 || rest.len() >= length {
                    break;
                }
            }
        }
        let body = body(&String::from_utf8_lossy(&request));
        let reply =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        stream.write_all(reply.as_bytes()).await.unwrap();
        stream.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn the_app_is_found_again_for_each_call() {
        // An agent started before NectarLink, or before agent access was on,
        // kept saying so; and one started before the app moved to another
        // port kept calling the old one (#1277).
        let dir = tempfile::tempdir().unwrap();
        let agents = dir.path().join("agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::write(agents.join("test-agent.token"), "secret").unwrap();
        let app_dir = dir.path().to_owned();
        let server = Server {
            connect: Arc::new(move || AppClient::connect(&app_dir, "test-agent", "mcp-stdio")),
            mode: Mode::Tools,
            toolsets: Vec::new(),
            looking: Arc::default(),
        };
        let text = |r: &CallToolResult| format!("{:?}", r.content);

        let closed = server.run("devices.list", json!({})).await;
        assert_eq!(closed.is_error, Some(true));
        assert!(text(&closed).contains("APP_NOT_RUNNING"), "{}", text(&closed));

        std::fs::write(agents.join("server.json"), r#"{"access":"off","pid":7}"#).unwrap();
        let off = server.run("devices.list", json!({})).await;
        assert!(text(&off).contains("AGENT_ACCESS_OFF"), "{}", text(&off));

        for _ in 0..2 {
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let port = listener.local_addr().unwrap().port();
            std::fs::write(agents.join("server.json"), json!({ "port": port, "pid": 7 }).to_string())
                .unwrap();
            let app = tokio::spawn(answer_once(listener, "secret", r#"{"ok":true,"result":{"devices":[]}}"#));
            let on = server.run("devices.list", json!({})).await;
            assert_eq!(on.is_error, Some(false), "{}", text(&on));
            app.await.unwrap();
        }
    }

    #[tokio::test]
    async fn tools_come_once_the_app_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let agents = dir.path().join("agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::write(agents.join("test-agent.token"), "secret").unwrap();
        let app_dir = dir.path().to_owned();
        let server = Server {
            connect: Arc::new(move || AppClient::connect(&app_dir, "test-agent", "mcp-stdio")),
            mode: Mode::Tools,
            toolsets: Vec::new(),
            looking: Arc::default(),
        };
        // Closed: one tool that says so, and the server goes on looking.
        assert!(server.reachable_actions().await.is_err());
        let status = format!("{:?}", server.status().await.content);
        assert!(status.contains("APP_NOT_RUNNING"), "{status}");
        let (found, mut told) = tokio::sync::mpsc::channel(2);
        for _ in 0..2 {
            let found = found.clone();
            server.look_for_app(Duration::from_millis(20), || async move {
                let _ = found.send(()).await;
            });
        }
        drop(found);
        assert!(told.try_recv().is_err());

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = tokio::spawn(answer_once(
            listener,
            "secret",
            r#"{"ok":true,"result":{"actions":[{"id":"devices.list","tool":"devices_list","confirm":"never"}]}}"#,
        ));
        std::fs::write(agents.join("server.json"), json!({ "port": port, "pid": 7 }).to_string()).unwrap();
        app.await.unwrap();
        assert_eq!(told.recv().await, Some(()), "the client hears that the tools changed");
        assert_eq!(told.recv().await, None, "once");
    }

    #[test]
    fn a_toolset_that_isnt_one_is_refused() {
        check_toolsets(&["core".into(), "messages".into()]).unwrap();
        let error = check_toolsets(&["mesages".into()]).unwrap_err().to_string();
        assert!(error.contains("mesages") && error.contains("messages"), "{error}");
        // The app's own list.
        let registry: Value =
            serde_json::from_str(include_str!("../../nectarlink-actions/tests/it/registry.json")).unwrap();
        assert_eq!(registry["toolsets"], json!(TOOLSETS));
    }

    #[test]
    fn app_answers_become_tool_results() {
        let ok = to_result(json!({ "ok": true, "result": { "sent": true } }));
        assert_eq!(ok.is_error, Some(false));
        assert_eq!(ok.structured_content, Some(json!({ "sent": true })));

        let denied = to_result(json!({ "ok": false, "error": {
            "code": "CONFIRM_DENIED", "message": "The user said no.", "user_action": "Nothing to do." } }));
        assert_eq!(denied.is_error, Some(true));
        let text = format!("{:?}", denied.content);
        assert!(text.contains("CONFIRM_DENIED") && text.contains("Nothing to do."), "{text}");
    }

    #[test]
    fn tools_carry_the_actions_schema_and_hints() {
        let a = json!({ "id": "sms.send", "tool": "sms_send", "title": "Send a text message",
            "description": "Sends an SMS.", "read_only": false, "destructive": true, "idempotent": false, "open_world": true,
            "input_schema": { "$schema": "x", "title": "SmsSendArgs", "type": "object", "properties": { "body": { "type": "string" } } } });
        let t = tool_for(&a).unwrap();
        assert_eq!(t.name, "sms_send");
        assert!(!t.input_schema.contains_key("$schema"));
        assert!(t.input_schema["properties"].get("confirmation_id").is_some());
        // Only where the user may be asked, and there also without other arguments.
        let read = json!({ "id": "devices.list", "tool": "devices_list", "confirm": "never",
            "input_schema": { "type": "object", "properties": {} } });
        assert!(tool_for(&read).unwrap().input_schema["properties"].get("confirmation_id").is_none());
        let lock = json!({ "id": "pc.lock", "tool": "pc_lock", "confirm": "first_use",
            "input_schema": { "type": "object", "additionalProperties": false } });
        assert!(tool_for(&lock).unwrap().input_schema["properties"].get("confirmation_id").is_some());
        let ann = t.annotations.unwrap();
        assert_eq!(ann.destructive_hint, Some(true));
        assert_eq!(ann.read_only_hint, Some(false));
    }

    #[test]
    fn pictures_become_image_content_and_leave_the_json() {
        let r = to_result(
            json!({ "ok": true, "result": { "ids": ["a"], "_images": [{ "mime": "image/jpeg", "data": "AAAA" }] } }),
        );
        assert_eq!(r.content.len(), 2);
        assert!(matches!(&r.content[1], ContentBlock::Image(_)));
        let structured = r.structured_content.unwrap();
        assert!(structured.get("_images").is_none());
        assert_eq!(structured["ids"][0], "a");
    }

    #[test]
    fn dispatch_mode_has_three_tools() {
        let names: Vec<_> = dispatch_tools().into_iter().map(|t| t.name.into_owned()).collect();
        assert_eq!(names, ["actions_search", "action_describe", "action_run"]);
    }
}
