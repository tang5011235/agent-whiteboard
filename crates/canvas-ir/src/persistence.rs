use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::state::CanvasState;
use crate::workspace::{Workspace, WorkspaceIndex, DEFAULT_PROJECT_NAME};

const CANVAS_ENV_VAR: &str = "AGENT_WHITEBOARD_CANVAS";
pub const DATA_DIR_ENV_VAR: &str = "AGENT_WHITEBOARD_DATA_DIR";

/// Resolve the default canvas file location.
///
/// `AGENT_WHITEBOARD_CANVAS` (when set and non-empty) overrides the platform
/// default. This is also the hook used by QA/tests.
pub fn default_canvas_path() -> PathBuf {
    if let Some(override_path) = std::env::var_os(CANVAS_ENV_VAR).filter(|value| !value.is_empty())
    {
        return PathBuf::from(override_path);
    }

    platform_canvas_path().unwrap_or_else(|| PathBuf::from("./canvas.json"))
}

#[cfg(target_os = "windows")]
fn platform_canvas_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(|base| {
            PathBuf::from(base)
                .join("agent-whiteboard")
                .join("canvas.json")
        })
}

#[cfg(target_os = "macos")]
fn platform_canvas_path() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(|base| {
            PathBuf::from(base)
                .join("Library")
                .join("Application Support")
                .join("agent-whiteboard")
                .join("canvas.json")
        })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_canvas_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        return Some(
            PathBuf::from(xdg)
                .join("agent-whiteboard")
                .join("canvas.json"),
        );
    }

    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(|base| {
            PathBuf::from(base)
                .join(".config")
                .join("agent-whiteboard")
                .join("canvas.json")
        })
}

#[cfg(not(any(unix, target_os = "windows")))]
fn platform_canvas_path() -> Option<PathBuf> {
    None
}

fn platform_data_dir() -> Option<PathBuf> {
    platform_canvas_path().and_then(|path| path.parent().map(Path::to_path_buf))
}

pub fn default_data_dir() -> PathBuf {
    if let Some(data_dir) = std::env::var_os(DATA_DIR_ENV_VAR).filter(|value| !value.is_empty()) {
        return PathBuf::from(data_dir);
    }
    if let Some(canvas_path) =
        std::env::var_os(CANVAS_ENV_VAR).filter(|value| !value.is_empty())
    {
        let canvas_path = PathBuf::from(canvas_path);
        return PathBuf::from(format!("{}.workspace", canvas_path.display()));
    }
    platform_data_dir().unwrap_or_else(|| PathBuf::from("./agent-whiteboard"))
}

pub fn default_workspace_paths() -> WorkspacePaths {
    WorkspacePaths::new(default_data_dir())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePaths {
    pub data_dir: PathBuf,
}

impl WorkspacePaths {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }

    pub fn workspace_file(&self) -> PathBuf {
        self.data_dir.join("workspace.json")
    }

    pub fn canvas_file(&self, project_id: &str, canvas_id: &str) -> PathBuf {
        self.data_dir
            .join("projects")
            .join(project_id)
            .join(format!("{canvas_id}.json"))
    }

    pub fn exports_dir(&self) -> PathBuf {
        self.data_dir.join("exports")
    }
}

pub fn canvas_to_json(state: &CanvasState) -> String {
    serde_json::to_string_pretty(state).expect("CanvasState serialization cannot fail")
}

pub fn canvas_from_json(text: &str) -> Result<CanvasState, serde_json::Error> {
    serde_json::from_str(text)
}

pub fn workspace_index_to_json(index: &WorkspaceIndex) -> String {
    serde_json::to_string_pretty(index).expect("WorkspaceIndex serialization cannot fail")
}

pub fn workspace_index_from_json(text: &str) -> Result<WorkspaceIndex, serde_json::Error> {
    serde_json::from_str(text)
}

fn atomic_write(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }

    let mut tmp_name = path.as_os_str().to_os_string();
    tmp_name.push(".tmp");
    let tmp_path = PathBuf::from(tmp_name);

    if let Err(err) = fs::write(&tmp_path, contents) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

