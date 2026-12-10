// SPDX-License-Identifier: GPL-3.0-or-later
//! The MCP server agents start over stdio (`nectarlink mcp --agent <name>`).
//! Tools are the app's actions; with `Mode::Dispatch` there are only three
//! (search, describe, run), for clients that cap how many tools they load.

use std::{borrow::Cow, sync::Arc};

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

/// Serves MCP on stdin and stdout until the client goes away.
pub async fn serve_stdio(connect: Connect, mode: Mode, toolsets: Vec<String>) -> anyhow::Result<()> {
    let server = Server { connect, mode, toolsets };
    let running = server.serve(rmcp::transport::stdio()).await?;
    running.waiting().await?;
    Ok(())
}

#[derive(Clone)]
struct Server {
    connect: Connect,
    mode: Mode,
    toolsets: Vec<String>,
}

impl Server {
    /// The app's actions for this agent; nothing when it can't be reached.
    async fn actions(&self) -> Vec<Value> {
        let Ok(client) = (self.connect)() else { return Vec::new() };
        let list = client.actions().await.unwrap_or_default();
        list.into_iter()
            .filter(|a| {
                self.toolsets.is_empty()
                    || a.get("toolset")
                        .and_then(Value::as_str)
                        .is_some_and(|t| self.toolsets.iter().any(|s| s == t))
            })
            .collect()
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
        let mut content = vec![ContentBlock::text(pretty(&result))];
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
            text.push_str(&format!("\n{}", pretty(details)));
        }
        let mut r = CallToolResult::error(vec![ContentBlock::text(text)]);
        r.structured_content = Some(json!({ "error": error }));
        r
    }
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

fn schema(v: Option<&Value>) -> Arc<Map<String, Value>> {
    let mut map = v.and_then(Value::as_object).cloned().unwrap_or_default();
    // Clients only need the shape; the draft marker and the title confuse some.
    map.remove("$schema");
    map.remove("title");
    map.entry("type").or_insert(json!("object"));
    // Every action that asks the user can take back a pending approval.
    if let Some(Value::Object(props)) = map.get_mut("properties") {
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
    let mut tool = Tool::new(Cow::Owned(name), Cow::Owned(description), schema(a.get("input_schema")));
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
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
            .with_server_info(Implementation::new("nectarlink", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = match self.mode {
            Mode::Dispatch => dispatch_tools(),
            Mode::Tools => self.actions().await.iter().filter_map(tool_for).collect(),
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
        let text = ResourceContents::text(pretty(&result), request.uri).with_mime_type("application/json");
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
            (_, name) => self.run(name, args).await,
        };
        Ok(result.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Answers one request on `listener` with `body`, after reading all of it.
    async fn answer_once(listener: tokio::net::TcpListener, body: &'static str) {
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
            let app = tokio::spawn(answer_once(listener, r#"{"ok":true,"result":{"devices":[]}}"#));
            let on = server.run("devices.list", json!({})).await;
            assert_eq!(on.is_error, Some(false), "{}", text(&on));
            app.await.unwrap();
        }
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
