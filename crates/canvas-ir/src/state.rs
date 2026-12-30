use serde::{Deserialize, Serialize};

use crate::flowchart::Flowchart;
use crate::sequence::SequenceDiagram;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Selection {
    #[serde(default)]
    pub nodes: Vec<String>,
    #[serde(default)]
    pub edges: Vec<String>,
    #[serde(default)]
    pub steps: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CanvasState {
    #[serde(default)]
    pub flowchart: Flowchart,
    #[serde(default)]
    pub sequence: SequenceDiagram,
    #[serde(default)]
    pub selection: Selection,
}

impl CanvasState {
    pub fn clear_selection(&mut self) {
        self.selection.nodes.clear();
        self.selection.edges.clear();
        self.selection.steps.clear();
    }
}
