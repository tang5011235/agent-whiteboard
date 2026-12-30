use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParticipantKind {
    Client,
    Service,
    Database,
    External,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Participant {
    pub id: String,
    pub label: String,
    pub kind: ParticipantKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_ref: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepMode {
    Sync,
    Async,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct ContractError {
    pub code: String,
    #[serde(default)]
    pub desc: String,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Contract {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<String>,
    #[serde(default)]
    pub errors: Vec<ContractError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupKind {
    Alt,
    Loop,
    Opt,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepGroup {
    pub id: String,
    pub kind: GroupKind,
    pub condition: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SequenceStep {
    pub id: String,
    pub from: String,
    pub to: String,
    pub label: String,
    pub mode: StepMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<Contract>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<StepGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ambiguity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
}

impl SequenceStep {
    pub fn has_unresolved_ambiguity(&self) -> bool {
        self.ambiguity.is_some() && self.resolution.is_none()
    }

    pub fn is_resolved(&self) -> bool {
        self.ambiguity.is_some() && self.resolution.is_some()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SequenceDiagram {
    #[serde(default)]
    pub participants: Vec<Participant>,
    #[serde(default)]
    pub steps: Vec<SequenceStep>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step_with_ambiguity() -> SequenceStep {
        SequenceStep {
            id: "s_test".to_string(),
            from: "p_a".to_string(),
            to: "p_b".to_string(),
            label: "需要确认".to_string(),
            mode: StepMode::Sync,
            contract: None,
            group: None,
            ambiguity: Some("尚未决定".to_string()),
            resolution: None,
        }
    }

    #[test]
    fn step_mode_serializes_as_pascal_case() {
        let json = serde_json::to_string(&StepMode::Sync).unwrap();
        assert!(json.contains("Sync"));
    }

    #[test]
    fn step_ambiguity_helpers_track_resolution() {
        let mut step = step_with_ambiguity();
        assert!(step.has_unresolved_ambiguity());
        assert!(!step.is_resolved());

        step.resolution = Some("x".to_string());
        assert!(!step.has_unresolved_ambiguity());
        assert!(step.is_resolved());
    }

    #[test]
    fn step_without_ambiguity_is_neither_unresolved_nor_resolved() {
        let mut step = step_with_ambiguity();
        step.ambiguity = None;
        step.resolution = Some("x".to_string());
        assert!(!step.has_unresolved_ambiguity());
        assert!(!step.is_resolved());
    }
}
