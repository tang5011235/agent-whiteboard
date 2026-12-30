use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use canvas_ir::mermaid::DiagramKind;
use canvas_ir::{CanvasState, Workspace, WorkspacePaths};
use eframe::egui;
use egui::{Align, Layout, RichText};

use crate::dialogs::{self, DialogAction, DialogState};
use crate::inspector::InspectorState;
use crate::project_panel::{self, ProjectPanelAction};
use crate::settings_center::{self, SettingsAction};
use crate::theme;
use crate::viewport::Viewport;

const AUTOSAVE_DEBOUNCE: Duration = Duration::from_millis(500);
const AUTOSAVE_REPAINT: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ViewKind {
    Flowchart,
    Sequence,
}

#[derive(Clone, Copy)]
enum TopBarAction {
    Open,
    SaveAs,
    ExportMermaid,
    Settings,
}

pub struct WhiteboardApp {
    pub state: Arc<RwLock<Workspace>>,
    pub paths: WorkspacePaths,
    pub view: ViewKind,
    pub flow_viewports: HashMap<String, Viewport>,
    pub seq_viewports: HashMap<String, Viewport>,
    pub inspector: InspectorState,
    pub theme_mode: theme::ThemeMode,
    pub last_saved_index: String,
    pub saved_canvases: HashMap<String, String>,
    pub save_since: Option<Instant>,
    pub save_status: String,
    pub mcp_connected: bool,
    pub mcp_status: String,
    pub mcp_endpoint_text: String,
    pub project_panel_open: bool,
    pub expanded_projects: HashSet<String>,
    pub settings_open: bool,
    pub unread_canvases: HashSet<String>,
    pub last_active_project: Option<String>,
    pub last_active_canvas: Option<String>,
    dialog: Option<DialogState>,
}

