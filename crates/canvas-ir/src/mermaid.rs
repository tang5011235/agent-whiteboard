use std::collections::{HashMap, HashSet};

use crate::flowchart::{Flowchart, NodeKind, TaskStatus};
use crate::sequence::{GroupKind, SequenceDiagram, StepMode};
use crate::state::CanvasState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagramKind {
    Flowchart,
    Sequence,
}

pub fn flowchart_to_mermaid(flowchart: &Flowchart) -> String {
    let mut lines = vec!["flowchart TD".to_string()];

    let mut id_map: HashMap<String, String> = HashMap::new();
    let mut node_ids: HashSet<String> = HashSet::new();
    let mut declared_ids: HashSet<String> = HashSet::new();
    for node in &flowchart.nodes {
        let sanitized = sanitize_id(&node.id);
        declared_ids.insert(sanitized.clone());
        id_map.insert(node.id.clone(), sanitized);
        node_ids.insert(node.id.clone());
    }

    let mut placeholder_ids: Vec<String> = Vec::new();
    let mut dangling_flags: Vec<bool> = Vec::with_capacity(flowchart.edges.len());

    for edge in &flowchart.edges {
        let missing_target = !node_ids.contains(&edge.to);
        if missing_target {
            let sanitized = id_map
                .entry(edge.to.clone())
                .or_insert_with(|| sanitize_id(&edge.to))
                .clone();
            if declared_ids.insert(sanitized.clone()) {
                placeholder_ids.push(sanitized);
            }
        }
        dangling_flags.push(edge.is_dangling || missing_target);
    }

    for node in &flowchart.nodes {
        let id = &id_map[&node.id];
        let mut label = escape_flow_label(&node.label);
        if node.kind == NodeKind::Task {
            if let Some(status) = node.status {
                let suffix = match status {
                    TaskStatus::Pending => "Pending",
                    TaskStatus::Running => "Running",
                    TaskStatus::Done => "Done",
                    TaskStatus::Failed => "Failed",
                };
                label.push_str(" · ");
                label.push_str(suffix);
            }
        }
        let declaration = match node.kind {
            NodeKind::Goal => format!("{id}([\"{label}\"])"),
            NodeKind::Logic | NodeKind::Task => format!("{id}[\"{label}\"]"),
            NodeKind::Decision => format!("{id}{{\"{label}\"}}"),
            NodeKind::Impact => format!("{id}[[\"{label}\"]]"),
            NodeKind::Constraint => format!("{id}>\"{label}\"]"),
        };
        lines.push(declaration);
    }

    for id in &placeholder_ids {
        lines.push(format!("{id}[\"待补充\"]"));
    }

    let mut link_styles: Vec<String> = Vec::new();
    for (index, edge) in flowchart.edges.iter().enumerate() {
        let from = resolve_id(&id_map, &edge.from);
        let to = resolve_id(&id_map, &edge.to);
        let is_dangling = dangling_flags[index];
        let arrow = if edge.is_error_path || is_dangling {
            "-.->"
        } else {
            "-->"
        };
        let label = escape_flow_label(&edge.label);
        if label.is_empty() {
            lines.push(format!("{from} {arrow} {to}"));
        } else {
            lines.push(format!("{from} {arrow}|{label}| {to}"));
        }
        if edge.is_error_path || is_dangling {
            link_styles.push(format!("linkStyle {index} stroke:#f87171"));
        }
    }

    if !flowchart.nodes.is_empty() || !flowchart.edges.is_empty() {
        lines.push("classDef pending fill:#3a1a1d,stroke:#f87171,color:#e8ebf2".to_string());
        lines.push("classDef resolved fill:#173225,stroke:#4ade80,color:#e8ebf2".to_string());

        for node in &flowchart.nodes {
            let id = &id_map[&node.id];
            if node.has_unresolved_ambiguity() {
                lines.push(format!("class {id} pending"));
            }
            if node.is_resolved() {
                lines.push(format!("class {id} resolved"));
            }
        }
        for id in &placeholder_ids {
            lines.push(format!("class {id} pending"));
        }
        lines.extend(link_styles);
    }

    lines.join("\n")
}

