use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::flowchart::{FlowEdge, FlowNode, Flowchart, NodeKind, TaskStatus};
use crate::sequence::{
    Contract, Participant, ParticipantKind, SequenceDiagram, SequenceStep, StepGroup, StepMode,
};

const DECISION_SIZE: [f32; 2] = [170.0, 86.0];
const DEFAULT_NODE_SIZE: [f32; 2] = [220.0, 64.0];
const GRID_ORIGIN: [f32; 2] = [20.0, 20.0];
const GRID_STEP: [f32; 2] = [260.0, 100.0];
const POS_MARGIN: f32 = 8.0;
const GRID_MARGIN: f32 = 12.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlowNodePatch {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub kind: Option<NodeKind>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub pos: Option<[f32; 2]>,
    #[serde(default)]
    pub code_ref: Option<String>,
    #[serde(default)]
    pub ambiguity: Option<String>,
    #[serde(default)]
    pub resolution: Option<String>,
    #[serde(default)]
    pub status: Option<TaskStatus>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlowEdgePatch {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub is_error_path: Option<bool>,
    #[serde(default)]
    pub is_dangling: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlowchartPatch {
    #[serde(default)]
    pub add_nodes: Vec<FlowNodePatch>,
    #[serde(default)]
    pub update_nodes: Vec<FlowNodePatch>,
    #[serde(default)]
    pub remove_nodes: Vec<String>,
    #[serde(default)]
    pub add_edges: Vec<FlowEdgePatch>,
    #[serde(default)]
    pub update_edges: Vec<FlowEdgePatch>,
    #[serde(default)]
    pub remove_edges: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AutoPlaced {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub pos: [f32; 2],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PatchOutcome {
    #[serde(default)]
    pub added_nodes: Vec<String>,
    #[serde(default)]
    pub updated_nodes: Vec<String>,
    #[serde(default)]
    pub removed_nodes: Vec<String>,
    #[serde(default)]
    pub added_edges: Vec<String>,
    #[serde(default)]
    pub updated_edges: Vec<String>,
    #[serde(default)]
    pub removed_edges: Vec<String>,
    #[serde(default)]
    pub cascade_removed_edges: Vec<String>,
    #[serde(default)]
    pub auto_placed: Vec<AutoPlaced>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SequenceParticipantPatch {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub kind: Option<ParticipantKind>,
    #[serde(default)]
    pub code_ref: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SequenceStepPatch {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub mode: Option<StepMode>,
    #[serde(default)]
    pub contract: Option<Contract>,
    #[serde(default)]
    pub group: Option<StepGroup>,
    #[serde(default)]
    pub ambiguity: Option<String>,
    #[serde(default)]
    pub resolution: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MoveStep {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub index: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SequencePatch {
    #[serde(default)]
    pub add_participants: Vec<SequenceParticipantPatch>,
    #[serde(default)]
    pub update_participants: Vec<SequenceParticipantPatch>,
    #[serde(default)]
    pub remove_participants: Vec<String>,
    #[serde(default)]
    pub add_steps: Vec<SequenceStepPatch>,
    #[serde(default)]
    pub update_steps: Vec<SequenceStepPatch>,
    #[serde(default)]
    pub remove_steps: Vec<String>,
    #[serde(default)]
    pub move_step: Option<MoveStep>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SequencePatchOutcome {
    #[serde(default)]
    pub added_participants: Vec<String>,
    #[serde(default)]
    pub updated_participants: Vec<String>,
    #[serde(default)]
    pub removed_participants: Vec<String>,
    #[serde(default)]
    pub added_steps: Vec<String>,
    #[serde(default)]
    pub updated_steps: Vec<String>,
    #[serde(default)]
    pub removed_steps: Vec<String>,
    #[serde(default)]
    pub moved_steps: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

fn next_unused_id(prefix: &str, taken: &HashSet<String>) -> String {
    let mut index = 1usize;
    loop {
        let candidate = format!("{prefix}_{index}");
        if !taken.contains(&candidate) {
            return candidate;
        }
        index += 1;
    }
}

fn non_empty(value: &str) -> Option<String> {
    if value.trim().is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn node_size(kind: NodeKind) -> [f32; 2] {
    if kind == NodeKind::Decision {
        DECISION_SIZE
    } else {
        DEFAULT_NODE_SIZE
    }
}

fn bboxes_overlap(
    pos: [f32; 2],
    size: [f32; 2],
    inflate: f32,
    other_pos: [f32; 2],
    other_size: [f32; 2],
) -> bool {
    let left = pos[0] - inflate;
    let top = pos[1] - inflate;
    let right = pos[0] + size[0] + inflate;
    let bottom = pos[1] + size[1] + inflate;
    let other_left = other_pos[0];
    let other_top = other_pos[1];
    let other_right = other_pos[0] + other_size[0];
    let other_bottom = other_pos[1] + other_size[1];

    left < other_right && right > other_left && top < other_bottom && bottom > other_top
}

fn overlaps_any(flowchart: &Flowchart, pos: [f32; 2], size: [f32; 2], inflate: f32) -> bool {
    flowchart.nodes.iter().any(|node| {
        bboxes_overlap(pos, size, inflate, node.pos, node_size(node.kind))
    })
}

fn find_free_pos(flowchart: &Flowchart, size: [f32; 2]) -> [f32; 2] {
    let max_right = flowchart
        .nodes
        .iter()
        .map(|node| node.pos[0] + node_size(node.kind)[0])
        .fold(0.0_f32, f32::max);
    let max_bottom = flowchart
        .nodes
        .iter()
        .map(|node| node.pos[1] + node_size(node.kind)[1])
        .fold(0.0_f32, f32::max);

    let max_col = ((max_right + GRID_MARGIN) / GRID_STEP[0]).ceil() as usize + 2;
    let max_row = ((max_bottom + GRID_MARGIN) / GRID_STEP[1]).ceil() as usize + 2;

    for row in 0..=max_row {
        for col in 0..=max_col {
            let pos = [
                GRID_ORIGIN[0] + col as f32 * GRID_STEP[0],
                GRID_ORIGIN[1] + row as f32 * GRID_STEP[1],
            ];
            if !overlaps_any(flowchart, pos, size, GRID_MARGIN) {
                return pos;
            }
        }
    }

    [
        GRID_ORIGIN[0] + (max_col + 1) as f32 * GRID_STEP[0],
        GRID_ORIGIN[1],
    ]
}

pub fn apply_flowchart_patch(flowchart: &mut Flowchart, patch: &FlowchartPatch) -> PatchOutcome {
    let mut outcome = PatchOutcome::default();
    let mut taken_node_ids: HashSet<String> =
        flowchart.nodes.iter().map(|node| node.id.clone()).collect();
    let mut taken_edge_ids: HashSet<String> =
        flowchart.edges.iter().map(|edge| edge.id.clone()).collect();

    for item in &patch.add_nodes {
        let Some(kind) = item.kind else {
            outcome
                .warnings
                .push("add_nodes: node is missing required field 'kind'".to_string());
            continue;
        };
        let id = match &item.id {
            Some(id) => {
                if taken_node_ids.contains(id) {
                    outcome
                        .warnings
                        .push(format!("add_nodes: duplicate node id '{id}'"));
                    continue;
                }
                id.clone()
            }
            None => next_unused_id("n", &taken_node_ids),
        };

        let size = node_size(kind);
        let pos = match item.pos {
            Some(pos) if !overlaps_any(flowchart, pos, size, POS_MARGIN) => pos,
            _ => {
                let pos = find_free_pos(flowchart, size);
                outcome.auto_placed.push(AutoPlaced {
                    id: id.clone(),
                    pos,
                });
                pos
            }
        };

        flowchart.nodes.push(FlowNode {
            id: id.clone(),
            kind,
            label: item
                .label
                .clone()
                .unwrap_or_else(|| "新节点".to_string()),
            pos,
            code_ref: item.code_ref.clone(),
            ambiguity: item.ambiguity.clone(),
            resolution: item.resolution.clone(),
            status: item.status,
        });
        taken_node_ids.insert(id.clone());
        outcome.added_nodes.push(id);
    }

    for item in &patch.update_nodes {
        let Some(id) = item.id.as_deref() else {
            outcome
                .warnings
                .push("update_nodes: node is missing required field 'id'".to_string());
            continue;
        };
        let Some(node) = flowchart.nodes.iter_mut().find(|node| node.id == id) else {
            outcome
                .warnings
                .push(format!("update_nodes: unknown node id '{id}'"));
            continue;
        };

        if let Some(label) = &item.label {
            node.label = label.clone();
        }
        if let Some(kind) = item.kind {
            node.kind = kind;
        }
        if let Some(pos) = item.pos {
            node.pos = pos;
        }
        if let Some(status) = item.status {
            node.status = Some(status);
        }
        if let Some(code_ref) = &item.code_ref {
            node.code_ref = non_empty(code_ref);
        }
        if let Some(ambiguity) = &item.ambiguity {
            node.ambiguity = non_empty(ambiguity);
        }
        if let Some(resolution) = &item.resolution {
            node.resolution = non_empty(resolution);
        }
        outcome.updated_nodes.push(id.to_string());
    }

    for id in &patch.remove_nodes {
        let Some(index) = flowchart.nodes.iter().position(|node| &node.id == id) else {
            outcome
                .warnings
                .push(format!("remove_nodes: unknown node id '{id}'"));
            continue;
        };
        flowchart.nodes.remove(index);
        taken_node_ids.remove(id);
        flowchart.edges.retain(|edge| {
            if &edge.from == id || &edge.to == id {
                taken_edge_ids.remove(&edge.id);
                outcome.cascade_removed_edges.push(edge.id.clone());
                false
            } else {
                true
            }
        });
        outcome.removed_nodes.push(id.clone());
    }

    for item in &patch.add_edges {
        let (Some(from), Some(to)) = (&item.from, &item.to) else {
            outcome.warnings.push(
                "add_edges: edge is missing required field 'from' or 'to'".to_string(),
            );
            continue;
        };
        let id = match &item.id {
            Some(id) => {
                if taken_edge_ids.contains(id) {
                    outcome
                        .warnings
                        .push(format!("add_edges: duplicate edge id '{id}'"));
                    continue;
                }
                id.clone()
            }
            None => next_unused_id("e", &taken_edge_ids),
        };
        let is_dangling = item.is_dangling.unwrap_or(false);
        if !is_dangling
            && (!flowchart.nodes.iter().any(|node| &node.id == from)
                || !flowchart.nodes.iter().any(|node| &node.id == to))
        {
            outcome.warnings.push(format!(
                "add_edges: edge '{id}' references missing node ('{from}' -> '{to}') while is_dangling is false"
            ));
            continue;
        }

        flowchart.edges.push(FlowEdge {
            id: id.clone(),
            from: from.clone(),
            to: to.clone(),
            label: item.label.clone().unwrap_or_default(),
            is_error_path: item.is_error_path.unwrap_or(false),
            is_dangling,
        });
        taken_edge_ids.insert(id.clone());
        outcome.added_edges.push(id);
    }

    for item in &patch.update_edges {
        let Some(id) = item.id.as_deref() else {
            outcome
                .warnings
                .push("update_edges: edge is missing required field 'id'".to_string());
            continue;
        };
        let Some(edge) = flowchart.edges.iter_mut().find(|edge| edge.id == id) else {
            outcome
                .warnings
                .push(format!("update_edges: unknown edge id '{id}'"));
            continue;
        };

        if let Some(label) = &item.label {
            edge.label = label.clone();
        }
        if let Some(from) = &item.from {
            edge.from = from.clone();
        }
        if let Some(to) = &item.to {
            edge.to = to.clone();
        }
        if let Some(is_error_path) = item.is_error_path {
            edge.is_error_path = is_error_path;
        }
        if let Some(is_dangling) = item.is_dangling {
            edge.is_dangling = is_dangling;
        }
        outcome.updated_edges.push(id.to_string());
    }

    for id in &patch.remove_edges {
        let Some(index) = flowchart.edges.iter().position(|edge| &edge.id == id) else {
            outcome
                .warnings
                .push(format!("remove_edges: unknown edge id '{id}'"));
            continue;
        };
        flowchart.edges.remove(index);
        taken_edge_ids.remove(id);
        outcome.removed_edges.push(id.clone());
    }

    outcome
}

pub fn apply_sequence_patch(
    diagram: &mut SequenceDiagram,
    patch: &SequencePatch,
) -> SequencePatchOutcome {
    let mut outcome = SequencePatchOutcome::default();
    let mut taken_participant_ids: HashSet<String> = diagram
        .participants
        .iter()
        .map(|participant| participant.id.clone())
        .collect();
    let mut taken_step_ids: HashSet<String> =
        diagram.steps.iter().map(|step| step.id.clone()).collect();

    for item in &patch.add_participants {
        let id = match &item.id {
            Some(id) => {
                if taken_participant_ids.contains(id) {
                    outcome
                        .warnings
                        .push(format!("add_participants: duplicate participant id '{id}'"));
                    continue;
                }
                id.clone()
            }
            None => next_unused_id("p", &taken_participant_ids),
        };

        diagram.participants.push(Participant {
            id: id.clone(),
            label: item
                .label
                .clone()
                .unwrap_or_else(|| "Participant".to_string()),
            kind: item.kind.unwrap_or(ParticipantKind::Service),
            code_ref: item.code_ref.clone(),
        });
        taken_participant_ids.insert(id.clone());
        outcome.added_participants.push(id);
    }

    for item in &patch.update_participants {
        let Some(id) = item.id.as_deref() else {
            outcome.warnings.push(
                "update_participants: participant is missing required field 'id'".to_string(),
            );
            continue;
        };
        let Some(participant) = diagram
            .participants
            .iter_mut()
            .find(|participant| participant.id == id)
        else {
            outcome
                .warnings
                .push(format!("update_participants: unknown participant id '{id}'"));
            continue;
        };

        if let Some(label) = &item.label {
            participant.label = label.clone();
        }
        if let Some(kind) = item.kind {
            participant.kind = kind;
        }
        if let Some(code_ref) = &item.code_ref {
            participant.code_ref = non_empty(code_ref);
        }
        outcome.updated_participants.push(id.to_string());
    }

    for id in &patch.remove_participants {
        let Some(index) = diagram
            .participants
            .iter()
            .position(|participant| &participant.id == id)
        else {
            outcome
                .warnings
                .push(format!("remove_participants: unknown participant id '{id}'"));
            continue;
        };
        diagram.participants.remove(index);
        taken_participant_ids.remove(id);

        let referencing: Vec<&str> = diagram
            .steps
            .iter()
            .filter(|step| &step.from == id || &step.to == id)
            .map(|step| step.id.as_str())
            .collect();
        if !referencing.is_empty() {
            outcome.warnings.push(format!(
                "remove_participants: removed participant '{id}' is still referenced by steps: {}",
                referencing.join(", ")
            ));
        }
        outcome.removed_participants.push(id.clone());
    }

    for item in &patch.add_steps {
        let (Some(from), Some(to)) = (&item.from, &item.to) else {
            outcome.warnings.push(
                "add_steps: step is missing required field 'from' or 'to'".to_string(),
            );
            continue;
        };
        if !diagram
            .participants
            .iter()
            .any(|participant| &participant.id == from)
            || !diagram
                .participants
                .iter()
                .any(|participant| &participant.id == to)
        {
            outcome.warnings.push(format!(
                "add_steps: step references missing participant ('{from}' -> '{to}')"
            ));
            continue;
        }
        let id = match &item.id {
            Some(id) => {
                if taken_step_ids.contains(id) {
                    outcome
                        .warnings
                        .push(format!("add_steps: duplicate step id '{id}'"));
                    continue;
                }
                id.clone()
            }
            None => next_unused_id("s", &taken_step_ids),
        };

        diagram.steps.push(SequenceStep {
            id: id.clone(),
            from: from.clone(),
            to: to.clone(),
            label: item.label.clone().unwrap_or_default(),
            mode: item.mode.unwrap_or(StepMode::Sync),
            contract: item.contract.clone(),
            group: item.group.clone(),
            ambiguity: item.ambiguity.clone(),
            resolution: item.resolution.clone(),
        });
        taken_step_ids.insert(id.clone());
        outcome.added_steps.push(id);
    }

    for item in &patch.update_steps {
        let Some(id) = item.id.as_deref() else {
            outcome
                .warnings
                .push("update_steps: step is missing required field 'id'".to_string());
            continue;
        };
        let Some(step) = diagram.steps.iter_mut().find(|step| step.id == id) else {
            outcome
                .warnings
                .push(format!("update_steps: unknown step id '{id}'"));
            continue;
        };

        if let Some(from) = &item.from {
            step.from = from.clone();
        }
        if let Some(to) = &item.to {
            step.to = to.clone();
        }
        if let Some(label) = &item.label {
            step.label = label.clone();
        }
        if let Some(mode) = item.mode {
            step.mode = mode;
        }
        if let Some(contract) = &item.contract {
            step.contract = Some(contract.clone());
        }
        if let Some(group) = &item.group {
            step.group = Some(group.clone());
        }
        if let Some(ambiguity) = &item.ambiguity {
            step.ambiguity = non_empty(ambiguity);
        }
        if let Some(resolution) = &item.resolution {
            step.resolution = non_empty(resolution);
        }
        outcome.updated_steps.push(id.to_string());
    }

    for id in &patch.remove_steps {
        let Some(index) = diagram.steps.iter().position(|step| &step.id == id) else {
            outcome
                .warnings
                .push(format!("remove_steps: unknown step id '{id}'"));
            continue;
        };
        diagram.steps.remove(index);
        taken_step_ids.remove(id);
        outcome.removed_steps.push(id.clone());
    }

    if let Some(move_step) = &patch.move_step {
        let Some(index) = diagram
            .steps
            .iter()
            .position(|step| step.id == move_step.id)
        else {
            outcome
                .warnings
                .push(format!("move_step: unknown step id '{}'", move_step.id));
            return outcome;
        };
        let step = diagram.steps.remove(index);
        let target = move_step.index.min(diagram.steps.len());
        diagram.steps.insert(target, step);
        outcome.moved_steps.push(move_step.id.clone());
    }

    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::demo_canvas;

    #[test]
    fn patch_structs_deserialize_with_defaults() {
        let flowchart_patch: FlowchartPatch = serde_json::from_str("{}").unwrap();
        assert_eq!(flowchart_patch, FlowchartPatch::default());
        let sequence_patch: SequencePatch = serde_json::from_str("{}").unwrap();
        assert_eq!(sequence_patch, SequencePatch::default());
        let node_patch: FlowNodePatch = serde_json::from_str("{}").unwrap();
        assert_eq!(node_patch, FlowNodePatch::default());
    }

    #[test]
    fn add_node_without_pos_is_auto_placed_without_moving_existing_nodes() {
        let mut canvas = demo_canvas();
        let before = canvas.flowchart.nodes.clone();

        let patch = FlowchartPatch {
            add_nodes: vec![FlowNodePatch {
                kind: Some(NodeKind::Task),
                ..Default::default()
            }],
            ..Default::default()
        };
        let outcome = apply_flowchart_patch(&mut canvas.flowchart, &patch);

        assert_eq!(outcome.added_nodes, vec!["n_1".to_string()]);
        assert_eq!(outcome.auto_placed.len(), 1);
        assert_eq!(outcome.auto_placed[0].id, "n_1");
        assert!(outcome.warnings.is_empty());

        let added = canvas
            .flowchart
            .nodes
            .iter()
            .find(|node| node.id == "n_1")
            .unwrap();
        assert_eq!(added.pos, outcome.auto_placed[0].pos);
        assert_eq!(added.label, "新节点");
        assert_eq!(added.kind, NodeKind::Task);

        for previous in &before {
            let current = canvas
                .flowchart
                .nodes
                .iter()
                .find(|node| node.id == previous.id)
                .unwrap();
            assert_eq!(current.pos, previous.pos, "existing node moved: {}", previous.id);
            assert!(
                !bboxes_overlap(
                    added.pos,
                    node_size(added.kind),
                    GRID_MARGIN,
                    current.pos,
                    node_size(current.kind)
                ),
                "auto-placed node overlaps {}",
                current.id
            );
        }
    }

    #[test]
    fn add_node_with_overlapping_pos_is_auto_placed_and_free_pos_is_kept() {
        let mut canvas = demo_canvas();
        let taken_pos = canvas.flowchart.nodes[0].pos;

        let patch = FlowchartPatch {
            add_nodes: vec![
                FlowNodePatch {
                    id: Some("n_overlap".to_string()),
                    kind: Some(NodeKind::Logic),
                    pos: Some(taken_pos),
                    ..Default::default()
                },
                FlowNodePatch {
                    id: Some("n_explicit".to_string()),
                    kind: Some(NodeKind::Decision),
                    pos: Some([2000.0, 2000.0]),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let outcome = apply_flowchart_patch(&mut canvas.flowchart, &patch);

        assert_eq!(outcome.added_nodes, vec!["n_overlap", "n_explicit"]);
        assert_eq!(outcome.auto_placed.len(), 1);
        assert_eq!(outcome.auto_placed[0].id, "n_overlap");
        assert_ne!(outcome.auto_placed[0].pos, taken_pos);

        let explicit = canvas
            .flowchart
            .nodes
            .iter()
            .find(|node| node.id == "n_explicit")
            .unwrap();
        assert_eq!(explicit.pos, [2000.0, 2000.0]);
    }

    #[test]
    fn update_node_fields_and_empty_strings_clear_optional_fields() {
        let mut canvas = demo_canvas();
        let patch = FlowchartPatch {
            update_nodes: vec![FlowNodePatch {
                id: Some("n_refresh_task".to_string()),
                label: Some("刷新 Token".to_string()),
                code_ref: Some("src/auth/refresh.rs:1-20".to_string()),
                ambiguity: Some("需要确认".to_string()),
                resolution: Some("采用单次使用".to_string()),
                status: Some(TaskStatus::Done),
                ..Default::default()
            }],
            ..Default::default()
        };
        let outcome = apply_flowchart_patch(&mut canvas.flowchart, &patch);
        assert_eq!(outcome.updated_nodes, vec!["n_refresh_task"]);
        assert!(outcome.warnings.is_empty());

        let node = canvas
            .flowchart
            .nodes
            .iter()
            .find(|node| node.id == "n_refresh_task")
            .unwrap();
        assert_eq!(node.label, "刷新 Token");
        assert_eq!(node.code_ref.as_deref(), Some("src/auth/refresh.rs:1-20"));
        assert_eq!(node.ambiguity.as_deref(), Some("需要确认"));
        assert_eq!(node.resolution.as_deref(), Some("采用单次使用"));
        assert_eq!(node.status, Some(TaskStatus::Done));

        let clear_patch = FlowchartPatch {
            update_nodes: vec![FlowNodePatch {
                id: Some("n_refresh_task".to_string()),
                code_ref: Some("   ".to_string()),
                ambiguity: Some(String::new()),
                resolution: Some(String::new()),
                ..Default::default()
            }],
            ..Default::default()
        };
        apply_flowchart_patch(&mut canvas.flowchart, &clear_patch);

        let node = canvas
            .flowchart
            .nodes
            .iter()
            .find(|node| node.id == "n_refresh_task")
            .unwrap();
        assert_eq!(node.code_ref, None);
        assert_eq!(node.ambiguity, None);
        assert_eq!(node.resolution, None);
        assert_eq!(node.label, "刷新 Token");
        assert_eq!(node.status, Some(TaskStatus::Done));
    }

    #[test]
    fn remove_node_cascades_edges_while_explicit_removes_are_separate() {
        let mut canvas = demo_canvas();
        let patch = FlowchartPatch {
            remove_nodes: vec!["n_refresh_task".to_string()],
            remove_edges: vec!["e_goal_jwt".to_string()],
            ..Default::default()
        };
        let outcome = apply_flowchart_patch(&mut canvas.flowchart, &patch);

        assert_eq!(outcome.removed_nodes, vec!["n_refresh_task"]);
        assert_eq!(outcome.removed_edges, vec!["e_goal_jwt"]);
        assert_eq!(
            outcome.cascade_removed_edges,
            vec!["e_mw_task", "e_task_constraint", "e_ambig_task"]
        );
        assert!(outcome.warnings.is_empty());
        assert!(!canvas
            .flowchart
            .nodes
            .iter()
            .any(|node| node.id == "n_refresh_task"));
        for id in [
            "e_mw_task",
            "e_task_constraint",
            "e_ambig_task",
            "e_goal_jwt",
        ] {
            assert!(!canvas.flowchart.edges.iter().any(|edge| edge.id == id));
        }
    }

    #[test]
    fn add_edge_requires_existing_endpoints_unless_dangling() {
        let mut canvas = demo_canvas();
        let edge_count = canvas.flowchart.edges.len();

        let patch = FlowchartPatch {
            add_edges: vec![
                FlowEdgePatch {
                    from: Some("n_goal".to_string()),
                    to: Some("n_missing".to_string()),
                    ..Default::default()
                },
                FlowEdgePatch {
                    id: Some("e_dangling_ok".to_string()),
                    from: Some("n_goal".to_string()),
                    to: Some("n_missing".to_string()),
                    is_dangling: Some(true),
                    label: Some("待补充".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let outcome = apply_flowchart_patch(&mut canvas.flowchart, &patch);

        assert_eq!(outcome.added_edges, vec!["e_dangling_ok"]);
        assert_eq!(outcome.warnings.len(), 1);
        assert!(outcome.warnings[0].contains("n_missing"));
        assert_eq!(canvas.flowchart.edges.len(), edge_count + 1);
        let added = canvas
            .flowchart
            .edges
            .iter()
            .find(|edge| edge.id == "e_dangling_ok")
            .unwrap();
        assert!(added.is_dangling);
        assert!(!added.is_error_path);
        assert_eq!(added.label, "待补充");
    }

    #[test]
    fn add_edge_without_id_skips_taken_ids_and_missing_fields_warn() {
        let mut chart = Flowchart::default();
        chart.nodes.push(FlowNode {
            id: "n_a".to_string(),
            kind: NodeKind::Logic,
            label: "A".to_string(),
            pos: [0.0, 0.0],
            code_ref: None,
            ambiguity: None,
            resolution: None,
            status: None,
        });
        chart.edges.push(FlowEdge {
            id: "e_1".to_string(),
            from: "n_a".to_string(),
            to: "n_a".to_string(),
            label: String::new(),
            is_error_path: false,
            is_dangling: false,
        });

        let patch = FlowchartPatch {
            add_edges: vec![
                FlowEdgePatch {
                    from: Some("n_a".to_string()),
                    to: Some("n_a".to_string()),
                    ..Default::default()
                },
                FlowEdgePatch {
                    id: Some("e_1".to_string()),
                    from: Some("n_a".to_string()),
                    to: Some("n_a".to_string()),
                    ..Default::default()
                },
                FlowEdgePatch {
                    id: Some("e_missing_to".to_string()),
                    from: Some("n_a".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let outcome = apply_flowchart_patch(&mut chart, &patch);

        assert_eq!(outcome.added_edges, vec!["e_2"]);
        assert_eq!(outcome.warnings.len(), 2);
    }

    #[test]
    fn unknown_ids_produce_warnings_without_panicking() {
        let mut canvas = demo_canvas();
        let patch = FlowchartPatch {
            update_nodes: vec![FlowNodePatch {
                id: Some("n_nope".to_string()),
                label: Some("x".to_string()),
                ..Default::default()
            }],
            remove_nodes: vec!["n_nope".to_string()],
            update_edges: vec![FlowEdgePatch {
                id: Some("e_nope".to_string()),
                label: Some("x".to_string()),
                ..Default::default()
            }],
            remove_edges: vec!["e_nope".to_string()],
            ..Default::default()
        };
        let outcome = apply_flowchart_patch(&mut canvas.flowchart, &patch);

        assert!(outcome.updated_nodes.is_empty());
        assert!(outcome.removed_nodes.is_empty());
        assert!(outcome.updated_edges.is_empty());
        assert!(outcome.removed_edges.is_empty());
        assert_eq!(outcome.warnings.len(), 4);
        assert!(outcome.warnings.iter().any(|w| w.contains("n_nope")));
        assert!(outcome.warnings.iter().any(|w| w.contains("e_nope")));
    }

    #[test]
    fn add_node_without_kind_warns_and_skips() {
        let mut canvas = demo_canvas();
        let patch = FlowchartPatch {
            add_nodes: vec![FlowNodePatch {
                id: Some("n_no_kind".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let outcome = apply_flowchart_patch(&mut canvas.flowchart, &patch);
        assert!(outcome.added_nodes.is_empty());
        assert_eq!(outcome.warnings.len(), 1);
        assert!(!canvas
            .flowchart
            .nodes
            .iter()
            .any(|node| node.id == "n_no_kind"));
    }

    #[test]
    fn sequence_patch_adds_updates_removes_and_moves() {
        let mut canvas = demo_canvas();
        let patch = SequencePatch {
            add_participants: vec![SequenceParticipantPatch {
                label: Some("Cache".to_string()),
                kind: Some(ParticipantKind::Database),
                ..Default::default()
            }],
            add_steps: vec![SequenceStepPatch {
                from: Some("p_client".to_string()),
                to: Some("p_gateway".to_string()),
                label: Some("GET /health".to_string()),
                ..Default::default()
            }],
            update_steps: vec![SequenceStepPatch {
                id: Some("s_1".to_string()),
                mode: Some(StepMode::Async),
                ..Default::default()
            }],
            remove_steps: vec!["s_login".to_string()],
            move_step: Some(MoveStep {
                id: "s_rotate".to_string(),
                index: 0,
            }),
            ..Default::default()
        };
        let outcome = apply_sequence_patch(&mut canvas.sequence, &patch);

        assert_eq!(outcome.added_participants, vec!["p_1"]);
        assert_eq!(outcome.added_steps, vec!["s_1"]);
        assert_eq!(outcome.updated_steps, vec!["s_1"]);
        assert_eq!(outcome.removed_steps, vec!["s_login"]);
        assert_eq!(outcome.moved_steps, vec!["s_rotate"]);
        assert!(outcome.warnings.is_empty());

        let participant = canvas
            .sequence
            .participants
            .iter()
            .find(|participant| participant.id == "p_1")
            .unwrap();
        assert_eq!(participant.label, "Cache");
        assert_eq!(participant.kind, ParticipantKind::Database);

        let step = canvas
            .sequence
            .steps
            .iter()
            .find(|step| step.id == "s_1")
            .unwrap();
        assert_eq!(step.mode, StepMode::Async);
        assert_eq!(step.label, "GET /health");
        assert_eq!(canvas.sequence.steps[0].id, "s_rotate");
        assert!(!canvas.sequence.steps.iter().any(|step| step.id == "s_login"));
    }

    #[test]
    fn sequence_patch_warns_on_duplicates_and_unknown_ids() {
        let mut canvas = demo_canvas();
        let patch = SequencePatch {
            add_participants: vec![SequenceParticipantPatch {
                id: Some("p_client".to_string()),
                ..Default::default()
            }],
            update_participants: vec![SequenceParticipantPatch {
                id: Some("p_nope".to_string()),
                ..Default::default()
            }],
            remove_participants: vec!["p_nope".to_string()],
            add_steps: vec![SequenceStepPatch {
                id: Some("s_login".to_string()),
                from: Some("p_client".to_string()),
                to: Some("p_gateway".to_string()),
                ..Default::default()
            }],
            update_steps: vec![SequenceStepPatch {
                id: Some("s_nope".to_string()),
                ..Default::default()
            }],
            remove_steps: vec!["s_nope".to_string()],
            move_step: Some(MoveStep {
                id: "s_nope".to_string(),
                index: 0,
            }),
        };
        let outcome = apply_sequence_patch(&mut canvas.sequence, &patch);

        assert!(outcome.added_participants.is_empty());
        assert!(outcome.added_steps.is_empty());
        assert!(outcome.moved_steps.is_empty());
        assert_eq!(outcome.warnings.len(), 7);
    }

    #[test]
    fn remove_participant_keeps_steps_and_warns_about_references() {
        let mut canvas = demo_canvas();
        let patch = SequencePatch {
            remove_participants: vec!["p_redis".to_string()],
            ..Default::default()
        };
        let outcome = apply_sequence_patch(&mut canvas.sequence, &patch);

        assert_eq!(outcome.removed_participants, vec!["p_redis"]);
        assert!(
            !canvas
                .sequence
                .participants
                .iter()
                .any(|participant| participant.id == "p_redis")
        );
        assert!(canvas
            .sequence
            .steps
            .iter()
            .any(|step| step.id == "s_get_user"));
        assert_eq!(outcome.warnings.len(), 1);
        assert!(outcome.warnings[0].contains("p_redis"));
    }

    #[test]
    fn update_sequence_fields_and_clear_strings() {
        let mut canvas = demo_canvas();
        let patch = SequencePatch {
            update_participants: vec![SequenceParticipantPatch {
                id: Some("p_auth".to_string()),
                code_ref: Some(String::new()),
                label: Some("Auth".to_string()),
                ..Default::default()
            }],
            update_steps: vec![SequenceStepPatch {
                id: Some("s_refresh".to_string()),
                resolution: Some("全部吊销".to_string()),
                ambiguity: Some(String::new()),
                contract: Some(Contract {
                    request: Some("{}".to_string()),
                    response: Some("{}".to_string()),
                    errors: Vec::new(),
                }),
                group: Some(StepGroup {
                    id: "g_refresh".to_string(),
                    kind: crate::sequence::GroupKind::Alt,
                    condition: "并发".to_string(),
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        let outcome = apply_sequence_patch(&mut canvas.sequence, &patch);
        assert_eq!(outcome.updated_participants, vec!["p_auth"]);
        assert_eq!(outcome.updated_steps, vec!["s_refresh"]);

        let participant = canvas
            .sequence
            .participants
            .iter()
            .find(|participant| participant.id == "p_auth")
            .unwrap();
        assert_eq!(participant.code_ref, None);
        assert_eq!(participant.label, "Auth");

        let step = canvas
            .sequence
            .steps
            .iter()
            .find(|step| step.id == "s_refresh")
            .unwrap();
        assert_eq!(step.ambiguity, None);
        assert_eq!(step.resolution.as_deref(), Some("全部吊销"));
        assert!(step.contract.is_some());
        assert!(step.group.is_some());
    }
}
