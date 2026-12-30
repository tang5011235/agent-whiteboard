use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::state::CanvasState;

pub const DEFAULT_PROJECT_NAME: &str = "默认项目";
pub const DEFAULT_CANVAS_NAME: &str = "主画布";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CanvasMeta {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Project {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub canvases: Vec<CanvasMeta>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectRequest {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub requester: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentProjectMode {
    #[default]
    #[serde(rename = "approval")]
    Approval,
    #[serde(rename = "direct")]
    Direct,
}

impl AgentProjectMode {
    pub fn label(self) -> &'static str {
        match self {
            AgentProjectMode::Approval => "待审批",
            AgentProjectMode::Direct => "直接创建",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub agent_project_mode: AgentProjectMode,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceIndex {
    #[serde(default)]
    pub projects: Vec<Project>,
    #[serde(default)]
    pub pending_requests: Vec<ProjectRequest>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub active_project: Option<String>,
    #[serde(default)]
    pub active_canvas: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workspace {
    pub index: WorkspaceIndex,
    pub canvases: BTreeMap<String, CanvasState>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasTarget {
    pub project_id: String,
    pub canvas_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RequestOutcome {
    Existing {
        project_id: String,
        canvas_id: String,
        name: String,
    },
    Pending {
        request_id: String,
        name: String,
    },
    Created {
        project_id: String,
        canvas_id: String,
        name: String,
    },
}

impl Workspace {
    pub fn new_with_default_project(name: &str, path: &str, canvas: CanvasState) -> Workspace {
        let project = Project {
            id: "p_default".to_string(),
            name: name.to_string(),
            path: path.to_string(),
            canvases: vec![CanvasMeta {
                id: "c_main".to_string(),
                name: DEFAULT_CANVAS_NAME.to_string(),
            }],
        };
        let mut canvases = BTreeMap::new();
        canvases.insert("c_main".to_string(), canvas);
        Workspace {
            index: WorkspaceIndex {
                projects: vec![project],
                pending_requests: Vec::new(),
                settings: Settings::default(),
                active_project: Some("p_default".to_string()),
                active_canvas: Some("c_main".to_string()),
            },
            canvases,
        }
    }

    pub fn active_canvas_id(&self) -> Option<&str> {
        self.index.active_canvas.as_deref()
    }

    pub fn active_canvas(&self) -> Option<&CanvasState> {
        self.active_canvas_id().and_then(|id| self.canvases.get(id))
    }

    pub fn active_canvas_mut(&mut self) -> Option<&mut CanvasState> {
        let id = self.index.active_canvas.clone()?;
        self.canvases.get_mut(&id)
    }

    pub fn active_project(&self) -> Option<&Project> {
        let project_id = self.index.active_project.as_deref()?;
        self.project(project_id)
    }

    pub fn project(&self, project_id: &str) -> Option<&Project> {
        self.index
            .projects
            .iter()
            .find(|project| project.id == project_id)
    }

    pub fn project_mut(&mut self, project_id: &str) -> Option<&mut Project> {
        self.index
            .projects
            .iter_mut()
            .find(|project| project.id == project_id)
    }

    pub fn canvas(&self, canvas_id: &str) -> Option<&CanvasState> {
        self.canvases.get(canvas_id)
    }

    pub fn canvas_mut(&mut self, canvas_id: &str) -> Option<&mut CanvasState> {
        self.canvases.get_mut(canvas_id)
    }

    pub fn project_for_canvas(&self, canvas_id: &str) -> Option<&Project> {
        self.index.projects.iter().find(|project| {
            project
                .canvases
                .iter()
                .any(|canvas| canvas.id == canvas_id)
        })
    }

    pub fn find_project(&self, reference: &str) -> Option<&Project> {
        let reference = reference.trim();
        if reference.is_empty() {
            return None;
        }
        if let Some(project) = self
            .index
            .projects
            .iter()
            .find(|project| project.id == reference)
        {
            return Some(project);
        }
        if let Some(project) = self
            .index
            .projects
            .iter()
            .find(|project| project.path.trim() == reference)
        {
            return Some(project);
        }
        let canonical = Self::canonical_project_path(reference).ok()?;
        self.project_for_path(&canonical)
    }

    pub fn set_active(&mut self, project_id: &str, canvas_id: &str) -> bool {
        let valid = self.project(project_id).is_some_and(|project| {
            project
                .canvases
                .iter()
                .any(|canvas| canvas.id == canvas_id)
        });
        if !valid {
            return false;
        }
        self.index.active_project = Some(project_id.to_string());
        self.index.active_canvas = Some(canvas_id.to_string());
        true
    }

    pub fn canvas_target_for(&self, canvas_id: &str) -> Option<CanvasTarget> {
        self.project_for_canvas(canvas_id)
            .map(|project| CanvasTarget {
                project_id: project.id.clone(),
                canvas_id: canvas_id.to_string(),
            })
    }

    pub fn resolve_target(
        &self,
        project: Option<&str>,
        canvas: Option<&str>,
    ) -> Result<CanvasTarget, String> {
        let project_ref = project.map(str::trim).filter(|value| !value.is_empty());
        let canvas_ref = canvas.map(str::trim).filter(|value| !value.is_empty());

        match (project_ref, canvas_ref) {
            (None, None) => {
                let project = self
                    .active_project()
                    .ok_or_else(|| "当前没有活动项目".to_string())?;
                let canvas_id = self
                    .active_canvas_id()
                    .ok_or_else(|| "当前没有活动画布".to_string())?;
                if !project
                    .canvases
                    .iter()
                    .any(|canvas| canvas.id == canvas_id)
                {
                    return Err("当前没有活动画布".to_string());
                }
                Ok(CanvasTarget {
                    project_id: project.id.clone(),
                    canvas_id: canvas_id.to_string(),
                })
            }
            (Some(project_ref), None) => {
                let project = self
                    .find_project(project_ref)
                    .ok_or_else(|| "项目不存在".to_string())?;
                let canvas = project
                    .canvases
                    .first()
                    .ok_or_else(|| "项目没有画布".to_string())?;
                Ok(CanvasTarget {
                    project_id: project.id.clone(),
                    canvas_id: canvas.id.clone(),
                })
            }
            (Some(project_ref), Some(canvas_ref)) => {
                let project = self
                    .find_project(project_ref)
                    .ok_or_else(|| "项目不存在".to_string())?;
                if let Some(canvas) = project
                    .canvases
                    .iter()
                    .find(|canvas| canvas.id == canvas_ref)
                {
                    return Ok(CanvasTarget {
                        project_id: project.id.clone(),
                        canvas_id: canvas.id.clone(),
                    });
                }
                let mut matches = project
                    .canvases
                    .iter()
                    .filter(|canvas| canvas.name == canvas_ref);
                let first = matches.next().ok_or_else(|| "画布不存在".to_string())?;
                if matches.next().is_some() {
                    return Err("画布名称不唯一，请使用画布 ID".to_string());
                }
                Ok(CanvasTarget {
                    project_id: project.id.clone(),
                    canvas_id: first.id.clone(),
                })
            }
            (None, Some(canvas_ref)) => {
                for project in &self.index.projects {
                    if let Some(canvas) = project
                        .canvases
                        .iter()
                        .find(|canvas| canvas.id == canvas_ref)
                    {
                        return Ok(CanvasTarget {
                            project_id: project.id.clone(),
                            canvas_id: canvas.id.clone(),
                        });
                    }
                }
                let mut matches = self.index.projects.iter().flat_map(|project| {
                    project
                        .canvases
                        .iter()
                        .filter(|canvas| canvas.name == canvas_ref)
                        .map(move |canvas| (project, canvas))
                });
                let first = matches.next().ok_or_else(|| "画布不存在".to_string())?;
                if matches.next().is_some() {
                    return Err("画布名称不唯一，请使用画布 ID".to_string());
                }
                Ok(CanvasTarget {
                    project_id: first.0.id.clone(),
                    canvas_id: first.1.id.clone(),
                })
            }
        }
    }

    pub fn canvas_unresolved_count(canvas: &CanvasState) -> usize {
        let nodes = canvas
            .flowchart
            .nodes
            .iter()
            .filter(|node| node.ambiguity.is_some() && node.resolution.is_none())
            .count();
        let steps = canvas
            .sequence
            .steps
            .iter()
            .filter(|step| step.ambiguity.is_some() && step.resolution.is_none())
            .count();
        nodes + steps
    }

    pub fn project_unresolved_count(&self, project_id: &str) -> usize {
        let Some(project) = self.project(project_id) else {
            return 0;
        };
        project
            .canvases
            .iter()
            .filter_map(|meta| self.canvas(&meta.id))
            .map(Self::canvas_unresolved_count)
            .sum()
    }

    pub fn canonical_project_path(raw: &str) -> Result<String, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("项目路径不能为空".to_string());
        }
        let canonical =
            fs::canonicalize(trimmed).map_err(|_| "项目目录不存在或无法访问".to_string())?;
        if !canonical.is_dir() {
            return Err("项目路径不是目录".to_string());
        }
        canonical
            .to_str()
            .map(str::to_string)
            .ok_or_else(|| "项目路径无效".to_string())
    }

    pub fn create_project(
        &mut self,
        name: &str,
        raw_path: &str,
        initial_canvas_name: &str,
        initial_canvas: CanvasState,
    ) -> Result<(String, String), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("项目名称不能为空".to_string());
        }
        let path = Self::canonical_project_path(raw_path)?;
        if self.project_for_path(&path).is_some() {
            return Err("项目路径已存在".to_string());
        }
        let canvas_name = initial_canvas_name.trim();
        let canvas_name = if canvas_name.is_empty() {
            DEFAULT_CANVAS_NAME
        } else {
            canvas_name
        }
        .to_string();
        let project_id = self.next_unique_project_id();
        let canvas_id = self.next_unique_canvas_id();
        self.index.projects.push(Project {
            id: project_id.clone(),
            name: name.to_string(),
            path,
            canvases: vec![CanvasMeta {
                id: canvas_id.clone(),
                name: canvas_name,
            }],
        });
        self.canvases.insert(canvas_id.clone(), initial_canvas);
        Ok((project_id, canvas_id))
    }

    pub fn create_canvas(
        &mut self,
        project_id: &str,
        name: &str,
        canvas: CanvasState,
    ) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("画布名称不能为空".to_string());
        }
        if self.project(project_id).is_none() {
            return Err("项目不存在".to_string());
        }
        let canvas_id = self.next_unique_canvas_id();
        let project = self
            .project_mut(project_id)
            .ok_or_else(|| "项目不存在".to_string())?;
        project.canvases.push(CanvasMeta {
            id: canvas_id.clone(),
            name: name.to_string(),
        });
        self.canvases.insert(canvas_id.clone(), canvas);
        Ok(canvas_id)
    }

    pub fn next_canvas_name(project: &Project) -> String {
        format!("画布 {}", project.canvases.len() + 1)
    }

    pub fn rename_project(&mut self, project_id: &str, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("项目名称不能为空".to_string());
        }
        let project = self
            .project_mut(project_id)
            .ok_or_else(|| "项目不存在".to_string())?;
        project.name = name.to_string();
        Ok(())
    }

    pub fn rename_canvas(
        &mut self,
        project_id: &str,
        canvas_id: &str,
        name: &str,
    ) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("画布名称不能为空".to_string());
        }
        let project = self
            .project_mut(project_id)
            .ok_or_else(|| "项目不存在".to_string())?;
        let canvas = project
            .canvases
            .iter_mut()
            .find(|canvas| canvas.id == canvas_id)
            .ok_or_else(|| "画布不存在".to_string())?;
        canvas.name = name.to_string();
        Ok(())
    }

    pub fn remove_project(&mut self, project_id: &str) -> Result<(), String> {
        let Some(position) = self
            .index
            .projects
            .iter()
            .position(|project| project.id == project_id)
        else {
            return Err("项目不存在".to_string());
        };
        let removed = self.index.projects.remove(position);
        for canvas in &removed.canvases {
            self.canvases.remove(&canvas.id);
        }
        self.normalize_active();
        Ok(())
    }

    pub fn remove_canvas(&mut self, project_id: &str, canvas_id: &str) -> Result<(), String> {
        let was_active_canvas = self.index.active_canvas.as_deref() == Some(canvas_id);
        let project = self
            .project_mut(project_id)
            .ok_or_else(|| "项目不存在".to_string())?;
        let Some(position) = project
            .canvases
            .iter()
            .position(|canvas| canvas.id == canvas_id)
        else {
            return Err("画布不存在".to_string());
        };
        if project.canvases.len() <= 1 {
            return Err("每个项目至少保留一张画布".to_string());
        }
        project.canvases.remove(position);
        self.canvases.remove(canvas_id);
        if was_active_canvas {
            self.index.active_project = Some(project_id.to_string());
            self.index.active_canvas = self
                .project(project_id)
                .and_then(|project| project.canvases.first())
                .map(|canvas| canvas.id.clone());
        }
        Ok(())
    }

    pub fn request_add_project(
        &mut self,
        raw_path: &str,
        name: Option<&str>,
        requester: Option<&str>,
    ) -> Result<RequestOutcome, String> {
        let canonical = Self::canonical_project_path(raw_path)?;

        if let Some(project) = self.project_for_path(&canonical) {
            return Ok(RequestOutcome::Existing {
                project_id: project.id.clone(),
                canvas_id: project
                    .canvases
                    .first()
                    .map(|canvas| canvas.id.clone())
                    .unwrap_or_default(),
                name: project.name.clone(),
            });
        }

        if let Some(request) = self
            .index
            .pending_requests
            .iter()
            .find(|request| Self::stored_path_matches(&request.path, &canonical))
        {
            return Ok(RequestOutcome::Pending {
                request_id: request.id.clone(),
                name: request.name.clone(),
            });
        }

        let name = resolve_requested_name(name, &canonical);
        let requester = requester
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);

        match self.index.settings.agent_project_mode {
            AgentProjectMode::Direct => {
                let (project_id, canvas_id) = self.create_project(
                    &name,
                    &canonical,
                    DEFAULT_CANVAS_NAME,
                    CanvasState::default(),
                )?;
                let _ = self.set_active(&project_id, &canvas_id);
                Ok(RequestOutcome::Created {
                    project_id,
                    canvas_id,
                    name,
                })
            }
            AgentProjectMode::Approval => {
                let request_id = self.next_unique_request_id();
                self.index.pending_requests.push(ProjectRequest {
                    id: request_id.clone(),
                    name: name.clone(),
                    path: canonical,
                    requester,
                });
                Ok(RequestOutcome::Pending { request_id, name })
            }
        }
    }

    pub fn approve_request(&mut self, request_id: &str) -> Result<(String, String), String> {
        let request_id = request_id.trim();
        let request = self
            .index
            .pending_requests
            .iter()
            .find(|request| request.id == request_id)
            .cloned()
            .ok_or_else(|| "待审批请求不存在".to_string())?;
        let name = if request.name.trim().is_empty() {
            default_name_for_path(&request.path)
        } else {
            request.name.trim().to_string()
        };
        let (project_id, canvas_id) = self.create_project(
            &name,
            &request.path,
            DEFAULT_CANVAS_NAME,
            CanvasState::default(),
        )?;
        if !self.set_active(&project_id, &canvas_id) {
            return Err("无法激活新项目".to_string());
        }
        self.index
            .pending_requests
            .retain(|pending| pending.id != request.id);
        Ok((project_id, canvas_id))
    }

    pub fn reject_request(&mut self, request_id: &str) -> Result<(), String> {
        let request_id = request_id.trim();
        let Some(position) = self
            .index
            .pending_requests
            .iter()
            .position(|request| request.id == request_id)
        else {
            return Err("待审批请求不存在".to_string());
        };
        self.index.pending_requests.remove(position);
        Ok(())
    }

    pub(crate) fn normalize_active(&mut self) {
        if self.active_pair_is_valid() {
            return;
        }
        if let Some(project_id) = self.index.active_project.clone() {
            let first_canvas_id = self
                .project(&project_id)
                .and_then(|project| project.canvases.first())
                .map(|canvas| canvas.id.clone());
            if let Some(canvas_id) = first_canvas_id {
                self.index.active_canvas = Some(canvas_id);
                return;
            }
        }
        let fallback = self
            .index
            .projects
            .iter()
            .find(|project| !project.canvases.is_empty())
            .map(|project| (project.id.clone(), project.canvases[0].id.clone()));
        match fallback {
            Some((project_id, canvas_id)) => {
                self.index.active_project = Some(project_id);
                self.index.active_canvas = Some(canvas_id);
            }
            None => {
                self.index.active_project = None;
                self.index.active_canvas = None;
            }
        }
    }

    fn active_pair_is_valid(&self) -> bool {
        let (Some(project_id), Some(canvas_id)) = (
            self.index.active_project.as_deref(),
            self.index.active_canvas.as_deref(),
        ) else {
            return false;
        };
        self.project(project_id).is_some_and(|project| {
            project
                .canvases
                .iter()
                .any(|canvas| canvas.id == canvas_id)
        })
    }

    fn project_for_path(&self, canonical_path: &str) -> Option<&Project> {
        self.index
            .projects
            .iter()
            .find(|project| Self::stored_path_matches(&project.path, canonical_path))
    }

    fn stored_path_matches(stored: &str, canonical_path: &str) -> bool {
        let stored = stored.trim();
        if stored == canonical_path {
            return true;
        }
        matches!(
            Self::canonical_project_path(stored),
            Ok(path) if path == canonical_path
        )
    }

    fn next_unique_project_id(&self) -> String {
        next_unique_id("p", |candidate| {
            self.index
                .projects
                .iter()
                .any(|project| project.id == candidate)
        })
    }

    fn next_unique_canvas_id(&self) -> String {
        next_unique_id("c", |candidate| self.canvas_id_taken(candidate))
    }

    fn next_unique_request_id(&self) -> String {
        next_unique_id("req", |candidate| {
            self.index
                .pending_requests
                .iter()
                .any(|request| request.id == candidate)
        })
    }

    fn canvas_id_taken(&self, candidate: &str) -> bool {
        self.canvases.contains_key(candidate)
            || self.index.projects.iter().any(|project| {
                project
                    .canvases
                    .iter()
                    .any(|canvas| canvas.id == candidate)
            })
    }
}

