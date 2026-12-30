use std::sync::{Arc, RwLock};

use canvas_ir::{
    apply_flowchart_patch, apply_sequence_patch, canvas_to_json, export_mermaid, selected_context,
    CanvasState, CanvasTarget, DiagramKind, FlowchartPatch, PatchOutcome, RequestOutcome,
    SequencePatch, SequencePatchOutcome, Workspace,
};
use serde_json::{json, Map, Value};

const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";
const SERVER_NAME: &str = "agent-whiteboard";
const SERVER_VERSION: &str = "0.1.0";
const NO_ACTIVE_CANVAS: &str = "No active canvas: create or select a project first.";

pub struct McpServer {
    state: Arc<RwLock<Workspace>>,
    notify: Arc<dyn Fn() + Send + Sync>,
}

impl McpServer {
    pub fn new(state: Arc<RwLock<Workspace>>, notify: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self { state, notify }
    }

    pub fn handle_message(&self, msg: &Value) -> Option<Value> {
        let Some(obj) = msg.as_object() else {
            return Some(error_response(
                Value::Null,
                -32600,
                "Invalid Request: expected a JSON object",
            ));
        };

        let id = obj.get("id")?.clone();

        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            return Some(error_response(
                id,
                -32600,
                "Invalid Request: missing method",
            ));
        };

        let params = obj.get("params").cloned().unwrap_or(Value::Null);

        match method {
            "initialize" => Some(success_response(id, initialize_result(&params))),
            "ping" => Some(success_response(id, json!({}))),
            "tools/list" => Some(success_response(id, json!({ "tools": tool_definitions() }))),
            "tools/call" => Some(self.call_tool(id, &params)),
            _ => Some(error_response(
                id,
                -32601,
                format!("Method not found: {method}"),
            )),
        }
    }

    pub fn handle_line(&self, line: &str) -> Option<String> {
        match serde_json::from_str::<Value>(line) {
            Ok(msg) => self.handle_message(&msg).map(|response| response.to_string()),
            Err(err) => Some(
                error_response(Value::Null, -32700, format!("Parse error: {err}")).to_string(),
            ),
        }
    }

    fn call_tool(&self, id: Value, params: &Value) -> Value {
        let Some(params_obj) = params.as_object() else {
            return error_response(id, -32602, "Invalid params: expected an object");
        };
        let Some(name) = params_obj.get("name").and_then(Value::as_str) else {
            return error_response(id, -32602, "Invalid params: missing tool name");
        };

        let known_tool = matches!(
            name,
            "get_canvas_state"
                | "get_selected_context"
                | "apply_flowchart_patch"
                | "apply_sequence_patch"
                | "mark_ambiguity"
                | "export_mermaid"
                | "request_add_project"
                | "list_canvases"
                | "create_canvas"
        );
        if !known_tool {
            return error_response(id, -32602, format!("Unknown tool: {name}"));
        }

        let args = match params_obj.get("arguments") {
            None => Map::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => {
                return success_response(
                    id,
                    tool_result("Invalid arguments: expected a JSON object", true),
                );
            }
        };

        let result = match name {
            "get_canvas_state" => self.tool_get_canvas_state(&args),
            "get_selected_context" => self.tool_get_selected_context(&args),
            "apply_flowchart_patch" => self.tool_apply_flowchart_patch(&args),
            "apply_sequence_patch" => self.tool_apply_sequence_patch(&args),
            "mark_ambiguity" => self.tool_mark_ambiguity(&args),
            "export_mermaid" => self.tool_export_mermaid(&args),
            "request_add_project" => self.tool_request_add_project(&args),
            "list_canvases" => self.tool_list_canvases(&args),
            "create_canvas" => self.tool_create_canvas(&args),
            _ => return error_response(id, -32602, format!("Unknown tool: {name}")),
        };
        success_response(id, result)
    }

    fn tool_get_canvas_state(&self, args: &Map<String, Value>) -> Value {
        let text = {
            let guard = self.state.read().unwrap_or_else(|err| err.into_inner());
            let target = match resolve_target(&guard, args) {
                Ok(target) => target,
                Err(message) => return tool_result(message, true),
            };
            let Some(canvas) = guard.canvas(&target.canvas_id) else {
                return tool_result("画布不存在", true);
            };
            canvas_to_json(canvas)
        };
        tool_result(text, false)
    }

    fn tool_get_selected_context(&self, args: &Map<String, Value>) -> Value {
        let context = {
            let guard = self.state.read().unwrap_or_else(|err| err.into_inner());
            let target = match resolve_target(&guard, args) {
                Ok(target) => target,
                Err(message) => return tool_result(message, true),
            };
            let Some(canvas) = guard.canvas(&target.canvas_id) else {
                return tool_result("画布不存在", true);
            };
            selected_context(canvas)
        };
        match serde_json::to_string_pretty(&context) {
            Ok(text) => tool_result(text, false),
            Err(err) => tool_result(
                format!("Failed to serialize selection context: {err}"),
                true,
            ),
        }
    }

    fn tool_apply_flowchart_patch(&self, args: &Map<String, Value>) -> Value {
        let patch: FlowchartPatch = match serde_json::from_value(Value::Object(args.clone())) {
            Ok(patch) => patch,
            Err(err) => return tool_result(format!("Invalid FlowchartPatch: {err}"), true),
        };

        let outcome = {
            let mut guard = self.state.write().unwrap_or_else(|err| err.into_inner());
            let target = match resolve_target(&guard, args) {
                Ok(target) => target,
                Err(message) => return tool_result(message, true),
            };
            let Some(canvas) = guard.canvas_mut(&target.canvas_id) else {
                return tool_result("画布不存在", true);
            };
            apply_flowchart_patch(&mut canvas.flowchart, &patch)
        };

        if flowchart_changed(&outcome) {
            (self.notify)();
        }

        match serde_json::to_string_pretty(&outcome) {
            Ok(text) => tool_result(text, false),
            Err(err) => tool_result(format!("Failed to serialize patch outcome: {err}"), true),
        }
    }

    fn tool_apply_sequence_patch(&self, args: &Map<String, Value>) -> Value {
        let patch: SequencePatch = match serde_json::from_value(Value::Object(args.clone())) {
            Ok(patch) => patch,
            Err(err) => return tool_result(format!("Invalid SequencePatch: {err}"), true),
        };

        let outcome = {
            let mut guard = self.state.write().unwrap_or_else(|err| err.into_inner());
            let target = match resolve_target(&guard, args) {
                Ok(target) => target,
                Err(message) => return tool_result(message, true),
            };
            let Some(canvas) = guard.canvas_mut(&target.canvas_id) else {
                return tool_result("画布不存在", true);
            };
            apply_sequence_patch(&mut canvas.sequence, &patch)
        };

        if sequence_changed(&outcome) {
            (self.notify)();
        }

        match serde_json::to_string_pretty(&outcome) {
            Ok(text) => tool_result(text, false),
            Err(err) => tool_result(format!("Failed to serialize patch outcome: {err}"), true),
        }
    }

    fn tool_mark_ambiguity(&self, args: &Map<String, Value>) -> Value {
        let target = match args.get("target").and_then(Value::as_str) {
            Some(target @ ("node" | "step")) => target,
            Some(other) => {
                return tool_result(
                    format!("Invalid target '{other}': expected 'node' or 'step'"),
                    true,
                );
            }
            None => return tool_result("Missing required string argument 'target'", true),
        };
        let Some(id) = args.get("id").and_then(Value::as_str) else {
            return tool_result("Missing required string argument 'id'", true);
        };
        let Some(question) = args.get("question").and_then(Value::as_str) else {
            return tool_result("Missing required string argument 'question'", true);
        };

        let found = {
            let mut guard = self.state.write().unwrap_or_else(|err| err.into_inner());
            let target_canvas = match resolve_target(&guard, args) {
                Ok(target) => target,
                Err(message) => return tool_result(message, true),
            };
            let Some(canvas) = guard.canvas_mut(&target_canvas.canvas_id) else {
                return tool_result("画布不存在", true);
            };
            if target == "node" {
                match canvas.flowchart.nodes.iter_mut().find(|node| node.id == id) {
                    Some(node) => {
                        node.ambiguity = Some(question.to_string());
                        node.resolution = None;
                        true
                    }
                    None => false,
                }
            } else {
                match canvas.sequence.steps.iter_mut().find(|step| step.id == id) {
                    Some(step) => {
                        step.ambiguity = Some(question.to_string());
                        step.resolution = None;
                        true
                    }
                    None => false,
                }
            }
        };

        if !found {
            return tool_result(format!("Unknown {target} id: {id}"), true);
        }

        (self.notify)();
        tool_result(
            json!({
                "ok": true,
                "target": target,
                "id": id,
            })
            .to_string(),
            false,
        )
    }

    fn tool_export_mermaid(&self, args: &Map<String, Value>) -> Value {
        let kind = match args.get("diagram") {
            None => DiagramKind::Flowchart,
            Some(Value::String(diagram)) => match diagram.as_str() {
                "flowchart" => DiagramKind::Flowchart,
                "sequence" => DiagramKind::Sequence,
                other => {
                    return tool_result(
                        format!("Invalid diagram '{other}': expected 'flowchart' or 'sequence'"),
                        true,
                    );
                }
            },
            Some(other) => {
                return tool_result(
                    format!("Invalid diagram value {other}: expected 'flowchart' or 'sequence'"),
                    true,
                );
            }
        };

        let text = {
            let guard = self.state.read().unwrap_or_else(|err| err.into_inner());
            let target = match resolve_target(&guard, args) {
                Ok(target) => target,
                Err(message) => return tool_result(message, true),
            };
            let Some(canvas) = guard.canvas(&target.canvas_id) else {
                return tool_result("画布不存在", true);
            };
            export_mermaid(canvas, kind)
        };
        tool_result(text, false)
    }

    fn tool_request_add_project(&self, args: &Map<String, Value>) -> Value {
        let path = match required_string_arg(args, "path") {
            Ok(path) => path,
            Err(err) => return tool_result(err, true),
        };
        if path.trim().is_empty() {
            return tool_result("Invalid 'path': must not be empty", true);
        }
        let name = match optional_string_arg(args, "name") {
            Ok(name) => name,
            Err(err) => return tool_result(err, true),
        };
        let requester = match optional_string_arg(args, "requester") {
            Ok(requester) => requester,
            Err(err) => return tool_result(err, true),
        };

        let (outcome, pending_was_repeated) = {
            let mut guard = self.state.write().unwrap_or_else(|err| err.into_inner());
            let existing_pending_ids: Vec<String> = guard
                .index
                .pending_requests
                .iter()
                .map(|request| request.id.clone())
                .collect();
            let outcome =
                guard.request_add_project(&path, name.as_deref(), requester.as_deref());
            let repeated = match &outcome {
                Ok(RequestOutcome::Pending { request_id, .. }) => existing_pending_ids
                    .iter()
                    .any(|existing| existing == request_id),
                _ => false,
            };
            (outcome, repeated)
        };

        let payload = match outcome {
            Ok(RequestOutcome::Existing {
                project_id,
                canvas_id,
                name,
            }) => json!({
                "status": "existing",
                "project_id": project_id,
                "canvas_id": canvas_id,
                "name": name,
            }),
            Ok(RequestOutcome::Pending { request_id, name }) => {
                if !pending_was_repeated {
                    (self.notify)();
                }
                json!({
                    "status": "pending",
                    "request_id": request_id,
                    "name": name,
                })
            }
            Ok(RequestOutcome::Created {
                project_id,
                canvas_id,
                name,
            }) => {
                (self.notify)();
                json!({
                    "status": "created",
                    "project_id": project_id,
                    "canvas_id": canvas_id,
                    "name": name,
                })
            }
            Err(err) => return tool_result(err, true),
        };

        match serde_json::to_string_pretty(&payload) {
            Ok(text) => tool_result(text, false),
            Err(err) => tool_result(format!("Failed to serialize project request: {err}"), true),
        }
    }

    fn tool_list_canvases(&self, args: &Map<String, Value>) -> Value {
        let project_ref = match required_string_arg(args, "project") {
            Ok(project) => project,
            Err(err) => return tool_result(err, true),
        };

        let payload = {
            let guard = self.state.read().unwrap_or_else(|err| err.into_inner());
            let Some(project) = guard.find_project(&project_ref) else {
                return tool_result("项目不存在", true);
            };
            let canvases: Vec<Value> = project
                .canvases
                .iter()
                .enumerate()
                .map(|(index, canvas)| {
                    json!({
                        "canvas_id": canvas.id,
                        "name": canvas.name,
                        "is_main": index == 0,
                    })
                })
                .collect();
            json!({
                "project_id": project.id,
                "name": project.name,
                "path": project.path,
                "canvases": canvases,
            })
        };

        match serde_json::to_string_pretty(&payload) {
            Ok(text) => tool_result(text, false),
            Err(err) => tool_result(format!("Failed to serialize canvas list: {err}"), true),
        }
    }

    fn tool_create_canvas(&self, args: &Map<String, Value>) -> Value {
        let project_ref = match required_string_arg(args, "project") {
            Ok(project) => project,
            Err(err) => return tool_result(err, true),
        };
        let name = match optional_string_arg(args, "name") {
            Ok(name) => name,
            Err(err) => return tool_result(err, true),
        };

        let created = {
            let mut guard = self.state.write().unwrap_or_else(|err| err.into_inner());
            let Some(project) = guard.find_project(&project_ref) else {
                return tool_result("项目不存在", true);
            };
            let project_id = project.id.clone();
            let resolved_name = match name
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                Some(name) => name.to_string(),
                None => Workspace::next_canvas_name(project),
            };
            guard
                .create_canvas(&project_id, &resolved_name, CanvasState::default())
                .map(|canvas_id| (project_id, canvas_id, resolved_name))
        };

        match created {
            Ok((project_id, canvas_id, name)) => {
                (self.notify)();
                let payload = json!({
                    "project_id": project_id,
                    "canvas_id": canvas_id,
                    "name": name,
                });
                match serde_json::to_string_pretty(&payload) {
                    Ok(text) => tool_result(text, false),
                    Err(err) => {
                        tool_result(format!("Failed to serialize canvas: {err}"), true)
                    }
                }
            }
            Err(err) => tool_result(err, true),
        }
    }
}