impl WhiteboardApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let theme_mode = theme::ThemeMode::default();
        theme::apply(&cc.egui_ctx, theme_mode);
        crate::fonts::install_cjk_fonts(&cc.egui_ctx);

        let paths = canvas_ir::default_workspace_paths();
        let workspace = match canvas_ir::load_or_init_workspace(&paths) {
            Ok(workspace) => workspace,
            Err(err) => {
                eprintln!(
                    "warning: failed to load workspace {}: {err}; using in-memory fallback",
                    paths.workspace_file().display()
                );
                Workspace::new_with_default_project(
                    canvas_ir::DEFAULT_PROJECT_NAME,
                    &paths.data_dir.display().to_string(),
                    canvas_ir::demo_canvas(),
                )
            }
        };
        let (last_saved_index, saved_canvases) = workspace_snapshots(&workspace);
        let last_active_project = workspace.index.active_project.clone();
        let last_active_canvas = workspace.index.active_canvas.clone();
        let mut expanded_projects = HashSet::new();
        if let Some(project_id) = workspace.index.active_project.as_ref() {
            expanded_projects.insert(project_id.clone());
        }
        let state = Arc::new(RwLock::new(workspace));

        let notify: Arc<dyn Fn() + Send + Sync> = {
            let ctx = cc.egui_ctx.clone();
            Arc::new(move || ctx.request_repaint())
        };
        let state_for_bridge = state.clone();
        let (mcp_connected, mcp_status, mcp_endpoint_text) = match mcp_bridge::transport::start_bridge(
            state_for_bridge,
            notify,
            mcp_bridge::transport::BridgeConfig::default(),
        ) {
            Ok(endpoints) => (
                true,
                "● MCP 已连接".to_string(),
                format!(
                    "Unix socket: {}\nHTTP: http://{}/mcp\n工具: get_canvas_state, get_selected_context, apply_flowchart_patch, apply_sequence_patch, mark_ambiguity, export_mermaid, request_add_project, list_canvases, create_canvas",
                    endpoints.socket_path.display(),
                    endpoints.http_addr
                ),
            ),
            Err(err) => (false, "● MCP 未启动".to_string(), err),
        };

        Self {
            state,
            paths,
            view: ViewKind::Flowchart,
            flow_viewports: HashMap::new(),
            seq_viewports: HashMap::new(),
            inspector: InspectorState::default(),
            theme_mode,
            last_saved_index,
            saved_canvases,
            save_since: None,
            save_status: "已保存".to_string(),
            mcp_connected,
            mcp_status,
            mcp_endpoint_text,
            project_panel_open: true,
            expanded_projects,
            settings_open: false,
            unread_canvases: HashSet::new(),
            last_active_project,
            last_active_canvas,
            dialog: None,
        }
    }

    fn snapshot_workspace(&self) -> Workspace {
        self.state.read().unwrap().clone()
    }

    fn current_state(&self) -> (String, HashMap<String, String>) {
        let guard = self.state.read().unwrap();
        workspace_snapshots(&guard)
    }

    fn sync_active_tracking(&mut self) {
        let (active_project, active_canvas) = {
            let guard = self.state.read().unwrap();
            (
                guard.index.active_project.clone(),
                guard.index.active_canvas.clone(),
            )
        };
        if let Some(canvas_id) = active_canvas.as_deref() {
            self.unread_canvases.remove(canvas_id);
        }
        if active_project == self.last_active_project && active_canvas == self.last_active_canvas {
            return;
        }
        if let Some(project_id) = active_project.clone() {
            self.expanded_projects.insert(project_id);
        }
        if active_canvas != self.last_active_canvas {
            self.inspector.draft_target = None;
            self.inspector.resolution_draft.clear();
        }
        self.last_active_project = active_project;
        self.last_active_canvas = active_canvas;
    }

    fn mark_unread_background_canvases(
        &mut self,
        active_canvas_id: Option<&str>,
        current_canvases: &HashMap<String, String>,
    ) {
        for (canvas_id, json) in current_canvases {
            if active_canvas_id == Some(canvas_id.as_str()) {
                continue;
            }
            if self.saved_canvases.get(canvas_id) != Some(json) {
                self.unread_canvases.insert(canvas_id.clone());
            }
        }
    }

    fn autosave(&mut self, ctx: &egui::Context) {
        let (index_json, current_canvases) = self.current_state();
        let active_canvas_id = {
            let guard = self.state.read().unwrap();
            guard.index.active_canvas.clone()
        };
        self.unread_canvases
            .retain(|canvas_id| current_canvases.contains_key(canvas_id));
        self.mark_unread_background_canvases(active_canvas_id.as_deref(), &current_canvases);
        let dirty = index_json != self.last_saved_index
            || current_canvases
                .iter()
                .any(|(id, json)| self.saved_canvases.get(id) != Some(json))
            || self
                .saved_canvases
                .keys()
                .any(|id| !current_canvases.contains_key(id));

        if !dirty {
            if self.save_since.take().is_some() {
                self.save_status = "已保存".to_string();
            }
            return;
        }

        let due = match self.save_since {
            None => {
                self.save_since = Some(Instant::now());
                self.save_status = "保存中…".to_string();
                ctx.request_repaint_after(AUTOSAVE_REPAINT);
                return;
            }
            Some(since) => since.elapsed() >= AUTOSAVE_DEBOUNCE,
        };

        if !due {
            ctx.request_repaint_after(AUTOSAVE_REPAINT);
            return;
        }

        self.flush_dirty_saves();
    }

    fn save_workspace_now(&mut self, all_canvases: bool) -> bool {
        let snapshot = self.snapshot_workspace();
        let (index_json, current_canvases) = workspace_snapshots(&snapshot);
        self.unread_canvases
            .retain(|canvas_id| current_canvases.contains_key(canvas_id));
        self.mark_unread_background_canvases(
            snapshot.index.active_canvas.as_deref(),
            &current_canvases,
        );

        let mut dirty_ids = Vec::new();
        for (canvas_id, json) in &current_canvases {
            if all_canvases || self.saved_canvases.get(canvas_id) != Some(json) {
                dirty_ids.push(canvas_id.clone());
            }
        }
        let index_dirty = index_json != self.last_saved_index;
        let removed = self
            .saved_canvases
            .keys()
            .any(|id| !current_canvases.contains_key(id));
        let needs_save = all_canvases || index_dirty || !dirty_ids.is_empty() || removed;
        if !needs_save {
            return false;
        }

        dirty_ids.sort();
        let mut first_error: Option<std::io::Error> = None;
        for canvas_id in &dirty_ids {
            if let Err(err) = canvas_ir::save_workspace_canvas(&snapshot, &self.paths, canvas_id) {
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
        }
        if let Err(err) = canvas_ir::save_workspace_index(&snapshot, &self.paths) {
            if first_error.is_none() {
                first_error = Some(err);
            }
        }

        self.last_saved_index = index_json;
        self.saved_canvases = current_canvases;
        self.save_since = None;
        self.save_status = match first_error {
            Some(err) => format!("保存失败: {err}"),
            None => "已保存".to_string(),
        };
        true
    }

    fn flush_dirty_saves(&mut self) {
        let saved = self.save_workspace_now(false);
        if !saved && self.save_since.take().is_some() {
            self.save_status = "已保存".to_string();
        }
    }

    fn save_now(&mut self) {
        self.save_workspace_now(true);
    }

    fn switch_active(&mut self, project_id: &str, canvas_id: &str) {
        let current = {
            let guard = self.state.read().unwrap();
            (
                guard.index.active_project.clone(),
                guard.index.active_canvas.clone(),
            )
        };
        if current
            == (
                Some(project_id.to_string()),
                Some(canvas_id.to_string()),
            )
        {
            self.expanded_projects.insert(project_id.to_string());
            return;
        }

        self.flush_dirty_saves();

        let switched = {
            let mut guard = self.state.write().unwrap();
            guard.set_active(project_id, canvas_id)
        };
        if switched {
            self.expanded_projects.insert(project_id.to_string());
            self.inspector.draft_target = None;
            self.inspector.resolution_draft.clear();
            self.save_status = "保存中…".to_string();
        }
    }

    fn active_subtitle(&self) -> String {
        let guard = self.state.read().unwrap();
        let Some(project) = guard.active_project() else {
            return "未打开项目".to_string();
        };
        let Some(canvas_id) = guard.active_canvas_id() else {
            return "未打开项目".to_string();
        };
        let Some(canvas) = project
            .canvases
            .iter()
            .find(|canvas| canvas.id == canvas_id)
        else {
            return "未打开项目".to_string();
        };
        format!("{} / {}", project.name, canvas.name)
    }

    fn default_save_as_path(&self) -> String {
        let guard = self.state.read().unwrap();
        match guard.active_canvas_id() {
            Some(canvas_id) => self
                .paths
                .exports_dir()
                .join(format!("{canvas_id}.json"))
                .display()
                .to_string(),
            None => String::new(),
        }
    }

    fn handle_open(&mut self, path: PathBuf) {
        match canvas_ir::load_canvas(&path) {
            Ok(loaded) => {
                let canonical = match std::fs::canonicalize(&path) {
                    Ok(canonical) => canonical,
                    Err(err) => {
                        self.set_dialog_error(format!("打开失败: {err}"));
                        return;
                    }
                };
                let Some(parent) = canonical.parent() else {
                    self.set_dialog_error("打开失败: 无法确定文件所在目录".to_string());
                    return;
                };
                let Some(parent_str) = parent.to_str() else {
                    self.set_dialog_error("打开失败: 项目路径无效".to_string());
                    return;
                };
                let name = canonical
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .map(str::trim)
                    .filter(|stem| !stem.is_empty())
                    .unwrap_or("导入项目")
                    .to_string();

                let result = {
                    let mut guard = self.state.write().unwrap();
                    guard.create_project(
                        &name,
                        parent_str,
                        canvas_ir::DEFAULT_CANVAS_NAME,
                        loaded,
                    )
                };
                match result {
                    Ok((project_id, canvas_id)) => {
                        let _ = self
                            .state
                            .write()
                            .unwrap()
                            .set_active(&project_id, &canvas_id);
                        self.expanded_projects.insert(project_id);
                        self.inspector.draft_target = None;
                        self.inspector.resolution_draft.clear();
                        self.dialog = None;
                        self.flush_dirty_saves();
                    }
                    Err(err) => self.set_dialog_error(format!("打开失败: {err}")),
                }
            }
            Err(err) => self.set_dialog_error(format!("打开失败: {err}")),
        }
    }

    fn handle_save_as(&mut self, path: PathBuf) {
        let snapshot = { self.state.read().unwrap().active_canvas().cloned() };
        let Some(snapshot) = snapshot else {
            self.set_dialog_error("当前没有活动画布".to_string());
            return;
        };
        match canvas_ir::save_canvas(&snapshot, &path) {
            Ok(()) => {
                self.dialog = None;
            }
            Err(err) => {
                self.set_dialog_error(format!("保存失败: {err}"));
            }
        }
    }

    fn save_mermaid_export(&mut self, kind: DiagramKind, text: &str) {
        let active_canvas_id = {
            let guard = self.state.read().unwrap();
            guard.active_canvas_id().map(str::to_string)
        };
        let Some(canvas_id) = active_canvas_id else {
            self.set_export_feedback(dialogs::Feedback {
                message: "当前没有活动画布".to_string(),
                error: true,
            });
            return;
        };
        let suffix = match kind {
            DiagramKind::Flowchart => "flowchart",
            DiagramKind::Sequence => "sequence",
        };
        let target = self
            .paths
            .exports_dir()
            .join(format!("{canvas_id}-{suffix}.mmd"));
        let result = (|| -> std::io::Result<()> {
            if let Some(parent) = target
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&target, text)
        })();
        let feedback = match result {
            Ok(()) => {
                let display_path = std::fs::canonicalize(&target).unwrap_or(target);
                dialogs::Feedback {
                    message: format!("已保存到 {}", display_path.display()),
                    error: false,
                }
            }
            Err(err) => dialogs::Feedback {
                message: format!("保存失败: {err}"),
                error: true,
            },
        };
        self.set_export_feedback(feedback);
    }

    fn set_export_feedback(&mut self, feedback: dialogs::Feedback) {
        if let Some(DialogState::ExportMermaid { feedback: slot, .. }) = self.dialog.as_mut() {
            *slot = Some(feedback);
        }
    }

    fn set_dialog_error(&mut self, message: String) {
        if let Some(dialog) = self.dialog.as_mut() {
            match dialog {
                DialogState::Open { error, .. }
                | DialogState::SaveAs { error, .. }
                | DialogState::NewProject { error, .. }
                | DialogState::RenameProject { error, .. }
                | DialogState::NewCanvas { error, .. }
                | DialogState::RenameCanvas { error, .. }
                | DialogState::ConfirmRemove { error, .. } => {
                    *error = Some(message);
                }
                DialogState::ExportMermaid { feedback, .. } => {
                    *feedback = Some(dialogs::Feedback {
                        message,
                        error: true,
                    });
                }
            }
        }
    }

    fn handle_new_project(&mut self, name: &str, path: &str) {
        let resolved_name = if name.trim().is_empty() {
            default_project_name_from_path(path)
        } else {
            name.trim().to_string()
        };
        let result = {
            let mut guard = self.state.write().unwrap();
            guard.create_project(
                &resolved_name,
                path,
                canvas_ir::DEFAULT_CANVAS_NAME,
                CanvasState::default(),
            )
        };
        match result {
            Ok((project_id, canvas_id)) => {
                let _ = self
                    .state
                    .write()
                    .unwrap()
                    .set_active(&project_id, &canvas_id);
                self.expanded_projects.insert(project_id);
                self.inspector.draft_target = None;
                self.inspector.resolution_draft.clear();
                self.dialog = None;
                self.flush_dirty_saves();
            }
            Err(err) => self.set_dialog_error(err),
        }
    }

    fn handle_new_canvas(&mut self, project_id: &str, name: &str) {
        let default_name = {
            let guard = self.state.read().unwrap();
            guard
                .project(project_id)
                .map(Workspace::next_canvas_name)
                .unwrap_or_else(|| canvas_ir::DEFAULT_CANVAS_NAME.to_string())
        };
        let resolved_name = if name.trim().is_empty() {
            default_name
        } else {
            name.trim().to_string()
        };
        let result = {
            let mut guard = self.state.write().unwrap();
            guard.create_canvas(project_id, &resolved_name, CanvasState::default())
        };
        match result {
            Ok(canvas_id) => {
                let _ = self
                    .state
                    .write()
                    .unwrap()
                    .set_active(project_id, &canvas_id);
                self.expanded_projects.insert(project_id.to_string());
                self.inspector.draft_target = None;
                self.inspector.resolution_draft.clear();
                self.dialog = None;
                self.flush_dirty_saves();
            }
            Err(err) => self.set_dialog_error(err),
        }
    }

    fn handle_rename_project(&mut self, project_id: &str, name: &str) {
        let result = {
            let mut guard = self.state.write().unwrap();
            guard.rename_project(project_id, name)
        };
        match result {
            Ok(()) => {
                self.dialog = None;
                self.flush_dirty_saves();
            }
            Err(err) => self.set_dialog_error(err),
        }
    }

    fn handle_rename_canvas(&mut self, project_id: &str, canvas_id: &str, name: &str) {
        let result = {
            let mut guard = self.state.write().unwrap();
            guard.rename_canvas(project_id, canvas_id, name)
        };
        match result {
            Ok(()) => {
                self.dialog = None;
                self.flush_dirty_saves();
            }
            Err(err) => self.set_dialog_error(err),
        }
    }

    fn delete_canvas_data_file(&self, project_id: &str, canvas_id: &str) -> Result<(), String> {
        let projects_root = self.paths.data_dir.join("projects");
        if !is_safe_path_component(project_id) || !is_safe_path_component(canvas_id) {
            return Err("画布路径非法，拒绝删除文件".to_string());
        }
        let target = self.paths.canvas_file(project_id, canvas_id);
        if !target.starts_with(&projects_root) {
            return Err("拒绝删除数据目录之外的文件".to_string());
        }
        match std::fs::remove_file(&target) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(format!("删除画布文件失败: {err}")),
        }
    }

    fn delete_project_canvas_files(
        &self,
        project_id: &str,
        canvas_ids: &[String],
    ) -> Result<(), String> {
        for canvas_id in canvas_ids {
            self.delete_canvas_data_file(project_id, canvas_id)?;
        }
        let projects_root = self.paths.data_dir.join("projects");
        if is_safe_path_component(project_id) {
            let project_dir = projects_root.join(project_id);
            if project_dir.starts_with(&projects_root) {
                let _ = std::fs::remove_dir(project_dir);
            }
        }
        Ok(())
    }

    fn remove_project_action(
        &mut self,
        project_id: &str,
        delete_files: bool,
    ) -> Result<(), String> {
        let canvas_ids = {
            let guard = self.state.read().unwrap();
            let project = guard
                .project(project_id)
                .ok_or_else(|| "项目不存在".to_string())?;
            project
                .canvases
                .iter()
                .map(|canvas| canvas.id.clone())
                .collect::<Vec<_>>()
        };

        if delete_files {
            self.delete_project_canvas_files(project_id, &canvas_ids)?;
        }

        self.state
            .write()
            .unwrap()
            .remove_project(project_id)?;

        {
            let guard = self.state.read().unwrap();
            self.expanded_projects
                .retain(|id| guard.project(id).is_some());
            if let Some(active_project) = guard.index.active_project.clone() {
                self.expanded_projects.insert(active_project);
            }
        }
        for canvas_id in &canvas_ids {
            self.flow_viewports.remove(canvas_id);
            self.seq_viewports.remove(canvas_id);
            self.saved_canvases.remove(canvas_id);
            self.unread_canvases.remove(canvas_id);
        }
        self.inspector.draft_target = None;
        self.inspector.resolution_draft.clear();
        Ok(())
    }

    fn remove_canvas_action(
        &mut self,
        project_id: &str,
        canvas_id: &str,
        delete_files: bool,
    ) -> Result<(), String> {
        {
            let guard = self.state.read().unwrap();
            let project = guard
                .project(project_id)
                .ok_or_else(|| "项目不存在".to_string())?;
            if !project
                .canvases
                .iter()
                .any(|canvas| canvas.id == canvas_id)
            {
                return Err("画布不存在".to_string());
            }
            if project.canvases.len() <= 1 {
                return Err("每个项目至少保留一张画布".to_string());
            }
        }

        if delete_files {
            self.delete_canvas_data_file(project_id, canvas_id)?;
        }

        self.state
            .write()
            .unwrap()
            .remove_canvas(project_id, canvas_id)?;

        self.expanded_projects.insert(project_id.to_string());
        self.flow_viewports.remove(canvas_id);
        self.seq_viewports.remove(canvas_id);
        self.saved_canvases.remove(canvas_id);
        self.unread_canvases.remove(canvas_id);
        self.inspector.draft_target = None;
        self.inspector.resolution_draft.clear();
        Ok(())
    }

    fn handle_panel_action(&mut self, ctx: &egui::Context, action: ProjectPanelAction) {
        match action {
            ProjectPanelAction::NewProject => {
                self.dialog = Some(DialogState::new_project());
            }
            ProjectPanelAction::SelectCanvas {
                project_id,
                canvas_id,
            } => self.switch_active(&project_id, &canvas_id),
            ProjectPanelAction::NewCanvas { project_id } => {
                let initial_name = {
                    let guard = self.state.read().unwrap();
                    guard
                        .project(&project_id)
                        .map(Workspace::next_canvas_name)
                        .unwrap_or_else(|| canvas_ir::DEFAULT_CANVAS_NAME.to_string())
                };
                self.dialog = Some(DialogState::new_canvas(project_id, initial_name));
            }
            ProjectPanelAction::RenameProject { project_id } => {
                let current_name = {
                    let guard = self.state.read().unwrap();
                    guard.project(&project_id).map(|project| project.name.clone())
                };
                if let Some(name) = current_name {
                    self.dialog = Some(DialogState::rename_project(project_id, name));
                }
            }
            ProjectPanelAction::RemoveProject { project_id } => {
                let current_name = {
                    let guard = self.state.read().unwrap();
                    guard.project(&project_id).map(|project| project.name.clone())
                };
                if let Some(name) = current_name {
                    self.dialog = Some(DialogState::confirm_remove_project(project_id, name));
                }
            }
            ProjectPanelAction::RenameCanvas {
                project_id,
                canvas_id,
            } => {
                let current_name = {
                    let guard = self.state.read().unwrap();
                    guard.project(&project_id).and_then(|project| {
                        project
                            .canvases
                            .iter()
                            .find(|canvas| canvas.id == canvas_id)
                            .map(|canvas| canvas.name.clone())
                    })
                };
                if let Some(name) = current_name {
                    self.dialog =
                        Some(DialogState::rename_canvas(project_id, canvas_id, name));
                }
            }
            ProjectPanelAction::RemoveCanvas {
                project_id,
                canvas_id,
            } => {
                let current_name = {
                    let guard = self.state.read().unwrap();
                    guard.project(&project_id).and_then(|project| {
                        if project.canvases.len() <= 1 {
                            return None;
                        }
                        project
                            .canvases
                            .iter()
                            .find(|canvas| canvas.id == canvas_id)
                            .map(|canvas| canvas.name.clone())
                    })
                };
                if let Some(name) = current_name {
                    self.dialog =
                        Some(DialogState::confirm_remove_canvas(project_id, canvas_id, name));
                }
            }
            ProjectPanelAction::ApproveRequest { request_id } => {
                let result = {
                    let mut guard = self.state.write().unwrap();
                    guard.approve_request(&request_id)
                };
                match result {
                    Ok((project_id, _canvas_id)) => {
                        self.expanded_projects.insert(project_id);
                        self.inspector.draft_target = None;
                        self.inspector.resolution_draft.clear();
                        self.flush_dirty_saves();
                        if !self.save_status.contains("失败") {
                            self.save_status = "已保存".to_string();
                        }
                        self.sync_active_tracking();
                    }
                    Err(err) => {
                        self.save_status = format!("审批失败: {err}");
                    }
                }
            }
            ProjectPanelAction::RejectRequest { request_id } => {
                let result = {
                    let mut guard = self.state.write().unwrap();
                    guard.reject_request(&request_id)
                };
                match result {
                    Ok(()) => {
                        self.flush_dirty_saves();
                        if !self.save_status.contains("失败") {
                            self.save_status = "已保存".to_string();
                        }
                    }
                    Err(err) => {
                        self.save_status = format!("拒绝失败: {err}");
                    }
                }
            }
        }
        ctx.request_repaint();
    }

    fn handle_dialog_action(&mut self, ctx: &egui::Context, action: DialogAction) {
        match action {
            DialogAction::None => return,
            DialogAction::Close => {
                self.dialog = None;
            }
            DialogAction::Open(path) => self.handle_open(path),
            DialogAction::SaveAs(path) => self.handle_save_as(path),
            DialogAction::SaveMermaid { kind, text } => self.save_mermaid_export(kind, &text),
            DialogAction::NewProject { name, path } => self.handle_new_project(&name, &path),
            DialogAction::RenameProject { project_id, name } => {
                self.handle_rename_project(&project_id, &name);
            }
            DialogAction::NewCanvas { project_id, name } => {
                self.handle_new_canvas(&project_id, &name);
            }
            DialogAction::RenameCanvas {
                project_id,
                canvas_id,
                name,
            } => {
                self.handle_rename_canvas(&project_id, &canvas_id, &name);
            }
            DialogAction::RemoveProject {
                project_id,
                delete_files,
            } => match self.remove_project_action(&project_id, delete_files) {
                Ok(()) => {
                    self.dialog = None;
                    self.flush_dirty_saves();
                }
                Err(err) => self.set_dialog_error(err),
            },
            DialogAction::RemoveCanvas {
                project_id,
                canvas_id,
                delete_files,
            } => match self.remove_canvas_action(&project_id, &canvas_id, delete_files) {
                Ok(()) => {
                    self.dialog = None;
                    self.flush_dirty_saves();
                }
                Err(err) => self.set_dialog_error(err),
            },
        }
        ctx.request_repaint();
    }

    fn show_dialogs(&mut self, ctx: &egui::Context) {
        let action = match self.dialog.as_mut() {
            Some(dialog) => dialogs::show(ctx, dialog),
            None => return,
        };
        self.handle_dialog_action(ctx, action);
    }

    fn show_settings(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mode = {
            let guard = self.state.read().unwrap();
            guard.index.settings.agent_project_mode
        };
        let workspace_file = self.paths.workspace_file();
        let action = settings_center::show(
            ctx,
            mode,
            &self.paths.data_dir,
            &workspace_file,
            &self.mcp_endpoint_text,
        );
        match action {
            SettingsAction::None => {}
            SettingsAction::Close => {
                self.settings_open = false;
            }
            SettingsAction::SetAgentProjectMode(next_mode) => {
                {
                    let mut guard = self.state.write().unwrap();
                    guard.index.settings.agent_project_mode = next_mode;
                }
                self.flush_dirty_saves();
            }
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let subtitle = self.active_subtitle();
        let workspace_file_text = self.paths.workspace_file().display().to_string();
        let mut view = self.view;
        let mut action: Option<TopBarAction> = None;
        let mut save_clicked = false;

        let full_width = ui.available_width();
        let full_height = ui.available_height();
        let tab_size = egui::vec2(76.0, 28.0);
        let tab_gap = 8.0;
        let center_width = tab_size.x * 2.0 + tab_gap;
        let centered_tabs = full_width >= 1320.0;
        let show_subtitle = full_width >= 1100.0;

        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;

            let brand = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                let (badge_rect, _) =
                    ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(badge_rect, 6.0, theme::surface_2());
                ui.painter()
                    .circle_filled(badge_rect.center(), 4.5, theme::primary());

                ui.label(
                    RichText::new("Agent Whiteboard")
                        .strong()
                        .color(theme::text())
                        .size(15.0),
                );
                if show_subtitle {
                    ui.label(
                        RichText::new(&subtitle)
                            .color(theme::muted())
                            .size(13.0),
                    );
                }
            });
            let brand_width = brand.response.rect.width();

            let spacer = if centered_tabs {
                ((full_width - center_width) * 0.5 - brand_width).max(8.0)
            } else {
                8.0
            };
            ui.add_space(spacer);

            ui.allocate_ui_with_layout(
                egui::vec2(center_width, full_height),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_size(egui::vec2(center_width, full_height));
                    ui.spacing_mut().item_spacing.x = tab_gap;

                    if ui
                        .add(
                            egui::Button::selectable(
                                view == ViewKind::Flowchart,
                                RichText::new("流程图").size(13.5),
                            )
                            .min_size(tab_size),
                        )
                        .clicked()
                    {
                        view = ViewKind::Flowchart;
                    }

                    if ui
                        .add(
                            egui::Button::selectable(
                                view == ViewKind::Sequence,
                                RichText::new("时序图").size(13.5),
                            )
                            .min_size(tab_size),
                        )
                        .clicked()
                    {
                        view = ViewKind::Sequence;
                    }
                },
            );

            let controls_width = ui.available_width().max(0.0);
            ui.allocate_ui_with_layout(
                egui::vec2(controls_width, full_height),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.set_min_size(egui::vec2(controls_width, full_height));
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.spacing_mut().button_padding = egui::vec2(7.0, 3.0);

                    let mcp_color = if self.mcp_connected {
                        theme::success()
                    } else {
                        theme::danger()
                    };
                    ui.label(
                        RichText::new(&self.mcp_status)
                            .color(mcp_color)
                            .size(12.0),
                    )
                    .on_hover_text(self.mcp_endpoint_text.as_str());
                    ui.add_space(4.0);

                    let mut selected = self.theme_mode;
                    for mode in [
                        theme::ThemeMode::System,
                        theme::ThemeMode::Dark,
                        theme::ThemeMode::Light,
                    ] {
                        if ui
                            .add(
                                egui::Button::selectable(
                                    selected == mode,
                                    RichText::new(mode.label()).size(12.0),
                                )
                                .min_size(egui::vec2(40.0, 24.0)),
                            )
                            .clicked()
                        {
                            selected = mode;
                        }
                    }
                    if selected != self.theme_mode {
                        self.theme_mode = selected;
                        theme::apply(ui.ctx(), selected);
                    }

                    ui.add_space(4.0);

                    if ui
                        .add(egui::Button::new(RichText::new("导出 Mermaid").size(12.0)))
                        .clicked()
                    {
                        action = Some(TopBarAction::ExportMermaid);
                    }
                    if ui
                        .add(egui::Button::new(RichText::new("设置").size(12.0)))
                        .clicked()
                    {
                        action = Some(TopBarAction::Settings);
                    }
                    if ui
                        .add(egui::Button::new(RichText::new("另存为…").size(12.0)))
                        .clicked()
                    {
                        action = Some(TopBarAction::SaveAs);
                    }
                    if ui
                        .add(egui::Button::new(RichText::new("打开…").size(12.0)))
                        .clicked()
                    {
                        action = Some(TopBarAction::Open);
                    }
                    let save_button = ui
                        .add(egui::Button::new(RichText::new("保存").size(12.0)))
                        .on_hover_text(workspace_file_text.as_str());
                    if save_button.clicked() {
                        save_clicked = true;
                    }

                    ui.add_space(2.0);
                    let status_color = if self.save_status.contains("失败") {
                        theme::danger()
                    } else {
                        theme::muted()
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(&self.save_status)
                                .color(status_color)
                                .size(11.5),
                        )
                        .truncate(),
                    );
                },
            );
        });

        self.view = view;

        if save_clicked {
            self.save_now();
            ui.ctx().request_repaint();
        }

        match action {
            Some(TopBarAction::Open) => {
                self.dialog = Some(DialogState::open(String::new()));
            }
            Some(TopBarAction::SaveAs) => {
                let path = self.default_save_as_path();
                self.dialog = Some(DialogState::save_as(path));
            }
            Some(TopBarAction::ExportMermaid) => {
                let kind = match self.view {
                    ViewKind::Flowchart => DiagramKind::Flowchart,
                    ViewKind::Sequence => DiagramKind::Sequence,
                };
                let dialog = {
                    let guard = self.state.read().unwrap();
                    match guard.active_canvas() {
                        Some(canvas) => {
                            DialogState::export_mermaid(kind, canvas_ir::export_mermaid(canvas, kind))
                        }
                        None => {
                            let mut dialog = DialogState::export_mermaid(kind, String::new());
                            if let DialogState::ExportMermaid { feedback, .. } = &mut dialog {
                                *feedback = Some(dialogs::Feedback {
                                    message: "当前没有活动画布".to_string(),
                                    error: true,
                                });
                            }
                            dialog
                        }
                    }
                };
                self.dialog = Some(dialog);
            }
            Some(TopBarAction::Settings) => {
                self.settings_open = true;
                self.dialog = None;
            }
            None => {}
        }
    }
}