pub fn save_canvas(state: &CanvasState, path: &Path) -> io::Result<()> {
    atomic_write(path, canvas_to_json(state).as_bytes())
}

pub fn load_canvas(path: &Path) -> io::Result<CanvasState> {
    let text = fs::read_to_string(path)?;
    canvas_from_json(&text).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

pub fn save_workspace_index(workspace: &Workspace, paths: &WorkspacePaths) -> io::Result<()> {
    let json = workspace_index_to_json(&workspace.index);
    atomic_write(&paths.workspace_file(), json.as_bytes())
}

pub fn save_workspace_canvas(
    workspace: &Workspace,
    paths: &WorkspacePaths,
    canvas_id: &str,
) -> io::Result<()> {
    let project = workspace
        .project_for_canvas(canvas_id)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("画布不在工作区中: {canvas_id}"),
            )
        })?;
    let canvas = workspace.canvas(canvas_id).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("画布状态不存在: {canvas_id}"),
        )
    })?;
    let path = paths.canvas_file(&project.id, canvas_id);
    atomic_write(&path, canvas_to_json(canvas).as_bytes())
}

pub fn load_or_init_workspace_with_legacy(
    paths: &WorkspacePaths,
    legacy_canvas: Option<&Path>,
) -> io::Result<Workspace> {
    let workspace_file = paths.workspace_file();
    if workspace_file.exists() {
        let text = fs::read_to_string(&workspace_file)?;
        let index = workspace_index_from_json(&text)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        let mut canvases = BTreeMap::new();
        for project in &index.projects {
            for meta in &project.canvases {
                let canvas_path = paths.canvas_file(&project.id, &meta.id);
                let canvas = if canvas_path.exists() {
                    match load_canvas(&canvas_path) {
                        Ok(canvas) => canvas,
                        Err(err) => {
                            eprintln!(
                                "warning: failed to load canvas {}: {err}; using empty canvas",
                                canvas_path.display()
                            );
                            CanvasState::default()
                        }
                    }
                } else {
                    CanvasState::default()
                };
                canvases.insert(meta.id.clone(), canvas);
            }
        }
        let mut workspace = Workspace { index, canvases };
        workspace.normalize_active();
        return Ok(workspace);
    }

    fs::create_dir_all(&paths.data_dir)?;

    let legacy_file = legacy_canvas.filter(|path| path.exists());
    let canvas = match legacy_file {
        Some(path) => match load_canvas(path) {
            Ok(canvas) => canvas,
            Err(err) => {
                eprintln!(
                    "warning: failed to load legacy canvas {}: {err}; falling back to demo canvas",
                    path.display()
                );
                crate::demo::demo_canvas()
            }
        },
        None => crate::demo::demo_canvas(),
    };

    let data_dir_canonical = fs::canonicalize(&paths.data_dir)?;
    let project_path = legacy_file
        .and_then(|path| path.parent())
        .filter(|parent| parent.is_dir())
        .and_then(|parent| fs::canonicalize(parent).ok())
        .unwrap_or(data_dir_canonical);
    let project_path = project_path
        .to_str()
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "data directory path is not valid UTF-8",
            )
        })?
        .to_string();

    let workspace =
        Workspace::new_with_default_project(DEFAULT_PROJECT_NAME, &project_path, canvas);
    save_workspace_canvas(&workspace, paths, "c_main")?;
    save_workspace_index(&workspace, paths)?;
    Ok(workspace)
}