fn optional_string_arg(args: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(format!("Invalid '{key}': expected a string")),
    }
}

fn required_string_arg(args: &Map<String, Value>, key: &str) -> Result<String, String> {
    match args.get(key) {
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(format!("Invalid '{key}': expected a string")),
        None => Err(format!("Missing required string argument '{key}'")),
    }
}

fn resolve_target(workspace: &Workspace, args: &Map<String, Value>) -> Result<CanvasTarget, String> {
    let project_raw = optional_string_arg(args, "project")?;
    let canvas_raw = optional_string_arg(args, "canvas")?;
    let project = project_raw
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let canvas = canvas_raw
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if project.is_none() && canvas.is_none() && workspace.active_canvas().is_none() {
        return Err(NO_ACTIVE_CANVAS.to_string());
    }
    workspace.resolve_target(project, canvas)
}

fn flowchart_changed(outcome: &PatchOutcome) -> bool {
    !outcome.added_nodes.is_empty()
        || !outcome.updated_nodes.is_empty()
        || !outcome.removed_nodes.is_empty()
        || !outcome.added_edges.is_empty()
        || !outcome.updated_edges.is_empty()
        || !outcome.removed_edges.is_empty()
        || !outcome.cascade_removed_edges.is_empty()
}

fn sequence_changed(outcome: &SequencePatchOutcome) -> bool {
    !outcome.added_participants.is_empty()
        || !outcome.updated_participants.is_empty()
        || !outcome.removed_participants.is_empty()
        || !outcome.added_steps.is_empty()
        || !outcome.updated_steps.is_empty()
        || !outcome.removed_steps.is_empty()
        || !outcome.moved_steps.is_empty()
}

fn initialize_result(params: &Value) -> Value {
    let protocol_version = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);

    json!({
        "protocolVersion": protocol_version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": SERVER_NAME, "version": SERVER_VERSION }
    })
}

fn success_response(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn error_response(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into()
        }
    })
}

fn tool_result(text: impl Into<String>, is_error: bool) -> Value {
    json!({
        "content": [{
            "type": "text",
            "text": text.into()
        }],
        "isError": is_error
    })
}

fn flow_node_patch_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": { "type": "string", "description": "Node id; omit to auto-generate." },
            "kind": {
                "type": "string",
                "enum": ["Goal", "Logic", "Decision", "Impact", "Task", "Constraint"]
            },
            "label": { "type": "string" },
            "pos": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2,
                "description": "[x, y] position; overlapped or missing positions are auto-placed."
            },
            "code_ref": { "type": "string" },
            "ambiguity": { "type": "string" },
            "resolution": { "type": "string" },
            "status": {
                "type": "string",
                "enum": ["Pending", "Running", "Done", "Failed"]
            }
        }
    })
}

fn flow_edge_patch_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": { "type": "string" },
            "from": { "type": "string" },
            "to": { "type": "string" },
            "label": { "type": "string" },
            "is_error_path": { "type": "boolean" },
            "is_dangling": { "type": "boolean" }
        }
    })
}

fn sequence_participant_patch_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": { "type": "string" },
            "label": { "type": "string" },
            "kind": {
                "type": "string",
                "enum": ["Client", "Service", "Database", "External"]
            },
            "code_ref": { "type": "string" }
        }
    })
}

