use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeKind {
    Goal,
    Logic,
    Decision,
    Impact,
    Task,
    Constraint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TaskStatus {
    #[default]
    Pending,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlowNode {
    pub id: String,
    pub kind: NodeKind,
    pub label: String,
    pub pos: [f32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ambiguity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<TaskStatus>,
}

impl FlowNode {
    pub fn has_unresolved_ambiguity(&self) -> bool {
        self.ambiguity.is_some() && self.resolution.is_none()
    }

    pub fn is_resolved(&self) -> bool {
        self.ambiguity.is_some() && self.resolution.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlowEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub is_error_path: bool,
    #[serde(default)]
    pub is_dangling: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Flowchart {
    #[serde(default)]
    pub nodes: Vec<FlowNode>,
    #[serde(default)]
    pub edges: Vec<FlowEdge>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node_with_ambiguity() -> FlowNode {
        FlowNode {
            id: "n_test".to_string(),
            kind: NodeKind::Decision,
            label: "需要确认？".to_string(),
            pos: [0.0, 0.0],
            code_ref: None,
            ambiguity: Some("尚未决定".to_string()),
            resolution: None,
            status: None,
        }
    }

    #[test]
    fn node_kind_serializes_as_pascal_case() {
        let json = serde_json::to_string(&NodeKind::Decision).unwrap();
        assert!(json.contains("Decision"));
    }

    #[test]
    fn node_ambiguity_helpers_track_resolution() {
        let mut node = node_with_ambiguity();
        assert!(node.has_unresolved_ambiguity());
        assert!(!node.is_resolved());

        node.resolution = Some("x".to_string());
        assert!(!node.has_unresolved_ambiguity());
        assert!(node.is_resolved());
    }

    #[test]
    fn node_without_ambiguity_is_neither_unresolved_nor_resolved() {
        let mut node = node_with_ambiguity();
        node.ambiguity = None;
        node.resolution = Some("x".to_string());
        assert!(!node.has_unresolved_ambiguity());
        assert!(!node.is_resolved());
    }
}