pub fn sequence_to_mermaid(sequence: &SequenceDiagram) -> String {
    let mut lines = vec!["sequenceDiagram".to_string()];

    let mut id_map: HashMap<String, String> = HashMap::new();
    for participant in &sequence.participants {
        id_map.insert(participant.id.clone(), sanitize_id(&participant.id));
    }

    for participant in &sequence.participants {
        let sid = &id_map[&participant.id];
        let label = escape_newlines(&participant.label);
        lines.push(format!("participant {sid} as {label}"));
    }

    for (index, step) in sequence.steps.iter().enumerate() {
        let group_id = step.group.as_ref().map(|group| group.id.as_str());
        let prev_group_id = index
            .checked_sub(1)
            .and_then(|prev| sequence.steps[prev].group.as_ref())
            .map(|group| group.id.as_str());
        let next_group_id = sequence
            .steps
            .get(index + 1)
            .and_then(|next| next.group.as_ref())
            .map(|group| group.id.as_str());
        let starts_group = group_id.is_some() && group_id != prev_group_id;
        let ends_group = group_id.is_some() && group_id != next_group_id;

        if let (true, Some(group)) = (starts_group, step.group.as_ref()) {
            let keyword = match group.kind {
                GroupKind::Alt => "alt",
                GroupKind::Loop => "loop",
                GroupKind::Opt => "opt",
            };
            lines.push(format!("{keyword} {}", escape_newlines(&group.condition)));
        }

        if !step.id.is_empty() {
            lines.push(format!("%% step {}", escape_newlines(&step.id)));
        }

        let from_sid = resolve_id(&id_map, &step.from);
        let to_sid = resolve_id(&id_map, &step.to);
        let arrow = match step.mode {
            StepMode::Sync => "->>",
            StepMode::Async => "--)",
        };
        lines.push(format!(
            "{from_sid}{arrow}{to_sid}: {}",
            escape_newlines(&step.label)
        ));

        if let Some(contract) = &step.contract {
            let mut parts: Vec<String> = Vec::new();
            if let Some(request) = &contract.request {
                parts.push(format!("req: {}", escape_newlines(request)));
            }
            if let Some(response) = &contract.response {
                parts.push(format!("resp: {}", escape_newlines(response)));
            }
            if !contract.errors.is_empty() {
                let errors = contract
                    .errors
                    .iter()
                    .map(|error| {
                        let code = escape_newlines(&error.code);
                        let desc = escape_newlines(&error.desc);
                        if desc.is_empty() {
                            code
                        } else {
                            format!("{code} {desc}")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                parts.push(format!("errors: {errors}"));
            }
            if !parts.is_empty() {
                lines.push(format!("Note right of {to_sid}: {}", parts.join("<br/>")));
            }
        }

        if step.has_unresolved_ambiguity() {
            let question = escape_newlines(step.ambiguity.as_deref().unwrap_or(""));
            lines.push(format!("Note over {from_sid},{to_sid}: 待确认：{question}"));
        }
        if step.is_resolved() {
            let resolution = escape_newlines(step.resolution.as_deref().unwrap_or(""));
            lines.push(format!(
                "Note over {from_sid},{to_sid}: 已消解：{resolution}"
            ));
        }

        if ends_group {
            lines.push("end".to_string());
        }
    }

    lines.join("\n")
}

pub fn export_mermaid(state: &CanvasState, kind: DiagramKind) -> String {
    match kind {
        DiagramKind::Flowchart => flowchart_to_mermaid(&state.flowchart),
        DiagramKind::Sequence => sequence_to_mermaid(&state.sequence),
    }
}

fn sanitize_id(raw: &str) -> String {
    let mut sanitized: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if matches!(sanitized.chars().next(), None | Some('0'..='9')) {
        sanitized.insert_str(0, "n_");
    }
    sanitized
}

fn resolve_id(id_map: &HashMap<String, String>, raw_id: &str) -> String {
    id_map
        .get(raw_id)
        .cloned()
        .unwrap_or_else(|| sanitize_id(raw_id))
}

fn escape_newlines(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "<br/>")
}

fn escape_flow_label(text: &str) -> String {
    escape_newlines(text).replace('"', "#quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::demo_canvas;
    use crate::flowchart::{FlowEdge, FlowNode};
    use crate::sequence::{
        Contract, ContractError, Participant, ParticipantKind, SequenceStep, StepGroup,
    };

    fn flow_node(id: &str, kind: NodeKind, label: &str) -> FlowNode {
        FlowNode {
            id: id.to_string(),
            kind,
            label: label.to_string(),
            pos: [0.0, 0.0],
            code_ref: None,
            ambiguity: None,
            resolution: None,
            status: None,
        }
    }

    fn flow_edge(id: &str, from: &str, to: &str, label: &str) -> FlowEdge {
        FlowEdge {
            id: id.to_string(),
            from: from.to_string(),
            to: to.to_string(),
            label: label.to_string(),
            is_error_path: false,
            is_dangling: false,
        }
    }

    fn participant(id: &str, label: &str) -> Participant {
        Participant {
            id: id.to_string(),
            label: label.to_string(),
            kind: ParticipantKind::Service,
            code_ref: None,
        }
    }

    fn step(id: &str, from: &str, to: &str, label: &str, mode: StepMode) -> SequenceStep {
        SequenceStep {
            id: id.to_string(),
            from: from.to_string(),
            to: to.to_string(),
            label: label.to_string(),
            mode,
            contract: None,
            group: None,
            ambiguity: None,
            resolution: None,
        }
    }

    #[test]
    fn demo_flowchart_renders_expected_mermaid() {
        let output = flowchart_to_mermaid(&demo_canvas().flowchart);

        assert!(output.starts_with("flowchart TD"));
        assert!(output.contains("{\"Token 有效？\"}"));
        assert!(output.contains("-.->"));
        assert!(output.contains("缺少分支"));
        assert!(output.contains("classDef pending"));
        assert!(output.contains("Refresh Token 轮转 · Running"));
        assert!(output.contains("旧 Token 兼容层 · Done"));
        assert!(output.contains("class n_concurrent_refresh pending"));
        assert!(output.contains("n_missing_expiry[\"待补充\"]"));
        assert!(output.contains("class n_missing_expiry pending"));
        assert!(output.contains("linkStyle 2 stroke:#f87171"));
        assert!(output.contains("linkStyle 4 stroke:#f87171"));
    }

    #[test]
    fn demo_sequence_renders_expected_mermaid() {
        let output = sequence_to_mermaid(&demo_canvas().sequence);

        assert!(output.starts_with("sequenceDiagram"));
        assert!(output.contains("participant p_client as Client · 浏览器"));
        assert!(output.contains("->>"));
        assert!(output.contains("--)"));
        assert!(output.contains("alt 凭证有效"));
        assert!(output.contains("end"));
        assert!(output.contains("待确认："));
        assert!(output.contains(
            "Note right of p_gateway: req: { email, password }<br/>resp: { access, refresh }<br/>errors: 401 INVALID_CREDENTIALS"
        ));
        assert!(output.contains("errors: 401 TOKEN_EXPIRED, 409 REFRESH_REUSED"));
    }

    #[test]
    fn export_mermaid_switches_by_diagram_kind() {
        let canvas = demo_canvas();

        let flowchart = export_mermaid(&canvas, DiagramKind::Flowchart);
        let sequence = export_mermaid(&canvas, DiagramKind::Sequence);

        assert_eq!(flowchart, flowchart_to_mermaid(&canvas.flowchart));
        assert_eq!(sequence, sequence_to_mermaid(&canvas.sequence));
        assert!(flowchart.starts_with("flowchart TD"));
        assert!(sequence.starts_with("sequenceDiagram"));
    }

    #[test]
    fn flowchart_escapes_quotes_and_newlines() {
        let node = flow_node("n_quote", NodeKind::Logic, "say \"hi\"\r\nnext");
        let edge = flow_edge("e_1", "n_quote", "n_quote", "line1\n\"line2\"");
        let flowchart = Flowchart {
            nodes: vec![node],
            edges: vec![edge],
        };

        let output = flowchart_to_mermaid(&flowchart);

        assert!(output.contains("n_quote[\"say #quot;hi#quot;<br/>next\"]"));
        assert!(output.contains("n_quote -->|line1<br/>#quot;line2#quot;| n_quote"));
    }

    #[test]
    fn sequence_escapes_newlines() {
        let p = participant("p_a", "Client\r\nBrowser");
        let mut s = step("s_1", "p_a", "p_a", "first\nsecond", StepMode::Sync);
        s.contract = Some(Contract {
            request: Some("req\nbody".to_string()),
            response: None,
            errors: vec![],
        });
        s.group = Some(StepGroup {
            id: "g_1".to_string(),
            kind: GroupKind::Alt,
            condition: "valid\n?".to_string(),
        });
        s.ambiguity = Some("question\npart".to_string());
        let sequence = SequenceDiagram {
            participants: vec![p],
            steps: vec![s],
        };

        let output = sequence_to_mermaid(&sequence);

        assert!(output.contains("participant p_a as Client<br/>Browser"));
        assert!(output.contains("alt valid<br/>?"));
        assert!(output.contains("p_a->>p_a: first<br/>second"));
        assert!(output.contains("Note right of p_a: req: req<br/>body"));
        assert!(output.contains("Note over p_a,p_a: 待确认：question<br/>part"));
    }

    #[test]
    fn flowchart_sanitizes_ids_and_matches_edges() {
        let flowchart = Flowchart {
            nodes: vec![
                flow_node("123 start", NodeKind::Goal, "Goal"),
                flow_node("", NodeKind::Logic, "Empty"),
                flow_node("bad-id!", NodeKind::Logic, "Bad"),
            ],
            edges: vec![flow_edge("e_1", "123 start", "bad-id!", "")],
        };

        let output = flowchart_to_mermaid(&flowchart);

        assert!(output.contains("n_123_start([\"Goal\"])"));
        assert!(output.contains("n_[\"Empty\"]"));
        assert!(output.contains("bad_id_[\"Bad\"]"));
        assert!(output.contains("n_123_start --> bad_id_"));
    }

    #[test]
    fn flowchart_task_status_suffixes() {
        let mut pending = flow_node("n_pending", NodeKind::Task, "Pending task");
        pending.status = Some(TaskStatus::Pending);
        let mut failed = flow_node("n_failed", NodeKind::Task, "Failed task");
        failed.status = Some(TaskStatus::Failed);
        let plain = flow_node("n_plain", NodeKind::Task, "Plain task");
        let flowchart = Flowchart {
            nodes: vec![pending, failed, plain],
            edges: vec![],
        };

        let output = flowchart_to_mermaid(&flowchart);

        assert!(output.contains("n_pending[\"Pending task · Pending\"]"));
        assert!(output.contains("n_failed[\"Failed task · Failed\"]"));
        assert!(output.contains("n_plain[\"Plain task\"]"));
    }

    #[test]
    fn flowchart_placeholders_are_declared_once_and_styled() {
        let flowchart = Flowchart {
            nodes: vec![flow_node("n_start", NodeKind::Goal, "Start")],
            edges: vec![
                flow_edge("e_1", "n_start", "n_missing", "first"),
                {
                    let mut edge = flow_edge("e_2", "n_start", "n_missing", "second");
                    edge.is_error_path = true;
                    edge
                },
                {
                    let mut edge = flow_edge("e_3", "n_start", "n_other_missing", "");
                    edge.is_dangling = true;
                    edge
                },
            ],
        };

        let output = flowchart_to_mermaid(&flowchart);

        assert_eq!(output.matches("n_missing[\"待补充\"]").count(), 1);
        assert_eq!(output.matches("n_other_missing[\"待补充\"]").count(), 1);
        assert!(output.contains("n_start -.->|first| n_missing"));
        assert!(output.contains("n_start -.->|second| n_missing"));
        assert!(output.contains("n_start -.-> n_other_missing"));
        assert!(output.contains("class n_missing pending"));
        assert!(output.contains("class n_other_missing pending"));
        assert!(output.contains("linkStyle 0 stroke:#f87171"));
        assert!(output.contains("linkStyle 1 stroke:#f87171"));
        assert!(output.contains("linkStyle 2 stroke:#f87171"));
    }

    #[test]
    fn flowchart_marks_resolved_nodes() {
        let mut node = flow_node("n_resolved", NodeKind::Decision, "Resolved?");
        node.ambiguity = Some("open".to_string());
        node.resolution = Some("done".to_string());
        let flowchart = Flowchart {
            nodes: vec![node],
            edges: vec![],
        };

        let output = flowchart_to_mermaid(&flowchart);

        assert!(output.contains("classDef resolved"));
        assert!(output.contains("class n_resolved resolved"));
        assert!(!output.contains("class n_resolved pending"));
    }

    #[test]
    fn empty_diagrams_emit_only_headers() {
        assert_eq!(flowchart_to_mermaid(&Flowchart::default()), "flowchart TD");
        assert_eq!(
            sequence_to_mermaid(&SequenceDiagram::default()),
            "sequenceDiagram"
        );
    }

    #[test]
    fn sequence_groups_use_contiguous_runs_and_all_group_kinds() {
        let mut first = step("s_1", "p_a", "p_b", "poll", StepMode::Async);
        first.group = Some(StepGroup {
            id: "g_poll".to_string(),
            kind: GroupKind::Loop,
            condition: "pending".to_string(),
        });
        let mut second = step("s_2", "p_b", "p_a", "done", StepMode::Sync);
        second.group = Some(StepGroup {
            id: "g_poll".to_string(),
            kind: GroupKind::Loop,
            condition: "pending".to_string(),
        });
        let mut third = step("s_3", "p_a", "p_b", "maybe", StepMode::Sync);
        third.group = Some(StepGroup {
            id: "g_opt".to_string(),
            kind: GroupKind::Opt,
            condition: "optional".to_string(),
        });
        let fourth = step("s_4", "p_a", "p_b", "plain", StepMode::Sync);
        let sequence = SequenceDiagram {
            participants: vec![participant("p_a", "A"), participant("p_b", "B")],
            steps: vec![first, second, third, fourth],
        };

        let output = sequence_to_mermaid(&sequence);
        let lines: Vec<&str> = output.lines().collect();

        assert_eq!(
            lines.iter().filter(|line| **line == "loop pending").count(),
            1
        );
        assert_eq!(
            lines.iter().filter(|line| **line == "opt optional").count(),
            1
        );
        assert_eq!(lines.iter().filter(|line| **line == "end").count(), 2);
        assert!(lines.contains(&"p_a--)p_b: poll"));
        assert!(lines.contains(&"p_b->>p_a: done"));
    }

    #[test]
    fn sequence_contract_only_includes_existing_parts() {
        let mut only_response = step("s_1", "p_a", "p_b", "get", StepMode::Sync);
        only_response.contract = Some(Contract {
            request: None,
            response: Some("{ id }".to_string()),
            errors: vec![],
        });
        let mut empty_contract = step("s_2", "p_a", "p_b", "noop", StepMode::Sync);
        empty_contract.contract = Some(Contract::default());
        let mut errors_only = step("s_3", "p_a", "p_b", "call", StepMode::Sync);
        errors_only.contract = Some(Contract {
            request: None,
            response: None,
            errors: vec![ContractError {
                code: "500".to_string(),
                desc: "BOOM".to_string(),
            }],
        });
        let sequence = SequenceDiagram {
            participants: vec![participant("p_a", "A"), participant("p_b", "B")],
            steps: vec![only_response, empty_contract, errors_only],
        };

        let output = sequence_to_mermaid(&sequence);

        assert!(output.contains("Note right of p_b: resp: { id }"));
        assert!(output.contains("Note right of p_b: errors: 500 BOOM"));
        assert_eq!(output.matches("Note right of p_b:").count(), 2);
    }

    #[test]
    fn sequence_keeps_step_ids_as_comments() {
        let sequence = SequenceDiagram {
            participants: vec![participant("p_a", "A"), participant("p_b", "B")],
            steps: vec![step("s_cache", "p_a", "p_b", "GET cache", StepMode::Sync)],
        };

        let output = sequence_to_mermaid(&sequence);

        assert!(output.lines().any(|line| line == "%% step s_cache"));
    }

    #[test]
    fn sequence_marks_resolved_ambiguity() {
        let mut resolved = step("s_1", "p_a", "p_b", "decide", StepMode::Sync);
        resolved.ambiguity = Some("which?".to_string());
        resolved.resolution = Some("use A".to_string());
        let sequence = SequenceDiagram {
            participants: vec![participant("p_a", "A"), participant("p_b", "B")],
            steps: vec![resolved],
        };

        let output = sequence_to_mermaid(&sequence);

        assert!(output.contains("Note over p_a,p_b: 已消解：use A"));
        assert!(!output.contains("待确认："));
    }
}