fn sequence_step_patch_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": { "type": "string" },
            "from": { "type": "string" },
            "to": { "type": "string" },
            "label": { "type": "string" },
            "mode": { "type": "string", "enum": ["Sync", "Async"] },
            "contract": {
                "type": "object",
                "properties": {
                    "request": { "type": "string" },
                    "response": { "type": "string" },
                    "errors": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "code": { "type": "string" },
                                "desc": { "type": "string" }
                            },
                            "required": ["code"]
                        }
                    }
                }
            },
            "group": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "kind": { "type": "string", "enum": ["Alt", "Loop", "Opt"] },
                    "condition": { "type": "string" }
                },
                "required": ["id", "kind", "condition"]
            },
            "ambiguity": { "type": "string" },
            "resolution": { "type": "string" }
        }
    })
}

fn target_project_property() -> Value {
    json!({
        "type": "string",
        "description": "Target project id or canonical directory path. Omit together with canvas to use the UI active canvas. When project is given without canvas, targets the project's main (first) canvas — NOT the UI active canvas."
    })
}

fn target_canvas_property() -> Value {
    json!({
        "type": "string",
        "description": "Target canvas id or name within the project. Prefer canvas id; duplicate names are rejected."
    })
}

fn tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "get_canvas_state",
            "description": "Return the complete Canvas IR JSON for the current whiteboard, including the flowchart, sequence diagram, and selection. Optional project/canvas arguments target a specific canvas.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": target_project_property(),
                    "canvas": target_canvas_property()
                }
            }
        }),
        json!({
            "name": "get_selected_context",
            "description": "Return the current selection context: selected nodes and steps, connected edges, attached Constraint notes, and resolved/unresolved decisions. Optional project/canvas arguments target a specific canvas.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": target_project_property(),
                    "canvas": target_canvas_property()
                }
            }
        }),
        json!({
            "name": "apply_flowchart_patch",
            "description": "Incrementally add, update, or remove flowchart nodes and edges; auto-layout only places new/unpositioned/overlapping nodes and never moves existing nodes. Optional project/canvas arguments target a specific canvas.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": target_project_property(),
                    "canvas": target_canvas_property(),
                    "add_nodes": { "type": "array", "items": flow_node_patch_schema() },
                    "update_nodes": { "type": "array", "items": flow_node_patch_schema() },
                    "remove_nodes": { "type": "array", "items": { "type": "string" } },
                    "add_edges": { "type": "array", "items": flow_edge_patch_schema() },
                    "update_edges": { "type": "array", "items": flow_edge_patch_schema() },
                    "remove_edges": { "type": "array", "items": { "type": "string" } }
                }
            }
        }),
        json!({
            "name": "apply_sequence_patch",
            "description": "Incrementally add, update, or remove sequence diagram participants and steps, with an optional move_step reorder. Optional project/canvas arguments target a specific canvas.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": target_project_property(),
                    "canvas": target_canvas_property(),
                    "add_participants": { "type": "array", "items": sequence_participant_patch_schema() },
                    "update_participants": { "type": "array", "items": sequence_participant_patch_schema() },
                    "remove_participants": { "type": "array", "items": { "type": "string" } },
                    "add_steps": { "type": "array", "items": sequence_step_patch_schema() },
                    "update_steps": { "type": "array", "items": sequence_step_patch_schema() },
                    "remove_steps": { "type": "array", "items": { "type": "string" } },
                    "move_step": {
                        "type": "object",
                        "properties": {
                            "id": { "type": "string" },
                            "index": { "type": "integer", "minimum": 0 }
                        },
                        "required": ["id", "index"]
                    }
                }
            }
        }),
        json!({
            "name": "mark_ambiguity",
            "description": "Attach an unresolved question to a node or step (UI turns red). Optional project/canvas arguments target a specific canvas.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": target_project_property(),
                    "canvas": target_canvas_property(),
                    "target": { "type": "string", "enum": ["node", "step"] },
                    "id": { "type": "string" },
                    "question": { "type": "string" }
                },
                "required": ["target", "id", "question"]
            }
        }),
        json!({
            "name": "export_mermaid",
            "description": "Export the current canvas as Mermaid text for either the flowchart or sequence diagram. Optional project/canvas arguments target a specific canvas.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": target_project_property(),
                    "canvas": target_canvas_property(),
                    "diagram": {
                        "type": "string",
                        "enum": ["flowchart", "sequence"],
                        "default": "flowchart"
                    }
                }
            }
        }),
        json!({
            "name": "request_add_project",
            "description": "Request adding the agent's current project directory as a new whiteboard project. Honors the Settings mode: approval mode creates a pending request for the human (left panel); direct mode creates the project and its 主画布 immediately and activates it. Idempotent by canonical path: existing project → existing; already-pending path → pending.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Absolute path of the agent's current project directory. Must exist and be a directory." },
                    "name": { "type": "string", "description": "Optional project display name; defaults to the directory name." },
                    "requester": { "type": "string", "description": "Optional agent/client name shown in the human approval list." }
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "list_canvases",
            "description": "List all canvases of a project with canvas_id, name and is_main (first canvas).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": "Project id or canonical directory path. Required." }
                },
                "required": ["project"]
            }
        }),
        json!({
            "name": "create_canvas",
            "description": "Create a new empty canvas inside an existing (approved) project. Does NOT change the human's active canvas or project; agent-created canvases appear in the left panel with an update marker.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": "Project id or canonical directory path. Required." },
                    "name": { "type": "string", "description": "Optional canvas name; defaults to 画布 N (project canvas count + 1)." }
                },
                "required": ["project"]
            }
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use canvas_ir::{demo_canvas, AgentProjectMode};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn server_for_workspace(
        workspace: Workspace,
    ) -> (McpServer, Arc<AtomicUsize>, Arc<RwLock<Workspace>>) {
        let state = Arc::new(RwLock::new(workspace));
        let counter = Arc::new(AtomicUsize::new(0));
        let notify_counter = Arc::clone(&counter);
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            notify_counter.fetch_add(1, Ordering::SeqCst);
        });
        (McpServer::new(Arc::clone(&state), notify), counter, state)
    }

    fn server_with_counter() -> (McpServer, Arc<AtomicUsize>, Arc<RwLock<Workspace>>) {
        server_for_workspace(Workspace::new_with_default_project(
            canvas_ir::DEFAULT_PROJECT_NAME,
            "/tmp/aw-test-project",
            demo_canvas(),
        ))
    }

    fn server_for_project_dir(
        path: &Path,
    ) -> (McpServer, Arc<AtomicUsize>, Arc<RwLock<Workspace>>) {
        server_for_workspace(Workspace::new_with_default_project(
            canvas_ir::DEFAULT_PROJECT_NAME,
            &path.display().to_string(),
            demo_canvas(),
        ))
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!(
                "agent-whiteboard-mcp-{tag}-{}-{nanos}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn child(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(&path).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct TargetFixture {
        _root: TempDir,
        server: McpServer,
        counter: Arc<AtomicUsize>,
        state: Arc<RwLock<Workspace>>,
        dir_a: PathBuf,
        a_id: String,
        a_main: String,
        a_design: String,
        b_id: String,
        b_main: String,
    }

    fn targeting_fixture() -> TargetFixture {
        let root = TempDir::new("targets");
        let dir_a = root.child("project-a");
        let dir_b = root.child("project-b");
        let workspace = Workspace::new_with_default_project(
            canvas_ir::DEFAULT_PROJECT_NAME,
            &root.path().display().to_string(),
            CanvasState::default(),
        );
        let (server, counter, state) = server_for_workspace(workspace);
        let (a_id, a_main, a_design, b_id, b_main) = {
            let mut guard = state.write().unwrap();
            let (a_id, a_main) = guard
                .create_project(
                    "项目A",
                    &dir_a.display().to_string(),
                    canvas_ir::DEFAULT_CANVAS_NAME,
                    CanvasState::default(),
                )
                .unwrap();
            let a_design = guard
                .create_canvas(&a_id, "设计稿", CanvasState::default())
                .unwrap();
            let (b_id, b_main) = guard
                .create_project(
                    "项目B",
                    &dir_b.display().to_string(),
                    canvas_ir::DEFAULT_CANVAS_NAME,
                    CanvasState::default(),
                )
                .unwrap();
            assert!(guard.set_active(&b_id, &b_main));
            (a_id, a_main, a_design, b_id, b_main)
        };
        TargetFixture {
            _root: root,
            server,
            counter,
            state,
            dir_a,
            a_id,
            a_main,
            a_design,
            b_id,
            b_main,
        }
    }

    fn request(server: &McpServer, method: &str, params: Value) -> Value {
        server
            .handle_message(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": method,
                "params": params
            }))
            .expect("expected a response")
    }

    fn call_tool(server: &McpServer, name: &str, arguments: Value) -> Value {
        let response = request(
            server,
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert!(
            response.get("error").is_none(),
            "unexpected JSON-RPC error: {response}"
        );
        response["result"].clone()
    }

    fn tool_text(result: &Value) -> &str {
        result["content"][0]["text"].as_str().unwrap_or("")
    }

    #[test]
    fn initialize_returns_server_info_and_notifications_are_silent() {
        let (server, _counter, _state) = server_with_counter();

        let response = request(
            &server,
            "initialize",
            json!({ "protocolVersion": "2024-11-05" }),
        );
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], 1);
        assert_eq!(response["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(response["result"]["capabilities"]["tools"], json!({}));
        assert_eq!(response["result"]["serverInfo"]["name"], "agent-whiteboard");
        assert_eq!(response["result"]["serverInfo"]["version"], "0.1.0");

        let defaulted = request(&server, "initialize", json!({}));
        assert_eq!(defaulted["result"]["protocolVersion"], "2025-06-18");

        let notification = server.handle_message(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }));
        assert!(notification.is_none());

        let line = server.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        assert!(line.is_none());

        let ping = request(&server, "ping", json!({}));
        assert_eq!(ping["result"], json!({}));
    }

    #[test]
    fn tools_list_returns_nine_tools_in_order_with_object_schemas() {
        let (server, _counter, _state) = server_with_counter();

        let response = request(&server, "tools/list", json!({}));
        let tools = response["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            vec![
                "get_canvas_state",
                "get_selected_context",
                "apply_flowchart_patch",
                "apply_sequence_patch",
                "mark_ambiguity",
                "export_mermaid",
                "request_add_project",
                "list_canvases",
                "create_canvas",
            ]
        );
        assert_eq!(tools.len(), 9);

        for tool in tools {
            assert!(tool["description"].is_string());
            assert_eq!(tool["inputSchema"]["type"], "object");
        }

        for (index, tool) in tools.iter().take(6).enumerate() {
            let properties = &tool["inputSchema"]["properties"];
            assert_eq!(
                properties["project"]["type"], "string",
                "existing tool {index} missing project property"
            );
            assert_eq!(
                properties["canvas"]["type"], "string",
                "existing tool {index} missing canvas property"
            );
            assert!(properties["project"]["description"]
                .as_str()
                .unwrap()
                .contains("main (first) canvas"));
            assert!(properties["canvas"]["description"]
                .as_str()
                .unwrap()
                .contains("duplicate names"));
        }

        let flowchart_patch = &tools[2];
        for prop in [
            "add_nodes",
            "update_nodes",
            "remove_nodes",
            "add_edges",
            "update_edges",
            "remove_edges",
        ] {
            assert!(
                flowchart_patch["inputSchema"]["properties"]
                    .get(prop)
                    .is_some(),
                "missing flowchart patch property {prop}"
            );
        }
        let flowchart_description = flowchart_patch["description"].as_str().unwrap();
        assert!(flowchart_description.contains("never moves existing nodes"));

        let sequence_patch = &tools[3];
        for prop in [
            "add_participants",
            "update_participants",
            "remove_participants",
            "add_steps",
            "update_steps",
            "remove_steps",
            "move_step",
        ] {
            assert!(
                sequence_patch["inputSchema"]["properties"]
                    .get(prop)
                    .is_some(),
                "missing sequence patch property {prop}"
            );
        }

        assert_eq!(
            tools[4]["inputSchema"]["properties"]["target"]["enum"],
            json!(["node", "step"])
        );
        assert_eq!(
            tools[5]["inputSchema"]["properties"]["diagram"]["enum"],
            json!(["flowchart", "sequence"])
        );

        let request_add_project = &tools[6];
        assert_eq!(
            request_add_project["inputSchema"]["required"],
            json!(["path"])
        );
        for prop in ["path", "name", "requester"] {
            assert_eq!(
                request_add_project["inputSchema"]["properties"][prop]["type"], "string",
                "request_add_project property {prop}"
            );
        }
        assert!(request_add_project["description"]
            .as_str()
            .unwrap()
            .contains("existing project → existing"));

        let list_canvases = &tools[7];
        assert_eq!(
            list_canvases["inputSchema"]["required"],
            json!(["project"])
        );
        assert_eq!(
            list_canvases["inputSchema"]["properties"]["project"]["type"],
            "string"
        );

        let create_canvas = &tools[8];
        assert_eq!(
            create_canvas["inputSchema"]["required"],
            json!(["project"])
        );
        assert_eq!(
            create_canvas["inputSchema"]["properties"]["project"]["type"],
            "string"
        );
        assert_eq!(
            create_canvas["inputSchema"]["properties"]["name"]["type"],
            "string"
        );
    }

    #[test]
    fn flowchart_workflow_updates_state_notifies_and_feeds_selection_context() {
        let (server, counter, state) = server_with_counter();

        let state_result = call_tool(&server, "get_canvas_state", json!({}));
        assert_eq!(state_result["isError"], false);
        let canvas: Value = serde_json::from_str(tool_text(&state_result)).unwrap();
        assert!(canvas.get("flowchart").is_some());
        assert!(canvas.get("sequence").is_some());

        let patch_result = call_tool(
            &server,
            "apply_flowchart_patch",
            json!({
                "add_nodes": [{ "kind": "Task", "label": "MCP 自动化节点" }]
            }),
        );
        assert_eq!(patch_result["isError"], false);
        let outcome: Value = serde_json::from_str(tool_text(&patch_result)).unwrap();
        assert!(!outcome["auto_placed"].as_array().unwrap().is_empty());
        let new_id = outcome["added_nodes"][0].as_str().unwrap().to_string();
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        {
            let guard = state.read().unwrap();
            let canvas = guard.active_canvas().expect("active canvas");
            assert!(canvas.flowchart.nodes.iter().any(|node| node.id == new_id));
        }

        let edge_result = call_tool(
            &server,
            "apply_flowchart_patch",
            json!({
                "add_edges": [{ "from": "n_goal", "to": new_id, "label": "MCP 边" }]
            }),
        );
        assert_eq!(edge_result["isError"], false);
        let edge_outcome: Value = serde_json::from_str(tool_text(&edge_result)).unwrap();
        assert_eq!(edge_outcome["added_edges"].as_array().unwrap().len(), 1);
        assert_eq!(counter.load(Ordering::SeqCst), 2);

        let ambiguity_result = call_tool(
            &server,
            "mark_ambiguity",
            json!({
                "target": "node",
                "id": new_id,
                "question": "这个节点需要确认吗？"
            }),
        );
        assert_eq!(ambiguity_result["isError"], false);
        let ambiguity_json: Value = serde_json::from_str(tool_text(&ambiguity_result)).unwrap();
        assert_eq!(
            ambiguity_json,
            json!({ "ok": true, "target": "node", "id": new_id })
        );
        assert_eq!(counter.load(Ordering::SeqCst), 3);
        {
            let guard = state.read().unwrap();
            let node = guard
                .active_canvas()
                .expect("active canvas")
                .flowchart
                .nodes
                .iter()
                .find(|node| node.id == new_id)
                .unwrap();
            assert_eq!(node.ambiguity.as_deref(), Some("这个节点需要确认吗？"));
            assert_eq!(node.resolution, None);
        }

        {
            let mut guard = state.write().unwrap();
            let canvas = guard.active_canvas_mut().expect("active canvas");
            let node = canvas
                .flowchart
                .nodes
                .iter_mut()
                .find(|node| node.id == new_id)
                .unwrap();
            node.resolution = Some("x".to_string());
            canvas.selection.nodes = vec![new_id.clone()];
        }

        let context_result = call_tool(&server, "get_selected_context", json!({}));
        assert_eq!(context_result["isError"], false);
        let context: Value = serde_json::from_str(tool_text(&context_result)).unwrap();
        let resolved = context["flowchart"]["resolved_decisions"]
            .as_array()
            .unwrap();
        assert!(resolved.iter().any(|decision| {
            decision["target"] == "node" && decision["id"] == new_id && decision["resolution"] == "x"
        }));

        let flowchart_mermaid = call_tool(&server, "export_mermaid", json!({}));
        assert_eq!(flowchart_mermaid["isError"], false);
        let flowchart_text = tool_text(&flowchart_mermaid);
        assert!(flowchart_text.contains("flowchart TD"));
        assert!(flowchart_text.contains("MCP 自动化节点"));

        let sequence_mermaid =
            call_tool(&server, "export_mermaid", json!({ "diagram": "sequence" }));
        assert_eq!(sequence_mermaid["isError"], false);
        assert!(tool_text(&sequence_mermaid).contains("sequenceDiagram"));

        let bad_diagram = call_tool(&server, "export_mermaid", json!({ "diagram": "pie" }));
        assert_eq!(bad_diagram["isError"], true);
    }

    #[test]
    fn sequence_patch_and_mark_ambiguity_on_step() {
        let (server, counter, state) = server_with_counter();

        let patch_result = call_tool(
            &server,
            "apply_sequence_patch",
            json!({
                "add_steps": [{ "from": "p_client", "to": "p_gateway", "label": "MCP 步骤" }]
            }),
        );
        assert_eq!(patch_result["isError"], false);
        let outcome: Value = serde_json::from_str(tool_text(&patch_result)).unwrap();
        let step_id = outcome["added_steps"][0].as_str().unwrap().to_string();
        assert_eq!(counter.load(Ordering::SeqCst), 1);

        let ambiguity_result = call_tool(
            &server,
            "mark_ambiguity",
            json!({
                "target": "step",
                "id": step_id,
                "question": "步骤顺序正确吗？"
            }),
        );
        assert_eq!(ambiguity_result["isError"], false);
        assert_eq!(counter.load(Ordering::SeqCst), 2);
        {
            let guard = state.read().unwrap();
            let step = guard
                .active_canvas()
                .expect("active canvas")
                .sequence
                .steps
                .iter()
                .find(|step| step.id == step_id)
                .unwrap();
            assert_eq!(step.ambiguity.as_deref(), Some("步骤顺序正确吗？"));
            assert_eq!(step.resolution, None);
        }

        let move_result = call_tool(
            &server,
            "apply_sequence_patch",
            json!({ "move_step": { "id": step_id, "index": 0 } }),
        );
        assert_eq!(move_result["isError"], false);
        let move_outcome: Value = serde_json::from_str(tool_text(&move_result)).unwrap();
        assert_eq!(move_outcome["moved_steps"][0], step_id);
        assert_eq!(counter.load(Ordering::SeqCst), 3);

        assert_eq!(
            state
                .read()
                .unwrap()
                .active_canvas()
                .expect("active canvas")
                .sequence
                .steps[0]
                .id,
            step_id
        );
    }

    #[test]
    fn tools_report_missing_active_canvas() {
        let state = Arc::new(RwLock::new(Workspace::default()));
        let counter = Arc::new(AtomicUsize::new(0));
        let notify_counter = Arc::clone(&counter);
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            notify_counter.fetch_add(1, Ordering::SeqCst);
        });
        let server = McpServer::new(state, notify);

        let message = "No active canvas: create or select a project first.";
        for (name, arguments) in [
            ("get_canvas_state", json!({})),
            ("get_selected_context", json!({})),
            ("export_mermaid", json!({})),
            ("apply_flowchart_patch", json!({ "add_nodes": [] })),
            ("apply_sequence_patch", json!({ "add_steps": [] })),
            (
                "mark_ambiguity",
                json!({ "target": "node", "id": "n_goal", "question": "?" }),
            ),
        ] {
            let result = call_tool(&server, name, arguments);
            assert_eq!(
                result["isError"], true,
                "{name} should fail without an active canvas"
            );
            assert_eq!(tool_text(&result), message, "{name} error message");
        }
        assert_eq!(counter.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn errors_and_malformed_input_are_handled_without_panics() {
        let (server, _counter, _state) = server_with_counter();

        let unknown_tool = request(
            &server,
            "tools/call",
            json!({ "name": "no_such_tool", "arguments": {} }),
        );
        assert_eq!(unknown_tool["error"]["code"], -32602);
        assert_eq!(unknown_tool["error"]["message"], "Unknown tool: no_such_tool");

        let unknown_method = server
            .handle_message(&json!({
                "jsonrpc": "2.0",
                "id": "abc",
                "method": "bogus/method"
            }))
            .unwrap();
        assert_eq!(unknown_method["id"], "abc");
        assert_eq!(unknown_method["error"]["code"], -32601);
        assert_eq!(
            unknown_method["error"]["message"],
            "Method not found: bogus/method"
        );

        let parse_error_line = server.handle_line("{ not valid json").unwrap();
        let parse_error: Value = serde_json::from_str(&parse_error_line).unwrap();
        assert_eq!(parse_error["id"], Value::Null);
        assert_eq!(parse_error["error"]["code"], -32700);

        let malformed_arguments = request(
            &server,
            "tools/call",
            json!({ "name": "get_canvas_state", "arguments": [1, 2, 3] }),
        );
        assert!(malformed_arguments.get("error").is_none());
        assert_eq!(malformed_arguments["result"]["isError"], true);

        let missing_arguments = request(
            &server,
            "tools/call",
            json!({ "name": "get_canvas_state" }),
        );
        assert_eq!(missing_arguments["result"]["isError"], false);

        let bad_patch = call_tool(
            &server,
            "apply_flowchart_patch",
            json!({ "add_nodes": "not-an-array" }),
        );
        assert_eq!(bad_patch["isError"], true);

        let unknown_node = call_tool(
            &server,
            "mark_ambiguity",
            json!({ "target": "node", "id": "n_missing", "question": "?" }),
        );
        assert_eq!(unknown_node["isError"], true);

        let unknown_target = call_tool(
            &server,
            "mark_ambiguity",
            json!({ "target": "edge", "id": "e_1", "question": "?" }),
        );
        assert_eq!(unknown_target["isError"], true);

        let missing_question = call_tool(
            &server,
            "mark_ambiguity",
            json!({ "target": "node", "id": "n_goal" }),
        );
        assert_eq!(missing_question["isError"], true);

        let not_an_object = server.handle_message(&json!([1, 2, 3])).unwrap();
        assert_eq!(not_an_object["id"], Value::Null);
        assert_eq!(not_an_object["error"]["code"], -32600);
    }

    #[test]
    fn request_add_project_approval_flow_pending_then_existing_after_approve() {
        let root = TempDir::new("approval-flow");
        let project_dir = root.child("my-service");
        let (server, counter, state) = server_for_project_dir(root.path());

        let first = call_tool(
            &server,
            "request_add_project",
            json!({
                "path": project_dir.display().to_string(),
                "requester": "qa-agent"
            }),
        );
        assert_eq!(first["isError"], false);
        let pending: Value = serde_json::from_str(tool_text(&first)).unwrap();
        assert_eq!(pending["status"], "pending");
        assert_eq!(pending["name"], "my-service");
        let request_id = pending["request_id"].as_str().unwrap().to_string();
        assert!(request_id.starts_with("req_"));
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        {
            let guard = state.read().unwrap();
            assert_eq!(guard.index.pending_requests.len(), 1);
            assert_eq!(
                guard.index.pending_requests[0].requester.as_deref(),
                Some("qa-agent")
            );
            assert_eq!(guard.index.projects.len(), 1);
        }

        let repeated = call_tool(
            &server,
            "request_add_project",
            json!({
                "path": format!("{}/", project_dir.display()),
                "name": "另一个名字"
            }),
        );
        assert_eq!(repeated["isError"], false);
        let again: Value = serde_json::from_str(tool_text(&repeated)).unwrap();
        assert_eq!(
            again,
            json!({ "status": "pending", "request_id": request_id, "name": "my-service" })
        );
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        assert_eq!(state.read().unwrap().index.pending_requests.len(), 1);

        let (project_id, canvas_id) = {
            let mut guard = state.write().unwrap();
            let (project_id, canvas_id) = guard.approve_request(&request_id).unwrap();
            assert_eq!(
                guard.index.active_project.as_deref(),
                Some(project_id.as_str())
            );
            assert_eq!(
                guard.index.active_canvas.as_deref(),
                Some(canvas_id.as_str())
            );
            (project_id, canvas_id)
        };

        let after_approve = call_tool(
            &server,
            "request_add_project",
            json!({ "path": project_dir.display().to_string() }),
        );
        assert_eq!(after_approve["isError"], false);
        let existing: Value = serde_json::from_str(tool_text(&after_approve)).unwrap();
        assert_eq!(
            existing,
            json!({
                "status": "existing",
                "project_id": project_id,
                "canvas_id": canvas_id,
                "name": "my-service"
            })
        );
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        assert_eq!(state.read().unwrap().index.projects.len(), 2);

        let targeted = call_tool(
            &server,
            "get_canvas_state",
            json!({ "project": project_id }),
        );
        assert_eq!(targeted["isError"], false);
        let canvas: Value = serde_json::from_str(tool_text(&targeted)).unwrap();
        assert_eq!(canvas["flowchart"]["nodes"], json!([]));
        assert_eq!(canvas["sequence"]["steps"], json!([]));
        assert_eq!(canvas["selection"]["nodes"], json!([]));

        let active = call_tool(&server, "get_canvas_state", json!({}));
        assert_eq!(active["isError"], false);
        let active_canvas: Value = serde_json::from_str(tool_text(&active)).unwrap();
        assert_eq!(active_canvas["flowchart"]["nodes"], json!([]));
    }

    #[test]
    fn request_add_project_direct_mode_creates_and_activates_project() {
        let root = TempDir::new("direct-flow");
        let project_dir = root.child("direct-app");
        let (server, counter, state) = server_for_project_dir(root.path());
        state.write().unwrap().index.settings.agent_project_mode = AgentProjectMode::Direct;

        let created = call_tool(
            &server,
            "request_add_project",
            json!({
                "path": project_dir.display().to_string(),
                "name": "直接项目",
                "requester": "agent"
            }),
        );
        assert_eq!(created["isError"], false);
        let payload: Value = serde_json::from_str(tool_text(&created)).unwrap();
        assert_eq!(payload["status"], "created");
        assert_eq!(payload["name"], "直接项目");
        let project_id = payload["project_id"].as_str().unwrap().to_string();
        let canvas_id = payload["canvas_id"].as_str().unwrap().to_string();
        assert!(project_id.starts_with("p_"));
        assert!(canvas_id.starts_with("c_"));
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        {
            let guard = state.read().unwrap();
            assert_eq!(
                guard.index.active_project.as_deref(),
                Some(project_id.as_str())
            );
            assert_eq!(
                guard.index.active_canvas.as_deref(),
                Some(canvas_id.as_str())
            );
            assert!(guard.index.pending_requests.is_empty());
            let project = guard.project(&project_id).unwrap();
            assert_eq!(project.canvases.len(), 1);
            assert_eq!(project.canvases[0].id, canvas_id);
            assert_eq!(project.canvases[0].name, canvas_ir::DEFAULT_CANVAS_NAME);
        }

        let active = call_tool(&server, "get_canvas_state", json!({}));
        assert_eq!(active["isError"], false);
        let active_canvas: Value = serde_json::from_str(tool_text(&active)).unwrap();
        assert_eq!(active_canvas["flowchart"]["nodes"], json!([]));

        let repeated = call_tool(
            &server,
            "request_add_project",
            json!({
                "path": format!("{}/", project_dir.display()),
                "name": "另一个名字"
            }),
        );
        assert_eq!(repeated["isError"], false);
        let existing: Value = serde_json::from_str(tool_text(&repeated)).unwrap();
        assert_eq!(
            existing,
            json!({
                "status": "existing",
                "project_id": project_id,
                "canvas_id": canvas_id,
                "name": "直接项目"
            })
        );
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        assert_eq!(state.read().unwrap().index.projects.len(), 2);
    }

    #[test]
    fn request_add_project_validates_path_and_optional_argument_types() {
        let root = TempDir::new("request-validation");
        let (server, counter, state) = server_for_project_dir(root.path());
        let file = root.path().join("file.txt");
        fs::write(&file, "x").unwrap();
        let ok_dir = root.child("ok-dir");

        for arguments in [
            json!({}),
            json!({ "path": 42 }),
            json!({ "path": null }),
            json!({ "path": "" }),
            json!({ "path": "   " }),
            json!({ "path": "/definitely/missing/aw-mcp-project" }),
            json!({ "path": file.display().to_string() }),
            json!({ "path": ok_dir.display().to_string(), "name": 7 }),
            json!({ "path": ok_dir.display().to_string(), "requester": true }),
        ] {
            let result = call_tool(&server, "request_add_project", arguments.clone());
            assert_eq!(result["isError"], true, "expected error for {arguments}");
        }
        assert_eq!(counter.load(Ordering::SeqCst), 0);
        {
            let guard = state.read().unwrap();
            assert!(guard.index.pending_requests.is_empty());
            assert_eq!(guard.index.projects.len(), 1);
        }

        let missing_path = call_tool(&server, "request_add_project", json!({}));
        assert_eq!(
            tool_text(&missing_path),
            "Missing required string argument 'path'"
        );
        let bad_path_type = call_tool(&server, "request_add_project", json!({ "path": 42 }));
        assert_eq!(
            tool_text(&bad_path_type),
            "Invalid 'path': expected a string"
        );
    }

    #[test]
    fn list_canvases_and_create_canvas_work_by_id_path_and_default_names() {
        let root = TempDir::new("canvas-tools");
        let dir_a = root.child("project-a");
        let dir_b = root.child("project-b");
        let (server, counter, state) = server_for_project_dir(root.path());

        let (a_id, a_main, b_id, b_main) = {
            let mut guard = state.write().unwrap();
            let (a_id, a_main) = guard
                .create_project(
                    "项目A",
                    &dir_a.display().to_string(),
                    canvas_ir::DEFAULT_CANVAS_NAME,
                    CanvasState::default(),
                )
                .unwrap();
            let (b_id, b_main) = guard
                .create_project(
                    "项目B",
                    &dir_b.display().to_string(),
                    canvas_ir::DEFAULT_CANVAS_NAME,
                    CanvasState::default(),
                )
                .unwrap();
            assert!(guard.set_active(&b_id, &b_main));
            (a_id, a_main, b_id, b_main)
        };

        for (tool, arguments) in [
            ("list_canvases", json!({})),
            ("list_canvases", json!({ "project": 5 })),
            ("list_canvases", json!({ "project": "missing" })),
            ("create_canvas", json!({})),
            ("create_canvas", json!({ "project": 5 })),
            ("create_canvas", json!({ "project": "missing" })),
        ] {
            let result = call_tool(&server, tool, arguments.clone());
            assert_eq!(result["isError"], true, "{tool} should reject {arguments}");
        }
        assert_eq!(counter.load(Ordering::SeqCst), 0);

        let listed_by_id = call_tool(&server, "list_canvases", json!({ "project": a_id }));
        assert_eq!(listed_by_id["isError"], false);
        let payload: Value = serde_json::from_str(tool_text(&listed_by_id)).unwrap();
        assert_eq!(payload["project_id"], a_id);
        assert_eq!(payload["name"], "项目A");
        assert_eq!(
            payload["path"],
            fs::canonicalize(&dir_a).unwrap().display().to_string()
        );
        assert_eq!(
            payload["canvases"],
            json!([{
                "canvas_id": a_main,
                "name": canvas_ir::DEFAULT_CANVAS_NAME,
                "is_main": true
            }])
        );

        let listed_by_path = call_tool(
            &server,
            "list_canvases",
            json!({ "project": format!("{}/./", dir_b.display()) }),
        );
        assert_eq!(listed_by_path["isError"], false);
        let payload: Value = serde_json::from_str(tool_text(&listed_by_path)).unwrap();
        assert_eq!(payload["project_id"], b_id);
        assert_eq!(payload["name"], "项目B");
        assert_eq!(
            payload["canvases"],
            json!([{
                "canvas_id": b_main,
                "name": canvas_ir::DEFAULT_CANVAS_NAME,
                "is_main": true
            }])
        );
        assert_eq!(counter.load(Ordering::SeqCst), 0);

        let unnamed2 = call_tool(&server, "create_canvas", json!({ "project": a_id }));
        assert_eq!(unnamed2["isError"], false);
        let payload: Value = serde_json::from_str(tool_text(&unnamed2)).unwrap();
        assert_eq!(payload["project_id"], a_id);
        assert_eq!(payload["name"], "画布 2");
        let canvas2 = payload["canvas_id"].as_str().unwrap().to_string();
        assert!(canvas2.starts_with("c_"));
        assert_ne!(canvas2, a_main);
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        {
            let guard = state.read().unwrap();
            assert_eq!(guard.index.active_project.as_deref(), Some(b_id.as_str()));
            assert_eq!(guard.index.active_canvas.as_deref(), Some(b_main.as_str()));
            assert_eq!(guard.canvas(&canvas2), Some(&CanvasState::default()));
        }

        let unnamed3 = call_tool(
            &server,
            "create_canvas",
            json!({ "project": a_id, "name": "   " }),
        );
        assert_eq!(unnamed3["isError"], false);
        let payload: Value = serde_json::from_str(tool_text(&unnamed3)).unwrap();
        assert_eq!(payload["name"], "画布 3");
        let canvas3 = payload["canvas_id"].as_str().unwrap().to_string();
        assert_ne!(canvas3, canvas2);
        assert_eq!(counter.load(Ordering::SeqCst), 2);

        let named = call_tool(
            &server,
            "create_canvas",
            json!({ "project": b_id, "name": "设计稿" }),
        );
        assert_eq!(named["isError"], false);
        let payload: Value = serde_json::from_str(tool_text(&named)).unwrap();
        assert_eq!(payload["project_id"], b_id);
        assert_eq!(payload["name"], "设计稿");
        let design_b = payload["canvas_id"].as_str().unwrap().to_string();
        assert_ne!(design_b, b_main);
        assert_eq!(counter.load(Ordering::SeqCst), 3);

        let duplicate_name = call_tool(
            &server,
            "create_canvas",
            json!({ "project": b_id, "name": "设计稿" }),
        );
        assert_eq!(duplicate_name["isError"], false);
        let payload: Value = serde_json::from_str(tool_text(&duplicate_name)).unwrap();
        let duplicate_id = payload["canvas_id"].as_str().unwrap().to_string();
        assert_ne!(duplicate_id, design_b);
        assert_eq!(payload["name"], "设计稿");
        assert_eq!(counter.load(Ordering::SeqCst), 4);

        let bad_name = call_tool(
            &server,
            "create_canvas",
            json!({ "project": a_id, "name": 9 }),
        );
        assert_eq!(bad_name["isError"], true);
        assert_eq!(tool_text(&bad_name), "Invalid 'name': expected a string");
        assert_eq!(counter.load(Ordering::SeqCst), 4);

        let listed = call_tool(&server, "list_canvases", json!({ "project": a_id }));
        assert_eq!(listed["isError"], false);
        let payload: Value = serde_json::from_str(tool_text(&listed)).unwrap();
        let canvases = payload["canvases"].as_array().unwrap();
        assert_eq!(canvases.len(), 3);
        let flags: Vec<bool> = canvases
            .iter()
            .map(|canvas| canvas["is_main"].as_bool().unwrap())
            .collect();
        assert_eq!(flags, vec![true, false, false]);
        let names: Vec<&str> = canvases
            .iter()
            .map(|canvas| canvas["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            vec![
                canvas_ir::DEFAULT_CANVAS_NAME,
                "画布 2",
                "画布 3"
            ]
        );
        {
            let guard = state.read().unwrap();
            assert_eq!(guard.index.active_project.as_deref(), Some(b_id.as_str()));
            assert_eq!(guard.index.active_canvas.as_deref(), Some(b_main.as_str()));
        }
    }

    #[test]
    fn existing_tools_target_project_and_canvas_arguments() {
        let fixture = targeting_fixture();

        let targeted_patch = call_tool(
            &fixture.server,
            "apply_flowchart_patch",
            json!({
                "project": fixture.a_id,
                "canvas": fixture.a_design,
                "add_nodes": [{ "id": "n_target", "kind": "Task", "label": "目标画布节点" }]
            }),
        );
        assert_eq!(targeted_patch["isError"], false);
        assert_eq!(fixture.counter.load(Ordering::SeqCst), 1);
        {
            let guard = fixture.state.read().unwrap();
            assert!(guard
                .canvas(&fixture.a_design)
                .unwrap()
                .flowchart
                .nodes
                .iter()
                .any(|node| node.id == "n_target"));
            assert!(!guard
                .canvas(&fixture.a_main)
                .unwrap()
                .flowchart
                .nodes
                .iter()
                .any(|node| node.id == "n_target"));
            assert!(!guard
                .canvas(&fixture.b_main)
                .unwrap()
                .flowchart
                .nodes
                .iter()
                .any(|node| node.id == "n_target"));
        }

        let main_patch = call_tool(
            &fixture.server,
            "apply_flowchart_patch",
            json!({
                "project": fixture.a_id,
                "add_nodes": [{ "id": "n_main", "kind": "Task", "label": "主画布节点" }]
            }),
        );
        assert_eq!(main_patch["isError"], false);
        assert_eq!(fixture.counter.load(Ordering::SeqCst), 2);
        {
            let guard = fixture.state.read().unwrap();
            assert!(guard
                .canvas(&fixture.a_main)
                .unwrap()
                .flowchart
                .nodes
                .iter()
                .any(|node| node.id == "n_main"));
            assert!(!guard
                .canvas(&fixture.a_design)
                .unwrap()
                .flowchart
                .nodes
                .iter()
                .any(|node| node.id == "n_main"));
            assert!(!guard
                .canvas(&fixture.b_main)
                .unwrap()
                .flowchart
                .nodes
                .iter()
                .any(|node| node.id == "n_main"));
        }

        let active_patch = call_tool(
            &fixture.server,
            "apply_flowchart_patch",
            json!({
                "add_nodes": [{ "id": "n_active", "kind": "Task", "label": "Active B 节点" }]
            }),
        );
        assert_eq!(active_patch["isError"], false);
        assert_eq!(fixture.counter.load(Ordering::SeqCst), 3);
        {
            let guard = fixture.state.read().unwrap();
            assert!(guard
                .canvas(&fixture.b_main)
                .unwrap()
                .flowchart
                .nodes
                .iter()
                .any(|node| node.id == "n_active"));
            assert!(!guard
                .canvas(&fixture.a_design)
                .unwrap()
                .flowchart
                .nodes
                .iter()
                .any(|node| node.id == "n_active"));
        }

        let seq_patch = call_tool(
            &fixture.server,
            "apply_sequence_patch",
            json!({
                "project": fixture.a_id,
                "canvas": "设计稿",
                "add_participants": [
                    { "id": "p_client", "label": "Client", "kind": "Client" },
                    { "id": "p_gateway", "label": "Gateway", "kind": "Service" }
                ],
                "add_steps": [{
                    "id": "s_design",
                    "from": "p_client",
                    "to": "p_gateway",
                    "label": "设计步骤"
                }]
            }),
        );
        assert_eq!(seq_patch["isError"], false);
        let seq_outcome: Value = serde_json::from_str(tool_text(&seq_patch)).unwrap();
        assert_eq!(seq_outcome["added_steps"], json!(["s_design"]));
        assert_eq!(fixture.counter.load(Ordering::SeqCst), 4);
        {
            let guard = fixture.state.read().unwrap();
            assert!(guard
                .canvas(&fixture.a_design)
                .unwrap()
                .sequence
                .steps
                .iter()
                .any(|step| step.id == "s_design"));
            assert!(guard
                .canvas(&fixture.a_main)
                .unwrap()
                .sequence
                .steps
                .is_empty());
            assert!(guard
                .canvas(&fixture.b_main)
                .unwrap()
                .sequence
                .steps
                .is_empty());
        }

        let by_project = call_tool(
            &fixture.server,
            "get_canvas_state",
            json!({ "project": fixture.a_id }),
        );
        assert_eq!(by_project["isError"], false);
        let canvas: Value = serde_json::from_str(tool_text(&by_project)).unwrap();
        let node_ids: Vec<&str> = canvas["flowchart"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["id"].as_str().unwrap())
            .collect();
        assert_eq!(node_ids, vec!["n_main"]);
        assert_eq!(canvas["sequence"]["steps"], json!([]));

        let by_project_path = call_tool(
            &fixture.server,
            "get_canvas_state",
            json!({ "project": fixture.dir_a.display().to_string() }),
        );
        assert_eq!(by_project_path["isError"], false);
        assert!(tool_text(&by_project_path).contains("主画布节点"));
        assert!(!tool_text(&by_project_path).contains("目标画布节点"));

        let by_canvas_id = call_tool(
            &fixture.server,
            "get_canvas_state",
            json!({ "canvas": fixture.a_design }),
        );
        assert_eq!(by_canvas_id["isError"], false);
        let canvas: Value = serde_json::from_str(tool_text(&by_canvas_id)).unwrap();
        let node_ids: Vec<&str> = canvas["flowchart"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["id"].as_str().unwrap())
            .collect();
        assert_eq!(node_ids, vec!["n_target"]);
        assert_eq!(canvas["sequence"]["steps"][0]["id"], "s_design");

        let by_canvas_name = call_tool(
            &fixture.server,
            "get_canvas_state",
            json!({ "canvas": "设计稿" }),
        );
        assert_eq!(by_canvas_name["isError"], false);
        assert!(tool_text(&by_canvas_name).contains("n_target"));

        let by_active = call_tool(&fixture.server, "get_canvas_state", json!({}));
        assert_eq!(by_active["isError"], false);
        let canvas: Value = serde_json::from_str(tool_text(&by_active)).unwrap();
        let node_ids: Vec<&str> = canvas["flowchart"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["id"].as_str().unwrap())
            .collect();
        assert_eq!(node_ids, vec!["n_active"]);
        assert_eq!(canvas["sequence"]["steps"], json!([]));

        let bad_project = call_tool(
            &fixture.server,
            "get_canvas_state",
            json!({ "project": 5 }),
        );
        assert_eq!(bad_project["isError"], true);
        assert_eq!(
            tool_text(&bad_project),
            "Invalid 'project': expected a string"
        );
        let bad_canvas = call_tool(
            &fixture.server,
            "get_canvas_state",
            json!({ "canvas": true }),
        );
        assert_eq!(bad_canvas["isError"], true);
        assert_eq!(
            tool_text(&bad_canvas),
            "Invalid 'canvas': expected a string"
        );

        let unknown_project = call_tool(
            &fixture.server,
            "get_canvas_state",
            json!({ "project": "missing" }),
        );
        assert_eq!(unknown_project["isError"], true);
        assert_eq!(tool_text(&unknown_project), "项目不存在");

        let unknown_canvas = call_tool(
            &fixture.server,
            "get_canvas_state",
            json!({ "project": fixture.a_id, "canvas": "missing" }),
        );
        assert_eq!(unknown_canvas["isError"], true);
        assert_eq!(tool_text(&unknown_canvas), "画布不存在");

        let unknown_canvas_only = call_tool(
            &fixture.server,
            "get_canvas_state",
            json!({ "canvas": "missing" }),
        );
        assert_eq!(unknown_canvas_only["isError"], true);
        assert_eq!(tool_text(&unknown_canvas_only), "画布不存在");

        let bad_write = call_tool(
            &fixture.server,
            "apply_flowchart_patch",
            json!({ "project": 5, "add_nodes": [] }),
        );
        assert_eq!(bad_write["isError"], true);
        assert_eq!(
            tool_text(&bad_write),
            "Invalid 'project': expected a string"
        );

        {
            let mut guard = fixture.state.write().unwrap();
            let a_id = fixture.a_id.clone();
            let b_id = fixture.b_id.clone();
            guard
                .create_canvas(&a_id, "重复", CanvasState::default())
                .unwrap();
            guard
                .create_canvas(&a_id, "重复", CanvasState::default())
                .unwrap();
            guard
                .create_canvas(&a_id, "共享", CanvasState::default())
                .unwrap();
            guard
                .create_canvas(&b_id, "共享", CanvasState::default())
                .unwrap();
        }
        let duplicate_name = call_tool(
            &fixture.server,
            "get_canvas_state",
            json!({ "project": fixture.a_id, "canvas": "重复" }),
        );
        assert_eq!(duplicate_name["isError"], true);
        assert!(tool_text(&duplicate_name).contains("不唯一"));

        let project_scoped_shared = call_tool(
            &fixture.server,
            "get_canvas_state",
            json!({ "project": fixture.a_id, "canvas": "共享" }),
        );
        assert_eq!(project_scoped_shared["isError"], false);
        let shared_ambiguous = call_tool(
            &fixture.server,
            "get_canvas_state",
            json!({ "canvas": "共享" }),
        );
        assert_eq!(shared_ambiguous["isError"], true);
        assert!(tool_text(&shared_ambiguous).contains("不唯一"));

        assert_eq!(fixture.counter.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn mark_ambiguity_context_and_mermaid_respect_target_arguments() {
        let fixture = targeting_fixture();

        let design_patch = call_tool(
            &fixture.server,
            "apply_flowchart_patch",
            json!({
                "project": fixture.a_id,
                "canvas": fixture.a_design,
                "add_nodes": [{ "id": "n_target", "kind": "Decision", "label": "目标画布节点" }]
            }),
        );
        assert_eq!(design_patch["isError"], false);
        let main_patch = call_tool(
            &fixture.server,
            "apply_flowchart_patch",
            json!({
                "project": fixture.a_id,
                "add_nodes": [{ "id": "n_main", "kind": "Task", "label": "主画布节点" }]
            }),
        );
        assert_eq!(main_patch["isError"], false);
        assert_eq!(fixture.counter.load(Ordering::SeqCst), 2);

        let ambiguity = call_tool(
            &fixture.server,
            "mark_ambiguity",
            json!({
                "project": fixture.a_id,
                "canvas": fixture.a_design,
                "target": "node",
                "id": "n_target",
                "question": "这个节点需要确认吗？"
            }),
        );
        assert_eq!(ambiguity["isError"], false);
        let payload: Value = serde_json::from_str(tool_text(&ambiguity)).unwrap();
        assert_eq!(
            payload,
            json!({ "ok": true, "target": "node", "id": "n_target" })
        );
        assert_eq!(fixture.counter.load(Ordering::SeqCst), 3);
        {
            let guard = fixture.state.read().unwrap();
            let node = guard
                .canvas(&fixture.a_design)
                .unwrap()
                .flowchart
                .nodes
                .iter()
                .find(|node| node.id == "n_target")
                .unwrap();
            assert_eq!(node.ambiguity.as_deref(), Some("这个节点需要确认吗？"));
            assert_eq!(node.resolution, None);
            let main_node = guard
                .canvas(&fixture.a_main)
                .unwrap()
                .flowchart
                .nodes
                .iter()
                .find(|node| node.id == "n_main")
                .unwrap();
            assert_eq!(main_node.ambiguity, None);
            assert!(guard
                .canvas(&fixture.b_main)
                .unwrap()
                .flowchart
                .nodes
                .is_empty());
        }

        let main_ambiguity = call_tool(
            &fixture.server,
            "mark_ambiguity",
            json!({
                "project": fixture.a_id,
                "target": "node",
                "id": "n_main",
                "question": "主画布问题？"
            }),
        );
        assert_eq!(main_ambiguity["isError"], false);
        assert_eq!(fixture.counter.load(Ordering::SeqCst), 4);
        {
            let guard = fixture.state.read().unwrap();
            let main_node = guard
                .canvas(&fixture.a_main)
                .unwrap()
                .flowchart
                .nodes
                .iter()
                .find(|node| node.id == "n_main")
                .unwrap();
            assert_eq!(main_node.ambiguity.as_deref(), Some("主画布问题？"));
            let design_node = guard
                .canvas(&fixture.a_design)
                .unwrap()
                .flowchart
                .nodes
                .iter()
                .find(|node| node.id == "n_target")
                .unwrap();
            assert_eq!(design_node.ambiguity.as_deref(), Some("这个节点需要确认吗？"));
        }

        let missing = call_tool(
            &fixture.server,
            "mark_ambiguity",
            json!({
                "project": fixture.a_id,
                "canvas": fixture.a_design,
                "target": "node",
                "id": "n_missing",
                "question": "?"
            }),
        );
        assert_eq!(missing["isError"], true);
        assert_eq!(fixture.counter.load(Ordering::SeqCst), 4);

        {
            let mut guard = fixture.state.write().unwrap();
            guard
                .canvas_mut(&fixture.a_design)
                .unwrap()
                .selection
                .nodes = vec!["n_target".to_string()];
        }

        let context = call_tool(
            &fixture.server,
            "get_selected_context",
            json!({ "project": fixture.a_id, "canvas": fixture.a_design }),
        );
        assert_eq!(context["isError"], false);
        let context: Value = serde_json::from_str(tool_text(&context)).unwrap();
        assert_eq!(context["selection"]["nodes"], json!(["n_target"]));
        let context_nodes: Vec<&str> = context["flowchart"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["id"].as_str().unwrap())
            .collect();
        assert_eq!(context_nodes, vec!["n_target"]);
        assert_eq!(
            context["flowchart"]["unresolved_decisions"][0]["id"],
            "n_target"
        );

        let canvas_only_context = call_tool(
            &fixture.server,
            "get_selected_context",
            json!({ "canvas": fixture.a_design }),
        );
        assert_eq!(canvas_only_context["isError"], false);
        assert!(tool_text(&canvas_only_context).contains("n_target"));

        let main_context = call_tool(
            &fixture.server,
            "get_selected_context",
            json!({ "project": fixture.a_id }),
        );
        assert_eq!(main_context["isError"], false);
        let main_context: Value = serde_json::from_str(tool_text(&main_context)).unwrap();
        assert_eq!(main_context["selection"]["nodes"], json!([]));
        assert_eq!(main_context["flowchart"]["nodes"], json!([]));

        let active_context = call_tool(&fixture.server, "get_selected_context", json!({}));
        assert_eq!(active_context["isError"], false);
        let active_context: Value = serde_json::from_str(tool_text(&active_context)).unwrap();
        assert_eq!(active_context["selection"]["nodes"], json!([]));
        assert_eq!(fixture.counter.load(Ordering::SeqCst), 4);

        let mermaid = call_tool(
            &fixture.server,
            "export_mermaid",
            json!({ "project": fixture.a_id, "canvas": fixture.a_design }),
        );
        assert_eq!(mermaid["isError"], false);
        let mermaid_text = tool_text(&mermaid);
        assert!(mermaid_text.contains("flowchart TD"));
        assert!(mermaid_text.contains("目标画布节点"));
        assert!(!mermaid_text.contains("主画布节点"));

        let main_mermaid = call_tool(
            &fixture.server,
            "export_mermaid",
            json!({ "project": fixture.a_id }),
        );
        assert_eq!(main_mermaid["isError"], false);
        let main_mermaid_text = tool_text(&main_mermaid);
        assert!(main_mermaid_text.contains("主画布节点"));
        assert!(!main_mermaid_text.contains("目标画布节点"));

        let sequence_mermaid = call_tool(
            &fixture.server,
            "export_mermaid",
            json!({ "diagram": "sequence", "canvas": fixture.a_design }),
        );
        assert_eq!(sequence_mermaid["isError"], false);
        assert!(tool_text(&sequence_mermaid).contains("sequenceDiagram"));

        let active_mermaid = call_tool(&fixture.server, "export_mermaid", json!({}));
        assert_eq!(active_mermaid["isError"], false);
        assert!(!tool_text(&active_mermaid).contains("目标画布节点"));
        assert!(!tool_text(&active_mermaid).contains("主画布节点"));
        assert_eq!(fixture.counter.load(Ordering::SeqCst), 4);
    }
}