fn next_unique_id(prefix: &str, taken: impl Fn(&str) -> bool) -> String {
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    loop {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let sequence = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = format!("{prefix}_{nanos}_{sequence}");
        if !taken(&candidate) {
            return candidate;
        }
    }
}

fn default_name_for_path(canonical_path: &str) -> String {
    Path::new(canonical_path)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("项目")
        .to_string()
}

fn resolve_requested_name(name: Option<&str>, canonical_path: &str) -> String {
    match name.map(str::trim).filter(|value| !value.is_empty()) {
        Some(name) => name.to_string(),
        None => default_name_for_path(canonical_path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flowchart::{FlowNode, NodeKind};
    use crate::sequence::{SequenceStep, StepMode};
    use std::path::PathBuf;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!(
                "agent-whiteboard-workspace-{tag}-{}-{nanos}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn empty_canvas() -> CanvasState {
        CanvasState::default()
    }

    fn node(id: &str, ambiguity: Option<&str>, resolution: Option<&str>) -> FlowNode {
        FlowNode {
            id: id.to_string(),
            kind: NodeKind::Decision,
            label: id.to_string(),
            pos: [0.0, 0.0],
            code_ref: None,
            ambiguity: ambiguity.map(str::to_string),
            resolution: resolution.map(str::to_string),
            status: None,
        }
    }

    fn step(id: &str, ambiguity: Option<&str>, resolution: Option<&str>) -> SequenceStep {
        SequenceStep {
            id: id.to_string(),
            from: "p_a".to_string(),
            to: "p_b".to_string(),
            label: id.to_string(),
            mode: StepMode::Sync,
            contract: None,
            group: None,
            ambiguity: ambiguity.map(str::to_string),
            resolution: resolution.map(str::to_string),
        }
    }

    fn canvas_with_ambiguities(
        node_specs: &[(Option<&str>, Option<&str>)],
        step_specs: &[(Option<&str>, Option<&str>)],
    ) -> CanvasState {
        let mut canvas = CanvasState::default();
        for (index, (ambiguity, resolution)) in node_specs.iter().enumerate() {
            canvas
                .flowchart
                .nodes
                .push(node(&format!("n_{index}"), *ambiguity, *resolution));
        }
        for (index, (ambiguity, resolution)) in step_specs.iter().enumerate() {
            canvas
                .sequence
                .steps
                .push(step(&format!("s_{index}"), *ambiguity, *resolution));
        }
        canvas
    }

    #[test]
    fn new_with_default_project_uses_fixed_ids_and_active_pair() {
        let canvas = CanvasState::default();
        let workspace = Workspace::new_with_default_project("演示", "/tmp/demo", canvas.clone());

        assert_eq!(DEFAULT_PROJECT_NAME, "默认项目");
        assert_eq!(DEFAULT_CANVAS_NAME, "主画布");
        assert_eq!(workspace.index.projects.len(), 1);
        let project = &workspace.index.projects[0];
        assert_eq!(project.id, "p_default");
        assert_eq!(project.name, "演示");
        assert_eq!(project.path, "/tmp/demo");
        assert_eq!(
            project.canvases,
            vec![CanvasMeta {
                id: "c_main".to_string(),
                name: DEFAULT_CANVAS_NAME.to_string(),
            }]
        );
        assert_eq!(workspace.index.active_project.as_deref(), Some("p_default"));
        assert_eq!(workspace.index.active_canvas.as_deref(), Some("c_main"));
        assert_eq!(workspace.active_canvas_id(), Some("c_main"));
        assert_eq!(workspace.active_canvas(), Some(&canvas));
        assert_eq!(
            workspace.active_project().map(|project| project.id.as_str()),
            Some("p_default")
        );
        assert_eq!(workspace.canvases.len(), 1);
        assert_eq!(workspace.canvas("c_main"), Some(&canvas));
        assert_eq!(
            workspace
                .project_for_canvas("c_main")
                .map(|project| project.id.as_str()),
            Some("p_default")
        );
        assert_eq!(
            workspace.canvas_target_for("c_main"),
            Some(CanvasTarget {
                project_id: "p_default".to_string(),
                canvas_id: "c_main".to_string(),
            })
        );
        assert_eq!(workspace.canvas_target_for("missing"), None);
        assert_eq!(workspace.canvas("missing"), None);
        assert_eq!(workspace.project("missing"), None);
    }

    #[test]
    fn agent_project_mode_labels_and_serde_round_trip() {
        assert_eq!(AgentProjectMode::default(), AgentProjectMode::Approval);
        assert_eq!(AgentProjectMode::Approval.label(), "待审批");
        assert_eq!(AgentProjectMode::Direct.label(), "直接创建");

        assert_eq!(
            serde_json::to_string(&AgentProjectMode::Approval).unwrap(),
            "\"approval\""
        );
        assert_eq!(
            serde_json::to_string(&AgentProjectMode::Direct).unwrap(),
            "\"direct\""
        );
        assert_eq!(
            serde_json::from_str::<AgentProjectMode>("\"direct\"").unwrap(),
            AgentProjectMode::Direct
        );

        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.agent_project_mode, AgentProjectMode::Approval);
    }

    #[test]
    fn canonical_project_path_trims_and_validates_directory() {
        let dir = TempDir::new("canonical");
        let expected = fs::canonicalize(dir.path()).unwrap();
        let raw = format!("  {}  ", dir.path().display());
        assert_eq!(
            Workspace::canonical_project_path(&raw).unwrap(),
            expected.display().to_string()
        );

        assert!(Workspace::canonical_project_path("").is_err());
        assert!(Workspace::canonical_project_path("   ").is_err());
        assert!(Workspace::canonical_project_path("/definitely/missing/aw-dir")
            .unwrap_err()
            .contains("不存在"));

        let file = dir.path().join("file.txt");
        fs::write(&file, "x").unwrap();
        let err = Workspace::canonical_project_path(&file.display().to_string()).unwrap_err();
        assert!(!err.is_empty());
    }

    #[test]
    fn create_project_validates_and_does_not_change_active() {
        let dir1 = TempDir::new("create-a");
        let dir2 = TempDir::new("create-b");
        let dir3 = TempDir::new("create-c");
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &dir1.path().display().to_string(),
            empty_canvas(),
        );

        let canvas2 = canvas_with_ambiguities(&[(Some("待确认"), None)], &[]);
        let (project2, canvas2_id) = workspace
            .create_project(
                "第二个项目",
                &dir2.path().display().to_string(),
                "初始画布",
                canvas2.clone(),
            )
            .unwrap();
        assert!(project2.starts_with("p_"));
        assert_ne!(project2, "p_default");
        assert!(canvas2_id.starts_with("c_"));
        assert_ne!(canvas2_id, "c_main");
        assert_eq!(workspace.index.projects.len(), 2);
        let project = workspace.project(&project2).unwrap();
        assert_eq!(project.name, "第二个项目");
        assert_eq!(
            project.path,
            fs::canonicalize(dir2.path()).unwrap().display().to_string()
        );
        assert_eq!(project.canvases.len(), 1);
        assert_eq!(project.canvases[0].id, canvas2_id);
        assert_eq!(project.canvases[0].name, "初始画布");
        assert_eq!(workspace.canvas(&canvas2_id), Some(&canvas2));
        assert_eq!(workspace.index.active_project.as_deref(), Some("p_default"));
        assert_eq!(workspace.index.active_canvas.as_deref(), Some("c_main"));

        let dup = workspace
            .create_project(
                "重复",
                &dir2.path().display().to_string(),
                DEFAULT_CANVAS_NAME,
                empty_canvas(),
            )
            .unwrap_err();
        assert!(dup.contains("已存在"));
        let alias_raw = format!("{}/./", dir2.path().display());
        assert!(workspace
            .create_project("别名", &alias_raw, DEFAULT_CANVAS_NAME, empty_canvas())
            .is_err());
        assert_eq!(workspace.index.projects.len(), 2);

        assert!(workspace
            .create_project(
                "   ",
                &dir3.path().display().to_string(),
                DEFAULT_CANVAS_NAME,
                empty_canvas()
            )
            .is_err());
        assert!(workspace
            .create_project(
                "x",
                "/definitely/missing/aw-path",
                DEFAULT_CANVAS_NAME,
                empty_canvas()
            )
            .is_err());

        let (project3, canvas3_id) = workspace
            .create_project(
                "第三个",
                &dir3.path().display().to_string(),
                "",
                empty_canvas(),
            )
            .unwrap();
        assert_ne!(project3, project2);
        assert_ne!(canvas3_id, canvas2_id);
        assert_eq!(
            workspace.project(&project3).unwrap().canvases[0].name,
            DEFAULT_CANVAS_NAME
        );
        assert_eq!(workspace.index.active_project.as_deref(), Some("p_default"));
    }

    #[test]
    fn create_canvas_generates_unique_ids_and_allows_duplicate_names() {
        let dir = TempDir::new("canvas-create");
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &dir.path().display().to_string(),
            empty_canvas(),
        );

        let first = workspace
            .create_canvas("p_default", "设计", empty_canvas())
            .unwrap();
        let second = workspace
            .create_canvas("p_default", "设计", empty_canvas())
            .unwrap();
        assert!(first.starts_with("c_"));
        assert!(second.starts_with("c_"));
        assert_ne!(first, second);
        assert_ne!(first, "c_main");
        assert_eq!(workspace.project("p_default").unwrap().canvases.len(), 3);
        assert_eq!(
            workspace.project("p_default").unwrap().canvases[1].name,
            "设计"
        );
        assert_eq!(
            workspace.project("p_default").unwrap().canvases[2].name,
            "设计"
        );

        assert!(workspace
            .create_canvas("p_default", "  ", empty_canvas())
            .is_err());
        assert!(workspace
            .create_canvas("missing", "画布", empty_canvas())
            .is_err());
        assert_eq!(workspace.active_canvas_id(), Some("c_main"));

        assert_eq!(
            Workspace::next_canvas_name(workspace.project("p_default").unwrap()),
            "画布 4"
        );
    }

    #[test]
    fn rename_project_and_canvas_trim_and_validate() {
        let dir = TempDir::new("rename");
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &dir.path().display().to_string(),
            empty_canvas(),
        );
        let canvas_id = workspace
            .create_canvas("p_default", "旧画布", empty_canvas())
            .unwrap();

        workspace.rename_project("p_default", "  新项目  ").unwrap();
        assert_eq!(workspace.project("p_default").unwrap().name, "新项目");
        assert!(workspace.rename_project("p_default", "   ").is_err());
        assert!(workspace.rename_project("missing", "名字").is_err());

        workspace
            .rename_canvas("p_default", &canvas_id, "  新画布  ")
            .unwrap();
        let meta = workspace
            .project("p_default")
            .unwrap()
            .canvases
            .iter()
            .find(|canvas| canvas.id == canvas_id)
            .unwrap();
        assert_eq!(meta.name, "新画布");
        assert!(workspace
            .rename_canvas("p_default", &canvas_id, " ")
            .is_err());
        assert!(workspace
            .rename_canvas("p_default", "missing", "名字")
            .is_err());
        assert!(workspace
            .rename_canvas("missing", &canvas_id, "名字")
            .is_err());
    }

    #[test]
    fn remove_canvas_enforces_last_canvas_and_fixes_active() {
        let dir = TempDir::new("remove-canvas");
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &dir.path().display().to_string(),
            empty_canvas(),
        );

        let err = workspace.remove_canvas("p_default", "c_main").unwrap_err();
        assert_eq!(err, "每个项目至少保留一张画布");
        assert!(workspace.remove_canvas("missing", "c_main").is_err());
        assert!(workspace.remove_canvas("p_default", "missing").is_err());

        let first = workspace
            .create_canvas("p_default", "画布 A", empty_canvas())
            .unwrap();
        let second = workspace
            .create_canvas("p_default", "画布 B", empty_canvas())
            .unwrap();
        assert!(workspace.set_active("p_default", &second));

        workspace.remove_canvas("p_default", &second).unwrap();
        assert_eq!(workspace.canvas(&second), None);
        assert_eq!(
            workspace.index.active_project.as_deref(),
            Some("p_default")
        );
        assert_eq!(workspace.active_canvas_id(), Some("c_main"));

        assert!(workspace.set_active("p_default", &first));
        workspace.remove_canvas("p_default", &first).unwrap();
        assert_eq!(workspace.active_canvas_id(), Some("c_main"));
        assert_eq!(workspace.project("p_default").unwrap().canvases.len(), 1);
    }

    #[test]
    fn remove_project_drops_canvases_and_fixes_active_or_empties_workspace() {
        let dir_default = TempDir::new("rm-proj-default");
        let dir_other = TempDir::new("rm-proj-other");
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &dir_default.path().display().to_string(),
            empty_canvas(),
        );
        let (other_project, other_canvas) = workspace
            .create_project(
                "其他项目",
                &dir_other.path().display().to_string(),
                DEFAULT_CANVAS_NAME,
                empty_canvas(),
            )
            .unwrap();
        let second_canvas = workspace
            .create_canvas(&other_project, "第二画布", empty_canvas())
            .unwrap();

        assert!(workspace.set_active(&other_project, &second_canvas));
        workspace.remove_project("p_default").unwrap();
        assert_eq!(workspace.project("p_default"), None);
        assert_eq!(workspace.canvas("c_main"), None);
        assert_eq!(workspace.index.projects.len(), 1);
        assert_eq!(
            workspace.index.active_project.as_deref(),
            Some(other_project.as_str())
        );
        assert_eq!(
            workspace.active_canvas_id(),
            Some(second_canvas.as_str())
        );
        assert!(workspace.remove_project("p_default").is_err());

        let dir_third = TempDir::new("rm-proj-third");
        let (third_project, third_canvas) = workspace
            .create_project(
                "第三项目",
                &dir_third.path().display().to_string(),
                DEFAULT_CANVAS_NAME,
                empty_canvas(),
            )
            .unwrap();
        assert!(workspace.set_active(&third_project, &third_canvas));
        workspace.remove_project(&third_project).unwrap();
        assert_eq!(
            workspace.index.active_project.as_deref(),
            Some(other_project.as_str())
        );
        assert_eq!(
            workspace.active_canvas_id(),
            Some(other_canvas.as_str())
        );

        workspace.remove_project(&other_project).unwrap();
        assert!(workspace.index.projects.is_empty());
        assert!(workspace.canvases.is_empty());
        assert_eq!(workspace.index.active_project, None);
        assert_eq!(workspace.index.active_canvas, None);
        assert_eq!(workspace.active_project(), None);
        assert_eq!(workspace.active_canvas(), None);
    }

    #[test]
    fn find_project_matches_id_and_raw_or_canonical_path() {
        let dir = TempDir::new("find-project");
        let raw_path = format!("{}/./", dir.path().display());
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            "/tmp/other",
            empty_canvas(),
        );
        let (project_id, _) = workspace
            .create_project("查找", &raw_path, DEFAULT_CANVAS_NAME, empty_canvas())
            .unwrap();

        assert_eq!(
            workspace.find_project(&project_id).map(|p| p.id.clone()),
            Some(project_id.clone())
        );
        assert_eq!(
            workspace
                .find_project(&dir.path().display().to_string())
                .map(|p| p.id.clone()),
            Some(project_id.clone())
        );
        assert_eq!(
            workspace.find_project(&raw_path).map(|p| p.id.clone()),
            Some(project_id.clone())
        );
        assert_eq!(workspace.find_project("  "), None);
        assert_eq!(workspace.find_project("missing"), None);
    }

    #[test]
    fn resolve_target_covers_active_first_canvas_id_name_and_global_cases() {
        let dir_default = TempDir::new("resolve-default");
        let dir_b = TempDir::new("resolve-b");
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &dir_default.path().display().to_string(),
            empty_canvas(),
        );
        let (project_b, canvas_b_main) = workspace
            .create_project(
                "B",
                &dir_b.path().display().to_string(),
                DEFAULT_CANVAS_NAME,
                empty_canvas(),
            )
            .unwrap();
        let canvas_b_design = workspace
            .create_canvas(&project_b, "设计", empty_canvas())
            .unwrap();
        assert!(workspace.set_active(&project_b, &canvas_b_design));

        let target = |project_id: &str, canvas_id: &str| CanvasTarget {
            project_id: project_id.to_string(),
            canvas_id: canvas_id.to_string(),
        };

        assert_eq!(
            workspace.resolve_target(None, None).unwrap(),
            target(&project_b, &canvas_b_design)
        );
        assert_eq!(
            workspace.resolve_target(Some(&project_b), None).unwrap(),
            target(&project_b, &canvas_b_main)
        );
        assert_eq!(
            workspace.resolve_target(Some("p_default"), None).unwrap(),
            target("p_default", "c_main")
        );
        assert_eq!(
            workspace
                .resolve_target(Some(&dir_b.path().display().to_string()), None)
                .unwrap(),
            target(&project_b, &canvas_b_main)
        );
        assert_eq!(
            workspace
                .resolve_target(Some(&project_b), Some(&canvas_b_design))
                .unwrap(),
            target(&project_b, &canvas_b_design)
        );
        assert_eq!(
            workspace
                .resolve_target(Some(&project_b), Some("设计"))
                .unwrap(),
            target(&project_b, &canvas_b_design)
        );
        assert!(workspace
            .resolve_target(Some("p_default"), Some(&canvas_b_design))
            .is_err());
        assert_eq!(
            workspace
                .resolve_target(None, Some(&canvas_b_design))
                .unwrap(),
            target(&project_b, &canvas_b_design)
        );
        assert_eq!(
            workspace.resolve_target(None, Some("设计")).unwrap(),
            target(&project_b, &canvas_b_design)
        );
        assert!(workspace.resolve_target(Some("missing"), None).is_err());
        assert!(workspace
            .resolve_target(Some(&project_b), Some("missing"))
            .is_err());
        assert!(workspace.resolve_target(None, Some("missing")).is_err());

        let dup_a = workspace
            .create_canvas(&project_b, "重复", empty_canvas())
            .unwrap();
        let dup_b = workspace
            .create_canvas(&project_b, "重复", empty_canvas())
            .unwrap();
        assert_ne!(dup_a, dup_b);
        let err = workspace
            .resolve_target(Some(&project_b), Some("重复"))
            .unwrap_err();
        assert!(err.contains("不唯一"));
        assert_eq!(
            workspace
                .resolve_target(Some(&project_b), Some(&dup_a))
                .unwrap(),
            target(&project_b, &dup_a)
        );

        let shared_default = workspace
            .create_canvas("p_default", "共享", empty_canvas())
            .unwrap();
        let shared_b = workspace
            .create_canvas(&project_b, "共享", empty_canvas())
            .unwrap();
        let err = workspace.resolve_target(None, Some("共享")).unwrap_err();
        assert!(err.contains("不唯一"));
        assert_eq!(
            workspace
                .resolve_target(Some("p_default"), Some("共享"))
                .unwrap(),
            target("p_default", &shared_default)
        );
        assert_eq!(
            workspace
                .resolve_target(Some(&project_b), Some("共享"))
                .unwrap(),
            target(&project_b, &shared_b)
        );
    }

    #[test]
    fn resolve_target_errors_when_no_active_pair() {
        let workspace = Workspace::default();
        assert!(workspace.resolve_target(None, None).is_err());
        assert!(workspace.resolve_target(None, Some("anything")).is_err());
        assert!(workspace.resolve_target(Some("p_default"), None).is_err());
    }

    #[test]
    fn unresolved_counts_use_ambiguity_present_and_resolution_absent_rule() {
        let canvas_a = canvas_with_ambiguities(
            &[
                (Some("q1"), None),
                (Some("q2"), Some("done")),
                (None, None),
                (None, Some("orphan")),
            ],
            &[
                (Some("s1"), None),
                (Some("s2"), Some("done")),
                (None, None),
            ],
        );
        assert_eq!(Workspace::canvas_unresolved_count(&canvas_a), 2);

        let canvas_b = canvas_with_ambiguities(&[], &[(Some("s3"), None)]);
        assert_eq!(Workspace::canvas_unresolved_count(&canvas_b), 1);

        let dir = TempDir::new("unresolved");
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &dir.path().display().to_string(),
            canvas_a,
        );
        assert_eq!(workspace.project_unresolved_count("p_default"), 2);
        let canvas_b_id = workspace
            .create_canvas("p_default", "第二", canvas_b)
            .unwrap();
        assert_eq!(workspace.project_unresolved_count("p_default"), 3);
        assert_eq!(workspace.project_unresolved_count("missing"), 0);
        workspace.canvases.remove(&canvas_b_id);
        assert_eq!(workspace.project_unresolved_count("p_default"), 2);
    }

    #[test]
    fn request_add_project_in_approval_mode_creates_single_pending_request() {
        let root = TempDir::new("request-approval");
        let project_dir = root.path().join("my-service");
        fs::create_dir_all(&project_dir).unwrap();
        let raw = format!("{}/", project_dir.display());
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &root.path().display().to_string(),
            empty_canvas(),
        );

        let outcome = workspace
            .request_add_project(&raw, None, Some("  agent-x  "))
            .unwrap();
        let RequestOutcome::Pending { request_id, name } = outcome else {
            panic!("expected Pending, got {outcome:?}");
        };
        assert!(request_id.starts_with("req_"));
        assert_eq!(name, "my-service");
        assert_eq!(workspace.index.pending_requests.len(), 1);
        let request = &workspace.index.pending_requests[0];
        assert_eq!(request.id, request_id);
        assert_eq!(request.name, "my-service");
        assert_eq!(
            request.path,
            fs::canonicalize(&project_dir).unwrap().display().to_string()
        );
        assert_eq!(request.requester.as_deref(), Some("agent-x"));
        assert_eq!(workspace.index.projects.len(), 1);

        let again = workspace
            .request_add_project(
                &project_dir.display().to_string(),
                Some("另一个名字"),
                None,
            )
            .unwrap();
        assert_eq!(
            again,
            RequestOutcome::Pending {
                request_id: request_id.clone(),
                name: "my-service".to_string(),
            }
        );
        assert_eq!(workspace.index.pending_requests.len(), 1);

        let other_dir = root.path().join("other");
        fs::create_dir_all(&other_dir).unwrap();
        let outcome = workspace
            .request_add_project(
                &other_dir.display().to_string(),
                Some("  自定义  "),
                Some("   "),
            )
            .unwrap();
        let RequestOutcome::Pending {
            request_id: other_id,
            name: other_name,
        } = outcome
        else {
            panic!("expected Pending");
        };
        assert_ne!(other_id.as_str(), request_id.as_str());
        assert_eq!(other_name, "自定义");
        assert_eq!(workspace.index.pending_requests.last().unwrap().requester, None);

        assert!(workspace.request_add_project("", None, None).is_err());
        assert!(workspace
            .request_add_project("/definitely/missing/aw-path", None, None)
            .is_err());
        assert_eq!(workspace.index.pending_requests.len(), 2);
    }

    #[test]
    fn request_add_project_in_direct_mode_creates_active_project() {
        let root = TempDir::new("request-direct");
        let project_dir = root.path().join("direct-app");
        fs::create_dir_all(&project_dir).unwrap();
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &root.path().display().to_string(),
            empty_canvas(),
        );
        workspace.index.settings.agent_project_mode = AgentProjectMode::Direct;

        let outcome = workspace
            .request_add_project(
                &project_dir.display().to_string(),
                Some("  直接项目  "),
                Some("agent"),
            )
            .unwrap();
        let RequestOutcome::Created {
            project_id,
            canvas_id,
            name,
        } = outcome
        else {
            panic!("expected Created, got {outcome:?}");
        };
        assert!(project_id.starts_with("p_"));
        assert!(canvas_id.starts_with("c_"));
        assert_eq!(name, "直接项目");
        let project = workspace.project(&project_id).unwrap();
        assert_eq!(project.name, "直接项目");
        assert_eq!(project.canvases.len(), 1);
        assert_eq!(project.canvases[0].id, canvas_id);
        assert_eq!(project.canvases[0].name, DEFAULT_CANVAS_NAME);
        let empty = CanvasState::default();
        assert_eq!(workspace.canvas(&canvas_id), Some(&empty));
        assert_eq!(
            workspace.index.active_project.as_deref(),
            Some(project_id.as_str())
        );
        assert_eq!(
            workspace.index.active_canvas.as_deref(),
            Some(canvas_id.as_str())
        );
        assert!(workspace.index.pending_requests.is_empty());

        let second = workspace
            .create_canvas(&project_id, "第二", empty_canvas())
            .unwrap();
        assert!(workspace.set_active(&project_id, &second));
        let existing = workspace
            .request_add_project(&project_dir.display().to_string(), None, None)
            .unwrap();
        assert_eq!(
            existing,
            RequestOutcome::Existing {
                project_id,
                canvas_id,
                name: "直接项目".to_string(),
            }
        );
    }

    #[test]
    fn request_add_project_prefers_pending_request_before_mode_switch() {
        let root = TempDir::new("request-pending-mode");
        let project_dir = root.path().join("pending-app");
        fs::create_dir_all(&project_dir).unwrap();
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &root.path().display().to_string(),
            empty_canvas(),
        );
        let first = workspace
            .request_add_project(&project_dir.display().to_string(), None, None)
            .unwrap();
        let RequestOutcome::Pending { request_id, name } = first else {
            panic!("expected pending");
        };
        workspace.index.settings.agent_project_mode = AgentProjectMode::Direct;
        let second = workspace
            .request_add_project(&project_dir.display().to_string(), None, None)
            .unwrap();
        assert_eq!(second, RequestOutcome::Pending { request_id, name });
        assert_eq!(workspace.index.pending_requests.len(), 1);
        assert_eq!(workspace.index.projects.len(), 1);
    }

    #[test]
    fn approve_request_creates_project_activates_and_removes_request() {
        let root = TempDir::new("approve");
        let project_dir = root.path().join("approved-app");
        fs::create_dir_all(&project_dir).unwrap();
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &root.path().display().to_string(),
            empty_canvas(),
        );
        let outcome = workspace
            .request_add_project(&project_dir.display().to_string(), None, Some("agent"))
            .unwrap();
        let RequestOutcome::Pending { request_id, name } = outcome else {
            panic!("expected pending");
        };

        let (project_id, canvas_id) = workspace.approve_request(&request_id).unwrap();
        assert!(project_id.starts_with("p_"));
        assert!(canvas_id.starts_with("c_"));
        let project = workspace.project(&project_id).unwrap();
        assert_eq!(project.name, name);
        assert_eq!(
            project.path,
            fs::canonicalize(&project_dir).unwrap().display().to_string()
        );
        assert_eq!(project.canvases.len(), 1);
        assert_eq!(project.canvases[0].name, DEFAULT_CANVAS_NAME);
        let empty = CanvasState::default();
        assert_eq!(workspace.canvas(&canvas_id), Some(&empty));
        assert_eq!(
            workspace.index.active_project.as_deref(),
            Some(project_id.as_str())
        );
        assert_eq!(
            workspace.index.active_canvas.as_deref(),
            Some(canvas_id.as_str())
        );
        assert!(workspace.index.pending_requests.is_empty());
        assert!(workspace.approve_request(&request_id).is_err());
    }

    #[test]
    fn approve_request_keeps_request_when_directory_is_gone() {
        let root = TempDir::new("approve-missing");
        let project_dir = root.path().join("gone-app");
        fs::create_dir_all(&project_dir).unwrap();
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &root.path().display().to_string(),
            empty_canvas(),
        );
        let RequestOutcome::Pending { request_id, .. } = workspace
            .request_add_project(&project_dir.display().to_string(), None, None)
            .unwrap()
        else {
            panic!("expected pending");
        };
        fs::remove_dir_all(&project_dir).unwrap();
        assert!(workspace.approve_request(&request_id).is_err());
        assert_eq!(workspace.index.pending_requests.len(), 1);
        assert_eq!(workspace.index.projects.len(), 1);
    }

    #[test]
    fn approve_request_falls_back_to_directory_name_when_name_is_empty() {
        let root = TempDir::new("approve-empty-name");
        let project_dir = root.path().join("fallback-app");
        fs::create_dir_all(&project_dir).unwrap();
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &root.path().display().to_string(),
            empty_canvas(),
        );
        workspace.index.pending_requests.push(ProjectRequest {
            id: "req_manual".to_string(),
            name: "   ".to_string(),
            path: fs::canonicalize(&project_dir).unwrap().display().to_string(),
            requester: None,
        });
        let (project_id, _) = workspace.approve_request("req_manual").unwrap();
        assert_eq!(
            workspace.project(&project_id).unwrap().name,
            "fallback-app"
        );
        assert!(workspace.index.pending_requests.is_empty());
    }

    #[test]
    fn reject_request_removes_only_the_target_request() {
        let root = TempDir::new("reject");
        let dir_a = root.path().join("a");
        let dir_b = root.path().join("b");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();
        let mut workspace = Workspace::new_with_default_project(
            DEFAULT_PROJECT_NAME,
            &root.path().display().to_string(),
            empty_canvas(),
        );
        let RequestOutcome::Pending {
            request_id: id_a, ..
        } = workspace
            .request_add_project(&dir_a.display().to_string(), None, None)
            .unwrap()
        else {
            panic!("expected pending");
        };
        let RequestOutcome::Pending {
            request_id: id_b, ..
        } = workspace
            .request_add_project(&dir_b.display().to_string(), None, None)
            .unwrap()
        else {
            panic!("expected pending");
        };

        workspace.reject_request(&id_a).unwrap();
        assert_eq!(workspace.index.pending_requests.len(), 1);
        assert_eq!(workspace.index.pending_requests[0].id, id_b);
        assert!(workspace.reject_request(&id_a).is_err());
        workspace.reject_request(&id_b).unwrap();
        assert!(workspace.index.pending_requests.is_empty());
        assert_eq!(workspace.index.projects.len(), 1);
    }

    #[test]
    fn workspace_index_defaults_and_serde_round_trip() {
        let default_index: WorkspaceIndex = serde_json::from_str("{}").unwrap();
        assert_eq!(default_index, WorkspaceIndex::default());
        assert_eq!(
            default_index.settings.agent_project_mode,
            AgentProjectMode::Approval
        );

        let index = WorkspaceIndex {
            projects: vec![Project {
                id: "p_1".to_string(),
                name: "项目".to_string(),
                path: "/tmp/p".to_string(),
                canvases: vec![CanvasMeta {
                    id: "c_1".to_string(),
                    name: "主画布".to_string(),
                }],
            }],
            pending_requests: vec![ProjectRequest {
                id: "req_1".to_string(),
                name: "请求".to_string(),
                path: "/tmp/req".to_string(),
                requester: Some("agent".to_string()),
            }],
            settings: Settings {
                agent_project_mode: AgentProjectMode::Direct,
            },
            active_project: Some("p_1".to_string()),
            active_canvas: Some("c_1".to_string()),
        };
        let json = serde_json::to_string(&index).unwrap();
        assert!(json.contains("\"direct\""));
        let decoded: WorkspaceIndex = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, index);
    }
}