impl eframe::App for WhiteboardApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        theme::sync(ui.ctx());
        self.sync_active_tracking();
        self.autosave(ui.ctx());

        let top_frame = egui::Frame::side_top_panel(ui.style())
            .fill(theme::surface())
            .inner_margin(egui::Margin::symmetric(14, 0));

        egui::Panel::top("top_bar")
            .exact_size(44.0)
            .frame(top_frame)
            .show(ui, |ui| {
                self.top_bar(ui);
            });

        let mut panel_action = None;
        let mut panel_open = self.project_panel_open;
        if panel_open {
            let project_frame = egui::Frame::side_top_panel(ui.style())
                .fill(theme::surface())
                .inner_margin(egui::Margin::symmetric(10, 8));
            egui::Panel::left("project_panel")
                .resizable(true)
                .default_size(220.0)
                .size_range(180.0..=340.0)
                .frame(project_frame)
                .show(ui, |ui| {
                    let workspace = self.state.read().unwrap();
                    panel_action = project_panel::show_expanded(
                        ui,
                        &workspace,
                        &mut panel_open,
                        &mut self.expanded_projects,
                        &self.unread_canvases,
                    );
                });
        } else {
            let rail_frame = egui::Frame::side_top_panel(ui.style())
                .fill(theme::surface())
                .inner_margin(egui::Margin::symmetric(4, 8));
            egui::Panel::left("project_rail")
                .resizable(false)
                .exact_size(40.0)
                .frame(rail_frame)
                .show(ui, |ui| {
                    let workspace = self.state.read().unwrap();
                    project_panel::show_rail(ui, &workspace, &mut panel_open);
                });
        }
        self.project_panel_open = panel_open;
        if let Some(action) = panel_action {
            self.handle_panel_action(ui.ctx(), action);
        }

        let inspector_frame = egui::Frame::side_top_panel(ui.style())
            .fill(theme::surface())
            .inner_margin(egui::Margin::same(12));

        egui::Panel::right("inspector")
            .resizable(true)
            .default_size(320.0)
            .size_range(280.0..=420.0)
            .frame(inspector_frame)
            .show(ui, |ui| {
                let mut guard = self.state.write().unwrap();
                if let Some(canvas) = guard.active_canvas_mut() {
                    crate::inspector::show(ui, canvas, &mut self.inspector);
                } else {
                    self.inspector.draft_target = None;
                    self.inspector.resolution_draft.clear();
                    ui.label(
                        RichText::new("检视")
                            .strong()
                            .color(theme::text())
                            .size(15.0),
                    );
                    ui.add_space(10.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new("当前没有活动画布")
                                .color(theme::muted())
                                .size(12.5),
                        )
                        .wrap(),
                    );
                }
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::bg()))
            .show(ui, |ui| {
                let mut guard = self.state.write().unwrap();
                let active_canvas_id = guard.active_canvas_id().map(str::to_string);
                if let Some(canvas_id) = active_canvas_id {
                    if let Some(canvas) = guard.active_canvas_mut() {
                        match self.view {
                            ViewKind::Flowchart => {
                                let viewport =
                                    self.flow_viewports.entry(canvas_id).or_default();
                                crate::flowchart_view::show(ui, canvas, viewport);
                            }
                            ViewKind::Sequence => {
                                let viewport = self.seq_viewports.entry(canvas_id).or_default();
                                crate::sequence_view::show(ui, canvas, viewport);
                            }
                        }
                    } else {
                        show_empty_canvas_placeholder(ui);
                    }
                } else {
                    show_empty_canvas_placeholder(ui);
                }
            });

        self.show_dialogs(ui.ctx());
        self.show_settings(ui.ctx());
    }
}

