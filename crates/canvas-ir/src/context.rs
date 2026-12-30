use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::flowchart::{FlowEdge, FlowNode, NodeKind};
use crate::sequence::{Participant, SequenceStep};
use crate::state::{CanvasState, Selection};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResolvedDecision {
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub ambiguity: String,
    #[serde(default)]
    pub resolution: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlowchartContext {
    #[serde(default)]
    pub nodes: Vec<FlowNode>,
    #[serde(default)]
    pub edges: Vec<FlowEdge>,
    #[serde(default)]
    pub constraints: Vec<FlowNode>,
    #[serde(default)]
    pub resolved_decisions: Vec<ResolvedDecision>,
    #[serde(default)]
    pub unresolved_decisions: Vec<ResolvedDecision>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SequenceContext {
    #[serde(default)]
    pub participants: Vec<Participant>,
    #[serde(default)]
    pub steps: Vec<SequenceStep>,
    #[serde(default)]
    pub resolved_decisions: Vec<ResolvedDecision>,
    #[serde(default)]
    pub unresolved_decisions: Vec<ResolvedDecision>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SelectedContext {
    #[serde(default)]
    pub selection: Selection,
    #[serde(default)]
    pub flowchart: FlowchartContext,
    #[serde(default)]
    pub sequence: SequenceContext,
}

fn node_decision(target: &str, node: &FlowNode) -> ResolvedDecision {
    ResolvedDecision {
        target: target.to_string(),
        id: node.id.clone(),
        ambiguity: node.ambiguity.clone().unwrap_or_default(),
        resolution: node.resolution.clone().unwrap_or_default(),
    }
}

fn step_decision(step: &SequenceStep) -> ResolvedDecision {
    ResolvedDecision {
        target: "step".to_string(),
        id: step.id.clone(),
        ambiguity: step.ambiguity.clone().unwrap_or_default(),
        resolution: step.resolution.clone().unwrap_or_default(),
    }
}

pub fn selected_context(state: &CanvasState) -> SelectedContext {
    let mut selected_node_ids: Vec<String> = Vec::new();
    let mut seen_node_ids: HashSet<String> = HashSet::new();
    for id in &state.selection.nodes {
        if !seen_node_ids.contains(id)
            && state.flowchart.nodes.iter().any(|node| &node.id == id)
        {
            seen_node_ids.insert(id.clone());
            selected_node_ids.push(id.clone());
        }
    }

    let nodes: Vec<FlowNode> = selected_node_ids
        .iter()
        .filter_map(|id| {
            state
                .flowchart
                .nodes
                .iter()
                .find(|node| &node.id == id)
                .cloned()
        })
        .collect();

    let selected_node_set: HashSet<&str> =
        selected_node_ids.iter().map(String::as_str).collect();
    let constraints: Vec<FlowNode> = state
        .flowchart
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Constraint)
        .filter(|node| {
            state.flowchart.edges.iter().any(|edge| {
                (edge.from == node.id && selected_node_set.contains(edge.to.as_str()))
                    || (edge.to == node.id && selected_node_set.contains(edge.from.as_str()))
            })
        })
        .cloned()
        .collect();

    let mut context_node_ids: HashSet<String> = selected_node_ids.iter().cloned().collect();
    context_node_ids.extend(constraints.iter().map(|node| node.id.clone()));

    let mut seen_edge_ids: HashSet<String> = HashSet::new();
    let edges: Vec<FlowEdge> = state
        .flowchart
        .edges
        .iter()
        .filter(|edge| {
            (context_node_ids.contains(&edge.from) && context_node_ids.contains(&edge.to))
                || state.selection.edges.contains(&edge.id)
        })
        .filter(|edge| seen_edge_ids.insert(edge.id.clone()))
        .cloned()
        .collect();

    let mut decision_nodes: Vec<&FlowNode> = Vec::new();
    let mut seen_decision_nodes: HashSet<&str> = HashSet::new();
    for id in &selected_node_ids {
        if let Some(node) = state.flowchart.nodes.iter().find(|node| &node.id == id) {
            if seen_decision_nodes.insert(node.id.as_str()) {
                decision_nodes.push(node);
            }
        }
    }
    for constraint in &constraints {
        if seen_decision_nodes.insert(constraint.id.as_str()) {
            decision_nodes.push(constraint);
        }
    }

    let mut flowchart_resolved = Vec::new();
    let mut flowchart_unresolved = Vec::new();
    for node in decision_nodes {
        if node.is_resolved() {
            flowchart_resolved.push(node_decision("node", node));
        } else if node.has_unresolved_ambiguity() {
            flowchart_unresolved.push(node_decision("node", node));
        }
    }

    let mut selected_step_ids: Vec<String> = Vec::new();
    let mut seen_step_ids: HashSet<String> = HashSet::new();
    for id in &state.selection.steps {
        if !seen_step_ids.contains(id) && state.sequence.steps.iter().any(|step| &step.id == id) {
            seen_step_ids.insert(id.clone());
            selected_step_ids.push(id.clone());
        }
    }

    let steps: Vec<SequenceStep> = selected_step_ids
        .iter()
        .filter_map(|id| {
            state
                .sequence
                .steps
                .iter()
                .find(|step| &step.id == id)
                .cloned()
        })
        .collect();

    let mut referenced_participants: HashSet<&str> = HashSet::new();
    for step in &steps {
        referenced_participants.insert(step.from.as_str());
        referenced_participants.insert(step.to.as_str());
    }
    let participants: Vec<Participant> = state
        .sequence
        .participants
        .iter()
        .filter(|participant| referenced_participants.contains(participant.id.as_str()))
        .cloned()
        .collect();

    let mut sequence_resolved = Vec::new();
    let mut sequence_unresolved = Vec::new();
    for step in &steps {
        if step.is_resolved() {
            sequence_resolved.push(step_decision(step));
        } else if step.has_unresolved_ambiguity() {
            sequence_unresolved.push(step_decision(step));
        }
    }

    SelectedContext {
        selection: state.selection.clone(),
        flowchart: FlowchartContext {
            nodes,
            edges,
            constraints,
            resolved_decisions: flowchart_resolved,
            unresolved_decisions: flowchart_unresolved,
        },
        sequence: SequenceContext {
            participants,
            steps,
            resolved_decisions: sequence_resolved,
            unresolved_decisions: sequence_unresolved,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::demo_canvas;

    #[test]
    fn empty_selection_produces_empty_context_with_valid_json() {
        let canvas = demo_canvas();
        let context = selected_context(&canvas);

        assert!(context.flowchart.nodes.is_empty());
        assert!(context.flowchart.edges.is_empty());
        assert!(context.flowchart.constraints.is_empty());
        assert!(context.flowchart.resolved_decisions.is_empty());
        assert!(context.flowchart.unresolved_decisions.is_empty());
        assert!(context.sequence.participants.is_empty());
        assert!(context.sequence.steps.is_empty());
        assert!(context.sequence.resolved_decisions.is_empty());
        assert!(context.sequence.unresolved_decisions.is_empty());

        let json = serde_json::to_string(&context).unwrap();
        let decoded: SelectedContext = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, context);
    }

    #[test]
    fn selected_task_pulls_in_linked_constraint_and_edges() {
        let mut canvas = demo_canvas();
        canvas.selection.nodes = vec!["n_refresh_task".to_string()];

        let context = selected_context(&canvas);

        assert_eq!(context.selection, canvas.selection);
        assert_eq!(
            context
                .flowchart
                .nodes
                .iter()
                .map(|node| node.id.as_str())
                .collect::<Vec<_>>(),
            vec!["n_refresh_task"]
        );
        assert_eq!(
            context
                .flowchart
                .constraints
                .iter()
                .map(|node| node.id.as_str())
                .collect::<Vec<_>>(),
            vec!["n_constraint"]
        );
        assert_eq!(
            context
                .flowchart
                .edges
                .iter()
                .map(|edge| edge.id.as_str())
                .collect::<Vec<_>>(),
            vec!["e_task_constraint"]
        );
        assert!(context.flowchart.resolved_decisions.is_empty());
        assert!(context.flowchart.unresolved_decisions.is_empty());
    }

    #[test]
    fn edges_include_both_endpoints_in_selection_or_constraints_and_explicit_edges() {
        let mut canvas = demo_canvas();
        canvas.selection.nodes = vec![
            "n_middleware".to_string(),
            "n_refresh_task".to_string(),
            "n_unknown".to_string(),
        ];
        canvas.selection.edges = vec!["e_goal_jwt".to_string(), "e_missing".to_string()];

        let context = selected_context(&canvas);

        assert_eq!(
            context
                .flowchart
                .nodes
                .iter()
                .map(|node| node.id.as_str())
                .collect::<Vec<_>>(),
            vec!["n_middleware", "n_refresh_task"]
        );
        assert_eq!(
            context
                .flowchart
                .constraints
                .iter()
                .map(|node| node.id.as_str())
                .collect::<Vec<_>>(),
            vec!["n_constraint"]
        );
        assert_eq!(
            context
                .flowchart
                .edges
                .iter()
                .map(|edge| edge.id.as_str())
                .collect::<Vec<_>>(),
            vec!["e_goal_jwt", "e_mw_task", "e_task_constraint"]
        );
    }

    #[test]
    fn node_resolved_and_unresolved_decisions_include_selected_nodes_and_constraints() {
        let mut canvas = demo_canvas();
        for node in &mut canvas.flowchart.nodes {
            if node.id == "n_constraint" {
                node.ambiguity = Some("约束需要确认".to_string());
                node.resolution = Some("保持单次使用".to_string());
            }
        }
        canvas.selection.nodes = vec![
            "n_refresh_task".to_string(),
            "n_concurrent_refresh".to_string(),
            "n_missing".to_string(),
        ];

        let unresolved = selected_context(&canvas);
        assert_eq!(unresolved.flowchart.unresolved_decisions.len(), 1);
        assert_eq!(
            unresolved.flowchart.unresolved_decisions[0],
            ResolvedDecision {
                target: "node".to_string(),
                id: "n_concurrent_refresh".to_string(),
                ambiguity: "两个标签页同时刷新时：复用同一个新 Token，还是全部吊销？"
                    .to_string(),
                resolution: String::new(),
            }
        );
        assert_eq!(unresolved.flowchart.resolved_decisions.len(), 1);
        assert_eq!(
            unresolved.flowchart.resolved_decisions[0],
            ResolvedDecision {
                target: "node".to_string(),
                id: "n_constraint".to_string(),
                ambiguity: "约束需要确认".to_string(),
                resolution: "保持单次使用".to_string(),
            }
        );

        for node in &mut canvas.flowchart.nodes {
            if node.id == "n_concurrent_refresh" {
                node.resolution = Some("全部吊销".to_string());
            }
        }
        let resolved = selected_context(&canvas);
        assert!(resolved.flowchart.unresolved_decisions.is_empty());
        assert_eq!(resolved.flowchart.resolved_decisions.len(), 2);
        assert!(resolved
            .flowchart
            .resolved_decisions
            .iter()
            .any(|decision| decision.id == "n_concurrent_refresh"
                && decision.target == "node"
                && decision.resolution == "全部吊销"));
    }

    #[test]
    fn sequence_selection_resolves_participants_and_step_decisions() {
        let mut canvas = demo_canvas();
        canvas.selection.steps = vec!["s_refresh".to_string(), "s_missing".to_string()];

        let context = selected_context(&canvas);

        assert_eq!(
            context
                .sequence
                .steps
                .iter()
                .map(|step| step.id.as_str())
                .collect::<Vec<_>>(),
            vec!["s_refresh"]
        );
        assert_eq!(
            context
                .sequence
                .participants
                .iter()
                .map(|participant| participant.id.as_str())
                .collect::<Vec<_>>(),
            vec!["p_client", "p_gateway"]
        );
        assert_eq!(
            context.sequence.unresolved_decisions,
            vec![ResolvedDecision {
                target: "step".to_string(),
                id: "s_refresh".to_string(),
                ambiguity: "两个标签页同时刷新时：复用同一个新 Token，还是全部吊销？"
                    .to_string(),
                resolution: String::new(),
            }]
        );
        assert!(context.sequence.resolved_decisions.is_empty());

        for step in &mut canvas.sequence.steps {
            if step.id == "s_refresh" {
                step.resolution = Some("复用同一个新 Token".to_string());
            }
        }
        let resolved = selected_context(&canvas);
        assert!(resolved.sequence.unresolved_decisions.is_empty());
        assert_eq!(
            resolved.sequence.resolved_decisions,
            vec![ResolvedDecision {
                target: "step".to_string(),
                id: "s_refresh".to_string(),
                ambiguity: "两个标签页同时刷新时：复用同一个新 Token，还是全部吊销？"
                    .to_string(),
                resolution: "复用同一个新 Token".to_string(),
            }]
        );
    }

    #[test]
    fn sequence_participants_are_unique_in_diagram_order() {
        let mut canvas = demo_canvas();
        canvas.selection.steps = vec![
            "s_revoke".to_string(),
            "s_refresh".to_string(),
            "s_login".to_string(),
        ];

        let context = selected_context(&canvas);

        assert_eq!(
            context
                .sequence
                .steps
                .iter()
                .map(|step| step.id.as_str())
                .collect::<Vec<_>>(),
            vec!["s_revoke", "s_refresh", "s_login"]
        );
        assert_eq!(
            context
                .sequence
                .participants
                .iter()
                .map(|participant| participant.id.as_str())
                .collect::<Vec<_>>(),
            vec!["p_client", "p_gateway", "p_auth", "p_oauth"]
        );
    }
}