pub fn load_or_init_workspace(paths: &WorkspacePaths) -> io::Result<Workspace> {
    let legacy = std::env::var_os(CANVAS_ENV_VAR)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| paths.data_dir.join("canvas.json"));
    load_or_init_workspace_with_legacy(paths, Some(&legacy))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::demo_canvas;
    use crate::workspace::{
        AgentProjectMode, CanvasMeta, Project, ProjectRequest, Settings,
    };
    use std::ffi::OsString;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Mutex;
    use std::time::{SystemTime, UNIX_EPOCH};

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!(
                "agent-whiteboard-{tag}-{}-{nanos}-{}",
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

    struct EnvVarGuard {
        key: &'static str,
        previous: Option<OsString>,
    }

    impl EnvVarGuard {
        fn set(key: &'static str, value: &str) -> Self {
            let previous = std::env::var_os(key);
            std::env::set_var(key, value);
            Self { key, previous }
        }

        fn remove(key: &'static str) -> Self {
            let previous = std::env::var_os(key);
            std::env::remove_var(key);
            Self { key, previous }
        }
    }

    impl Drop for EnvVarGuard {
        fn drop(&mut self) {
            match &self.previous {
                Some(value) => std::env::set_var(self.key, value),
                None => std::env::remove_var(self.key),
            }
        }
    }

    #[test]
    fn save_and_load_round_trips_demo_canvas() {
        let dir = TempDir::new("save-load");
        let path = dir.path().join("nested").join("canvas.json");
        let canvas = demo_canvas();

        save_canvas(&canvas, &path).unwrap();
        let loaded = load_canvas(&path).unwrap();

        assert_eq!(loaded, canvas);
        assert!(path.exists());
        assert!(!PathBuf::from(format!("{}.tmp", path.display())).exists());
    }

    #[test]
    fn load_canvas_returns_err_for_missing_file() {
        let dir = TempDir::new("missing");
        let missing = dir.path().join("does-not-exist.json");

        let err = load_canvas(&missing).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn load_canvas_maps_invalid_json_to_invalid_data() {
        let dir = TempDir::new("invalid");
        let path = dir.path().join("broken.json");
        fs::write(&path, "{ not valid json").unwrap();

        let err = load_canvas(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn canvas_from_json_round_trips_demo_canvas() {
        let canvas = demo_canvas();
        let json = canvas_to_json(&canvas);
        assert!(json.contains('\n'));
        let decoded = canvas_from_json(&json).unwrap();
        assert_eq!(decoded, canvas);
    }

    #[test]
    fn default_canvas_path_honors_env_override() {
        let _env_lock = ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        struct EnvGuard(Option<OsString>);

        impl Drop for EnvGuard {
            fn drop(&mut self) {
                match &self.0 {
                    Some(value) => std::env::set_var(CANVAS_ENV_VAR, value),
                    None => std::env::remove_var(CANVAS_ENV_VAR),
                }
            }
        }

        let _guard = EnvGuard(std::env::var_os(CANVAS_ENV_VAR));

        let override_path = std::env::temp_dir().join("agent-whiteboard-custom.json");
        std::env::set_var(CANVAS_ENV_VAR, &override_path);
        assert_eq!(default_canvas_path(), override_path);

        std::env::set_var(CANVAS_ENV_VAR, "");
        let fallback = default_canvas_path();
        assert_eq!(
            fallback.file_name().and_then(|name| name.to_str()),
            Some("canvas.json")
        );
        assert_ne!(fallback, override_path);
    }

    #[test]
    fn workspace_paths_layout_is_stable() {
        let base = PathBuf::from("/tmp/aw-paths");
        let paths = WorkspacePaths::new(base.clone());
        assert_eq!(paths.data_dir, base);
        assert_eq!(paths.workspace_file(), base.join("workspace.json"));
        assert_eq!(
            paths.canvas_file("p1", "c2"),
            base.join("projects").join("p1").join("c2.json")
        );
        assert_eq!(paths.exports_dir(), base.join("exports"));
    }

    #[test]
    fn default_data_dir_resolves_env_precedence() {
        let _env_lock = ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let _data_guard = EnvVarGuard::remove(DATA_DIR_ENV_VAR);
        let _canvas_guard = EnvVarGuard::remove(CANVAS_ENV_VAR);

        let platform = default_data_dir();
        assert!(platform
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "agent-whiteboard"));
        assert_eq!(
            default_workspace_paths(),
            WorkspacePaths::new(platform)
        );

        let custom_data = std::env::temp_dir().join("aw-data-dir-env");
        let _data_set = EnvVarGuard::set(DATA_DIR_ENV_VAR, &custom_data.display().to_string());
        let custom_canvas = std::env::temp_dir().join("aw-canvas-env").join("canvas.json");
        let _canvas_set = EnvVarGuard::set(CANVAS_ENV_VAR, &custom_canvas.display().to_string());
        assert_eq!(default_data_dir(), custom_data);
        assert_eq!(
            default_workspace_paths(),
            WorkspacePaths::new(custom_data.clone())
        );

        let _data_empty = EnvVarGuard::set(DATA_DIR_ENV_VAR, "");
        let expected = PathBuf::from(format!("{}.workspace", custom_canvas.display()));
        assert_eq!(default_data_dir(), expected);
        assert_eq!(default_workspace_paths().data_dir, expected);
    }

    #[test]
    fn workspace_index_json_helpers_round_trip() {
        let index = WorkspaceIndex {
            projects: vec![Project {
                id: "p_1".to_string(),
                name: "项目".to_string(),
                path: "/tmp/proj".to_string(),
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

        let json = workspace_index_to_json(&index);
        assert!(json.contains('\n'));
        assert!(json.contains("\"direct\""));
        assert_eq!(workspace_index_from_json(&json).unwrap(), index);
        assert_eq!(
            workspace_index_from_json("{}").unwrap(),
            WorkspaceIndex::default()
        );
        assert!(workspace_index_from_json("{ broken").is_err());
    }

    #[test]
    fn first_run_bootstrap_writes_demo_canvas_and_default_project() {
        let dir = TempDir::new("bootstrap");
        let data_dir = dir.path().join("nested").join("data");
        let paths = WorkspacePaths::new(data_dir.clone());
        let demo = demo_canvas();

        let workspace = load_or_init_workspace_with_legacy(&paths, None).unwrap();

        let canonical_data_dir = fs::canonicalize(&data_dir).unwrap().display().to_string();
        assert_eq!(workspace.index.projects.len(), 1);
        let project = &workspace.index.projects[0];
        assert_eq!(project.id, "p_default");
        assert_eq!(project.name, DEFAULT_PROJECT_NAME);
        assert_eq!(project.path, canonical_data_dir);
        assert_eq!(project.canvases.len(), 1);
        assert_eq!(project.canvases[0].id, "c_main");
        assert_eq!(
            project.canvases[0].name,
            crate::workspace::DEFAULT_CANVAS_NAME
        );
        assert_eq!(workspace.index.active_project.as_deref(), Some("p_default"));
        assert_eq!(workspace.index.active_canvas.as_deref(), Some("c_main"));
        assert_eq!(
            workspace.index.settings.agent_project_mode,
            AgentProjectMode::Approval
        );
        assert!(workspace.index.pending_requests.is_empty());
        assert_eq!(workspace.canvases.len(), 1);
        assert_eq!(workspace.canvas("c_main"), Some(&demo));

        assert!(paths.workspace_file().exists());
        let canvas_file = paths.canvas_file("p_default", "c_main");
        assert!(canvas_file.exists());
        assert_eq!(load_canvas(&canvas_file).unwrap(), demo);

        let saved_index =
            workspace_index_from_json(&fs::read_to_string(paths.workspace_file()).unwrap())
                .unwrap();
        assert_eq!(saved_index, workspace.index);
        assert!(!PathBuf::from(format!("{}.tmp", paths.workspace_file().display())).exists());
        assert!(!PathBuf::from(format!("{}.tmp", canvas_file.display())).exists());

        let reloaded = load_or_init_workspace_with_legacy(&paths, None).unwrap();
        assert_eq!(reloaded, workspace);
    }

    #[test]
    fn missing_legacy_canvas_bootstraps_demo_with_data_dir_path() {
        let legacy_dir = TempDir::new("legacy-missing");
        let data_dir = TempDir::new("legacy-missing-data").path().join("data");
        let legacy_path = legacy_dir.path().join("canvas.json");
        assert!(!legacy_path.exists());
        let paths = WorkspacePaths::new(data_dir.clone());
        let demo = demo_canvas();

        let workspace =
            load_or_init_workspace_with_legacy(&paths, Some(&legacy_path)).unwrap();

        assert_eq!(workspace.canvas("c_main"), Some(&demo));
        assert_eq!(
            workspace.index.projects[0].path,
            fs::canonicalize(&data_dir).unwrap().display().to_string()
        );
        assert!(!legacy_path.exists());
        assert!(paths.workspace_file().exists());
    }

    #[test]
    fn legacy_migration_loads_legacy_canvas_and_leaves_legacy_file_untouched() {
        let legacy_dir = TempDir::new("legacy-src");
        let data_dir = TempDir::new("legacy-data").path().join("data");
        let legacy_path = legacy_dir.path().join("canvas.json");
        let mut legacy_canvas = demo_canvas();
        legacy_canvas.flowchart.nodes[0].label = "legacy-migrated".to_string();
        legacy_canvas.selection.nodes.push("n_goal".to_string());
        save_canvas(&legacy_canvas, &legacy_path).unwrap();
        let legacy_bytes = fs::read(&legacy_path).unwrap();

        let paths = WorkspacePaths::new(data_dir);
        let workspace =
            load_or_init_workspace_with_legacy(&paths, Some(&legacy_path)).unwrap();

        assert_eq!(workspace.canvas("c_main"), Some(&legacy_canvas));
        assert_eq!(workspace.index.projects.len(), 1);
        assert_eq!(
            workspace.index.projects[0].path,
            fs::canonicalize(legacy_dir.path()).unwrap().display().to_string()
        );
        assert_eq!(workspace.index.active_project.as_deref(), Some("p_default"));
        assert_eq!(workspace.index.active_canvas.as_deref(), Some("c_main"));
        assert!(paths.workspace_file().exists());
        let saved_canvas_file = paths.canvas_file("p_default", "c_main");
        assert!(saved_canvas_file.exists());
        assert_eq!(load_canvas(&saved_canvas_file).unwrap(), legacy_canvas);

        assert!(legacy_path.exists());
        assert_eq!(fs::read(&legacy_path).unwrap(), legacy_bytes);

        let reloaded =
            load_or_init_workspace_with_legacy(&paths, Some(&legacy_path)).unwrap();
        assert_eq!(reloaded, workspace);
    }

    #[test]
    fn legacy_migration_falls_back_to_demo_for_corrupt_legacy_file() {
        let legacy_dir = TempDir::new("legacy-corrupt");
        let data_dir = TempDir::new("legacy-corrupt-data").path().join("data");
        let legacy_path = legacy_dir.path().join("canvas.json");
        fs::write(&legacy_path, "{ definitely not json").unwrap();
        let legacy_bytes = fs::read(&legacy_path).unwrap();
        let demo = demo_canvas();

        let paths = WorkspacePaths::new(data_dir);
        let workspace =
            load_or_init_workspace_with_legacy(&paths, Some(&legacy_path)).unwrap();

        assert_eq!(workspace.canvas("c_main"), Some(&demo));
        assert_eq!(
            workspace.index.projects[0].path,
            fs::canonicalize(legacy_dir.path()).unwrap().display().to_string()
        );
        assert_eq!(fs::read(&legacy_path).unwrap(), legacy_bytes);
        assert!(paths.workspace_file().exists());
    }

    #[test]
    fn workspace_reload_round_trips_index_and_canvases() {
        let root = TempDir::new("roundtrip");
        let data_dir = root.path().join("data");
        let project_dir = root.path().join("other-project");
        fs::create_dir_all(&project_dir).unwrap();
        let paths = WorkspacePaths::new(data_dir);

        let mut workspace = load_or_init_workspace_with_legacy(&paths, None).unwrap();
        workspace.rename_project("p_default", "改名项目").unwrap();
        let extra_canvas = workspace
            .create_canvas("p_default", "设计稿", CanvasState::default())
            .unwrap();
        let (project_id, canvas_id) = workspace
            .create_project(
                "第二项目",
                &project_dir.display().to_string(),
                "主画布",
                CanvasState::default(),
            )
            .unwrap();
        assert!(workspace.set_active(&project_id, &canvas_id));

        let mut demo = demo_canvas();
        demo.flowchart.nodes[0].label = "changed".to_string();
        workspace
            .canvas_mut("c_main")
            .unwrap()
            .flowchart
            .nodes
            .push(demo.flowchart.nodes[0].clone());
        workspace
            .canvas_mut(&extra_canvas)
            .unwrap()
            .selection
            .steps
            .push("s_x".to_string());
        for project in &workspace.index.projects {
            for meta in &project.canvases {
                save_workspace_canvas(&workspace, &paths, &meta.id).unwrap();
            }
        }
        save_workspace_index(&workspace, &paths).unwrap();

        let reloaded = load_or_init_workspace_with_legacy(&paths, None).unwrap();
        assert_eq!(reloaded, workspace);
        assert_eq!(
            reloaded.index.active_project.as_deref(),
            Some(project_id.as_str())
        );
        assert_eq!(
            reloaded.index.active_canvas.as_deref(),
            Some(canvas_id.as_str())
        );
        assert_eq!(
            reloaded.canvas(&extra_canvas).unwrap().selection.steps,
            vec!["s_x".to_string()]
        );
    }

    #[test]
    fn reload_tolerates_missing_and_corrupt_canvas_files() {
        let root = TempDir::new("tolerant");
        let data_dir = root.path().join("data");
        let project_dir = root.path().join("project");
        fs::create_dir_all(&project_dir).unwrap();
        let paths = WorkspacePaths::new(data_dir);

        let mut workspace = load_or_init_workspace_with_legacy(&paths, None).unwrap();
        let mut extra_canvas_state = CanvasState::default();
        extra_canvas_state.selection.nodes.push("n_keep".to_string());
        let extra = workspace
            .create_canvas("p_default", "额外", extra_canvas_state)
            .unwrap();
        let (project_id, canvas_id) = workspace
            .create_project(
                "第二",
                &project_dir.display().to_string(),
                "主画布",
                CanvasState::default(),
            )
            .unwrap();
        assert!(workspace.set_active(&project_id, &canvas_id));
        save_workspace_canvas(&workspace, &paths, "c_main").unwrap();
        save_workspace_canvas(&workspace, &paths, &extra).unwrap();
        save_workspace_canvas(&workspace, &paths, &canvas_id).unwrap();

        let main_file = paths.canvas_file("p_default", "c_main");
        fs::remove_file(&main_file).unwrap();
        let extra_file = paths.canvas_file("p_default", &extra);
        fs::write(&extra_file, "{ broken").unwrap();
        let mut project_canvas = CanvasState::default();
        project_canvas.selection.nodes.push("n_new".to_string());
        workspace
            .canvases
            .insert(canvas_id.clone(), project_canvas.clone());
        save_workspace_canvas(&workspace, &paths, &canvas_id).unwrap();
        save_workspace_index(&workspace, &paths).unwrap();

        let reloaded = load_or_init_workspace_with_legacy(&paths, None).unwrap();
        assert_eq!(reloaded.index, workspace.index);
        assert_eq!(reloaded.canvas("c_main"), Some(&CanvasState::default()));
        assert_eq!(reloaded.canvas(&extra), Some(&CanvasState::default()));
        assert_eq!(reloaded.canvas(&canvas_id), Some(&project_canvas));
        assert!(!main_file.exists());
    }

    #[test]
    fn reload_normalizes_active_pair_to_valid_project_and_canvas() {
        let root = TempDir::new("normalize");
        let paths = WorkspacePaths::new(root.path().join("data"));

        let make_index = |active_project: Option<&str>, active_canvas: Option<&str>| {
            WorkspaceIndex {
                projects: vec![
                    Project {
                        id: "p_one".to_string(),
                        name: "一".to_string(),
                        path: "/tmp/one".to_string(),
                        canvases: vec![
                            CanvasMeta {
                                id: "c_one_a".to_string(),
                                name: "主画布".to_string(),
                            },
                            CanvasMeta {
                                id: "c_one_b".to_string(),
                                name: "副画布".to_string(),
                            },
                        ],
                    },
                    Project {
                        id: "p_two".to_string(),
                        name: "二".to_string(),
                        path: "/tmp/two".to_string(),
                        canvases: vec![CanvasMeta {
                            id: "c_two_a".to_string(),
                            name: "主画布".to_string(),
                        }],
                    },
                ],
                pending_requests: Vec::new(),
                settings: Settings::default(),
                active_project: active_project.map(str::to_string),
                active_canvas: active_canvas.map(str::to_string),
            }
        };

        let write_index = |index: &WorkspaceIndex| {
            fs::create_dir_all(&paths.data_dir).unwrap();
            fs::write(paths.workspace_file(), workspace_index_to_json(index)).unwrap();
        };

        write_index(&make_index(Some("p_two"), Some("c_two_a")));
        let ws = load_or_init_workspace_with_legacy(&paths, None).unwrap();
        assert_eq!(ws.index.active_project.as_deref(), Some("p_two"));
        assert_eq!(ws.index.active_canvas.as_deref(), Some("c_two_a"));

        write_index(&make_index(Some("p_two"), Some("c_one_a")));
        let ws = load_or_init_workspace_with_legacy(&paths, None).unwrap();
        assert_eq!(ws.index.active_project.as_deref(), Some("p_two"));
        assert_eq!(ws.index.active_canvas.as_deref(), Some("c_two_a"));

        write_index(&make_index(Some("missing"), Some("c_two_a")));
        let ws = load_or_init_workspace_with_legacy(&paths, None).unwrap();
        assert_eq!(ws.index.active_project.as_deref(), Some("p_one"));
        assert_eq!(ws.index.active_canvas.as_deref(), Some("c_one_a"));

        write_index(&make_index(None, None));
        let ws = load_or_init_workspace_with_legacy(&paths, None).unwrap();
        assert_eq!(ws.index.active_project.as_deref(), Some("p_one"));
        assert_eq!(ws.index.active_canvas.as_deref(), Some("c_one_a"));

        write_index(&WorkspaceIndex::default());
        let ws = load_or_init_workspace_with_legacy(&paths, None).unwrap();
        assert_eq!(ws.index.active_project, None);
        assert_eq!(ws.index.active_canvas, None);
    }

    #[test]
    fn save_workspace_canvas_rejects_unknown_canvas() {
        let root = TempDir::new("save-unknown");
        let paths = WorkspacePaths::new(root.path().join("data"));
        let workspace = load_or_init_workspace_with_legacy(&paths, None).unwrap();

        let err = save_workspace_canvas(&workspace, &paths, "missing").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(!paths.canvas_file("p_default", "missing").exists());
    }

    #[test]
    fn load_or_init_workspace_uses_canvas_env_or_default_legacy_path() {
        let _env_lock = ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let root = TempDir::new("wrapper-env");

        let legacy_dir = root.path().join("legacy");
        fs::create_dir_all(&legacy_dir).unwrap();
        let legacy_path = legacy_dir.join("canvas.json");
        let mut legacy_canvas = demo_canvas();
        legacy_canvas.flowchart.nodes[0].label = "from-env".to_string();
        save_canvas(&legacy_canvas, &legacy_path).unwrap();
        let data_dir = root.path().join("data-env");
        let _data_set = EnvVarGuard::set(DATA_DIR_ENV_VAR, &data_dir.display().to_string());
        let _canvas_set = EnvVarGuard::set(CANVAS_ENV_VAR, &legacy_path.display().to_string());

        let paths = default_workspace_paths();
        assert_eq!(paths, WorkspacePaths::new(data_dir));
        let workspace = load_or_init_workspace(&paths).unwrap();
        assert_eq!(workspace.canvas("c_main"), Some(&legacy_canvas));

        let data_dir2 = root.path().join("data-default");
        fs::create_dir_all(&data_dir2).unwrap();
        let default_legacy = data_dir2.join("canvas.json");
        let mut default_canvas = demo_canvas();
        default_canvas.flowchart.nodes[0].label = "from-data-dir".to_string();
        save_canvas(&default_canvas, &default_legacy).unwrap();
        let _data_set2 = EnvVarGuard::set(DATA_DIR_ENV_VAR, &data_dir2.display().to_string());
        let _canvas_remove = EnvVarGuard::remove(CANVAS_ENV_VAR);
        let paths2 = default_workspace_paths();
        let workspace2 = load_or_init_workspace(&paths2).unwrap();
        assert_eq!(workspace2.canvas("c_main"), Some(&default_canvas));
        assert!(default_legacy.exists());
    }
}