fn workspace_snapshots(workspace: &Workspace) -> (String, HashMap<String, String>) {
    let index_json = canvas_ir::workspace_index_to_json(&workspace.index);
    let mut canvases = HashMap::new();
    for project in &workspace.index.projects {
        for meta in &project.canvases {
            if let Some(canvas) = workspace.canvas(&meta.id) {
                canvases.insert(meta.id.clone(), canvas_ir::canvas_to_json(canvas));
            }
        }
    }
    (index_json, canvases)
}

fn default_project_name_from_path(raw_path: &str) -> String {
    let raw_path = raw_path.trim();
    if raw_path.is_empty() {
        return "项目".to_string();
    }
    if let Ok(canonical) = Workspace::canonical_project_path(raw_path) {
        if let Some(name) = Path::new(&canonical)
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            return name.to_string();
        }
    }
    Path::new(raw_path)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("项目")
        .to_string()
}

fn is_safe_path_component(value: &str) -> bool {
    let mut components = Path::new(value).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    )
}

fn show_empty_canvas_placeholder(ui: &mut egui::Ui) {
    ui.centered_and_justified(|ui| {
        ui.add(
            egui::Label::new(
                RichText::new("当前没有打开的画布，请在左侧选择或新建项目")
                    .color(theme::muted())
                    .size(13.0),
            )
            .wrap(),
        );
    });
}
