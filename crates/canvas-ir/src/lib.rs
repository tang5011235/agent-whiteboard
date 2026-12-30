pub mod context;
pub mod demo;
pub mod flowchart;
pub mod mermaid;
pub mod patch;
pub mod persistence;
pub mod sequence;
pub mod state;
pub mod workspace;

pub use context::{
    selected_context, FlowchartContext, ResolvedDecision, SelectedContext, SequenceContext,
};
pub use demo::demo_canvas;
pub use patch::{
    apply_flowchart_patch, apply_sequence_patch, AutoPlaced, FlowEdgePatch, FlowNodePatch,
    FlowchartPatch, MoveStep, PatchOutcome, SequenceParticipantPatch, SequencePatch,
    SequencePatchOutcome, SequenceStepPatch,
};
pub use flowchart::{FlowEdge, FlowNode, Flowchart, NodeKind, TaskStatus};
pub use mermaid::{export_mermaid, flowchart_to_mermaid, sequence_to_mermaid, DiagramKind};
pub use persistence::{
    canvas_from_json, canvas_to_json, default_canvas_path, default_data_dir,
    default_workspace_paths, load_canvas, load_or_init_workspace,
    load_or_init_workspace_with_legacy, save_canvas, save_workspace_canvas,
    save_workspace_index, workspace_index_from_json, workspace_index_to_json, WorkspacePaths,
    DATA_DIR_ENV_VAR,
};
pub use sequence::{
    Contract, ContractError, GroupKind, Participant, ParticipantKind, SequenceDiagram,
    SequenceStep, StepGroup, StepMode,
};
pub use state::{CanvasState, Selection};
pub use workspace::{
    AgentProjectMode, CanvasMeta, CanvasTarget, Project, ProjectRequest, RequestOutcome, Settings,
    Workspace, WorkspaceIndex, DEFAULT_CANVAS_NAME, DEFAULT_PROJECT_NAME,
};
