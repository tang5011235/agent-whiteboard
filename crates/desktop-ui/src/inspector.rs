use canvas_ir::{
    CanvasState, Contract, ContractError, FlowNode, NodeKind, SequenceStep, StepMode, TaskStatus,
};
use eframe::egui;
use egui::{Align, Color32, FontId, Layout, RichText, Stroke};

use crate::theme;

#[derive(Default)]
pub struct InspectorState {
    pub draft_target: Option<String>,
    pub resolution_draft: String,
}

struct TargetMeta {
    id: String,
    title: &'static str,
    unresolved: bool,
    resolved: bool,
    resolution: Option<String>,
}

#[derive(Clone, Copy)]
enum SelectedTarget {
    Node(usize),
    Step(usize),
}

pub fn show(ui: &mut egui::Ui, state: &mut CanvasState, insp: &mut InspectorState) {
    let target = resolve_target(state);
    let meta = target.map(|target| match target {
        SelectedTarget::Node(index) => {
            let node = &state.flowchart.nodes[index];
            TargetMeta {
                id: node.id.clone(),
                title: "检视",
                unresolved: node.has_unresolved_ambiguity(),
                resolved: node.is_resolved(),
                resolution: node.resolution.clone(),
            }
        }
        SelectedTarget::Step(index) => {
            let step = &state.sequence.steps[index];
            TargetMeta {
                id: step.id.clone(),
                title: "步骤检视",
                unresolved: step.has_unresolved_ambiguity(),
                resolved: step.is_resolved(),
                resolution: step.resolution.clone(),
            }
        }
    });

    if let Some(meta) = &meta {
        if insp.draft_target.as_deref() != Some(meta.id.as_str()) {
            insp.draft_target = Some(meta.id.clone());
            insp.resolution_draft = meta.resolution.clone().unwrap_or_default();
        }
    } else {
        insp.draft_target = None;
        insp.resolution_draft.clear();
    }

    let title = meta.as_ref().map_or("检视", |meta| meta.title);
    let unresolved = meta.as_ref().is_some_and(|meta| meta.unresolved);
    let resolved = meta.as_ref().is_some_and(|meta| meta.resolved);

    inspector_header(ui, title, unresolved, resolved);

    let Some(target) = target else {
        ui.add_space(10.0);
        ui.add(
            egui::Label::new(
                RichText::new("在画布上选中节点或步骤以查看与编辑")
                    .color(theme::muted())
                    .size(12.5),
            )
            .wrap(),
        );
        return;
    };

    ui.add_space(10.0);
    egui::ScrollArea::vertical()
        .id_salt("inspector_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;

            match target {
                SelectedTarget::Node(index) => {
                    show_node_form(ui, &mut state.flowchart.nodes[index], insp);
                }
                SelectedTarget::Step(index) => {
                    let participants: Vec<(String, String)> = state
                        .sequence
                        .participants
                        .iter()
                        .map(|participant| (participant.id.clone(), participant.label.clone()))
                        .collect();
                    show_step_form(ui, &mut state.sequence.steps[index], &participants, insp);
                }
            }
        });
}

fn resolve_target(state: &CanvasState) -> Option<SelectedTarget> {
    state
        .selection
        .nodes
        .first()
        .and_then(|node_id| {
            state
                .flowchart
                .nodes
                .iter()
                .position(|node| &node.id == node_id)
        })
        .map(SelectedTarget::Node)
        .or_else(|| {
            state
                .selection
                .steps
                .first()
                .and_then(|step_id| {
                    state
                        .sequence
                        .steps
                        .iter()
                        .position(|step| &step.id == step_id)
                })
                .map(SelectedTarget::Step)
        })
}

fn inspector_header(ui: &mut egui::Ui, title: &str, unresolved: bool, resolved: bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong().color(theme::text()).size(15.0));

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if unresolved {
                chip(ui, "待确认", theme::danger(), theme::chip_danger_fill());
            } else if resolved {
                chip(ui, "已消解", theme::success(), theme::chip_success_fill());
            }
        });
    });
}

fn chip(ui: &mut egui::Ui, text: &str, color: Color32, fill: Color32) {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).strong().color(color).size(10.5));
        });
}

fn show_node_form(ui: &mut egui::Ui, node: &mut FlowNode, insp: &mut InspectorState) {
    let node_id = node.id.clone();
    let caption = match node.status {
        Some(status) => format!(
            "{} · {}",
            node_kind_label(node.kind),
            task_status_label(status)
        ),
        None => node_kind_label(node.kind).to_string(),
    };
    id_row(ui, &node_id, &caption);

    field(ui, "名称 label", |ui| {
        ui.add(
            styled_text_edit(&mut node.label, false, 1, false)
                .id_salt(("inspector_node_label", node_id.as_str())),
        );
    });

    field(ui, "代码引用 code_ref", |ui| {
        optional_text_edit(
            ui,
            &mut node.code_ref,
            ("inspector_node_code_ref", node_id.as_str()),
            false,
            true,
            "",
        );
    });

    if node.kind == NodeKind::Task {
        field(ui, "执行状态 status", |ui| {
            status_selector(ui, &mut node.status);
        });
    }

    if let Some(ambiguity) = node.ambiguity.clone() {
        ambiguity_block(ui, &node_id, &ambiguity, &mut node.resolution, insp);
    }
}

fn show_step_form(
    ui: &mut egui::Ui,
    step: &mut SequenceStep,
    participants: &[(String, String)],
    insp: &mut InspectorState,
) {
    let step_id = step.id.clone();
    step_id_row(ui, &step_id, step.mode);

    field(ui, "从 / 到", |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let combo_width = ((ui.available_width() - 26.0) / 2.0).max(64.0);

            participant_combo(
                ui,
                ("inspector_step_from", step_id.as_str()),
                participants,
                &mut step.from,
                combo_width,
            );
            ui.label(RichText::new("→").color(theme::muted()).size(13.0));
            participant_combo(
                ui,
                ("inspector_step_to", step_id.as_str()),
                participants,
                &mut step.to,
                combo_width,
            );
        });
    });

    field(ui, "名称 label", |ui| {
        ui.add(
            styled_text_edit(&mut step.label, false, 1, false)
                .id_salt(("inspector_step_label", step_id.as_str())),
        );
    });

    field(ui, "调用模式 mode", |ui| {
        mode_selector(ui, &mut step.mode);
    });

    contract_fields(ui, &mut step.contract, &step_id);

    if let Some(ambiguity) = step.ambiguity.clone() {
        ambiguity_block(ui, &step_id, &ambiguity, &mut step.resolution, insp);
    }
}

fn id_row(ui: &mut egui::Ui, id: &str, caption: &str) {
    ui.horizontal(|ui| {
        ui.add(
            egui::Label::new(RichText::new(id).monospace().color(theme::muted()).size(11.5))
                .truncate(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(caption).color(theme::muted()).size(11.5));
        });
    });
}

fn step_id_row(ui: &mut egui::Ui, id: &str, mode: StepMode) {
    ui.horizontal(|ui| {
        ui.add(
            egui::Label::new(RichText::new(id).monospace().color(theme::muted()).size(11.5))
                .truncate(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            mode_chip(ui, step_mode_label(mode));
        });
    });
}

fn mode_chip(ui: &mut egui::Ui, label: &str) {
    egui::Frame::new()
        .fill(theme::surface_2())
        .stroke(Stroke::new(1.0, theme::border()))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(label)
                    .monospace()
                    .color(theme::muted())
                    .size(10.5),
            );
        });
}

fn participant_combo(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    participants: &[(String, String)],
    value: &mut String,
    width: f32,
) {
    let selected_text = participants
        .iter()
        .find(|(id, _)| id == value)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| {
            if value.is_empty() {
                "选择参与者".to_string()
            } else {
                value.clone()
            }
        });

    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.bg_fill = theme::bg();
        visuals.widgets.inactive.weak_bg_fill = theme::bg();
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, theme::border());
        visuals.widgets.hovered.bg_fill = theme::surface_2();
        visuals.widgets.hovered.weak_bg_fill = theme::surface_2();
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, theme::primary());
        visuals.widgets.active.bg_fill = theme::surface_2();
        visuals.widgets.active.weak_bg_fill = theme::surface_2();
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, theme::primary());
        visuals.widgets.open.bg_fill = theme::bg();
        visuals.widgets.open.weak_bg_fill = theme::bg();
        visuals.widgets.open.bg_stroke = Stroke::new(1.0, theme::border());

        egui::ComboBox::from_id_salt(id_salt)
            .width(width)
            .truncate()
            .selected_text(RichText::new(selected_text).size(12.5).color(theme::text()))
            .show_ui(ui, |ui| {
                for (id, label) in participants {
                    let _ = ui.selectable_value(value, id.clone(), label.as_str());
                }
            });
    });
}

fn mode_selector(ui: &mut egui::Ui, mode: &mut StepMode) {
    egui::Frame::new()
        .fill(theme::bg())
        .stroke(Stroke::new(1.0, theme::border()))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            let gap = 2.0;
            let button_width = ((ui.available_width() - gap) / 2.0).max(48.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;

                for (option, label) in [
                    (StepMode::Sync, "同步 Sync"),
                    (StepMode::Async, "异步 Async"),
                ] {
                    let active = *mode == option;
                    let button =
                        egui::Button::new(RichText::new(label).size(12.0).color(if active {
                            theme::text()
                        } else {
                            theme::muted()
                        }))
                        .fill(if active {
                            theme::surface()
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if active {
                            Stroke::new(1.0, theme::border())
                        } else {
                            Stroke::NONE
                        })
                        .min_size(egui::vec2(button_width, 26.0));

                    if ui.add(button).clicked() {
                        *mode = option;
                    }
                }
            });
        });
}

fn status_selector(ui: &mut egui::Ui, status: &mut Option<TaskStatus>) {
    let current = status.unwrap_or(TaskStatus::Pending);

    egui::Frame::new()
        .fill(theme::bg())
        .stroke(Stroke::new(1.0, theme::border()))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            let gap = 2.0;
            let button_width = ((ui.available_width() - gap * 3.0) / 4.0).max(40.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.spacing_mut().button_padding = egui::vec2(2.0, 3.0);

                for option in [
                    TaskStatus::Pending,
                    TaskStatus::Running,
                    TaskStatus::Done,
                    TaskStatus::Failed,
                ] {
                    let active = current == option;
                    let button = egui::Button::new(
                        RichText::new(task_status_label(option))
                            .size(11.0)
                            .color(if active { theme::text() } else { theme::muted() }),
                    )
                    .fill(if active {
                        theme::surface()
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(if active {
                        Stroke::new(1.0, theme::border())
                    } else {
                        Stroke::NONE
                    })
                    .min_size(egui::vec2(button_width, 24.0));

                    if ui.add(button).clicked() {
                        *status = Some(option);
                    }
                }
            });
        });
}

fn contract_fields(ui: &mut egui::Ui, contract_slot: &mut Option<Contract>, step_id: &str) {
    let mut contract = contract_slot.clone().unwrap_or_default();
    if show_contract_contents(ui, &mut contract, step_id) {
        *contract_slot = Some(contract);
    }
}

fn show_contract_contents(ui: &mut egui::Ui, contract: &mut Contract, step_id: &str) -> bool {
    let mut changed = false;

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;

        field_label(ui, "接口契约 contract");
        ui.add_space(4.0);

        field_label(ui, "请求 request");
        changed |= optional_text_edit(
            ui,
            &mut contract.request,
            ("inspector_contract_request", step_id),
            true,
            true,
            "",
        );

        field_label(ui, "响应 response");
        changed |= optional_text_edit(
            ui,
            &mut contract.response,
            ("inspector_contract_response", step_id),
            true,
            true,
            "",
        );

        field_label(ui, "错误码 errors");

        let mut to_remove = Vec::new();
        for (index, error) in contract.errors.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                let code = styled_text_edit(&mut error.code, false, 1, true)
                    .id_salt(("inspector_contract_error_code", step_id, index))
                    .desired_width(58.0)
                    .hint_text("code");
                changed |= ui.add(code).changed();

                let desc_width = (ui.available_width() - 52.0).max(40.0);
                let desc = styled_text_edit(&mut error.desc, false, 1, true)
                    .id_salt(("inspector_contract_error_desc", step_id, index))
                    .desired_width(desc_width)
                    .hint_text("desc");
                changed |= ui.add(desc).changed();

                let delete =
                    egui::Button::new(RichText::new("删除").size(11.0).color(theme::muted()))
                        .small()
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE);
                if ui.add(delete).clicked() {
                    to_remove.push(index);
                }
            });
        }

        for index in to_remove.into_iter().rev() {
            contract.errors.remove(index);
            changed = true;
        }

        ui.horizontal(|ui| {
            let add = egui::Button::new(
                RichText::new("+ 添加错误码")
                    .size(11.5)
                    .color(theme::primary()),
            )
            .small()
            .fill(theme::surface_2())
            .stroke(Stroke::new(1.0, theme::border()));
            if ui.add(add).clicked() {
                contract.errors.push(ContractError {
                    code: String::new(),
                    desc: String::new(),
                });
                changed = true;
            }
        });
    });

    changed
}

fn ambiguity_block(
    ui: &mut egui::Ui,
    target_id: &str,
    ambiguity: &str,
    resolution: &mut Option<String>,
    insp: &mut InspectorState,
) {
    let is_resolved = resolution.is_some();
    let (frame_fill, frame_stroke, title_color, status_color) = if is_resolved {
        (
            theme::ambiguity_resolved_fill(),
            theme::success(),
            theme::muted(),
            theme::success(),
        )
    } else {
        (
            theme::ambiguity_open_fill(),
            theme::danger(),
            theme::danger(),
            theme::muted(),
        )
    };

    egui::Frame::new()
        .fill(frame_fill)
        .stroke(Stroke::new(1.0, frame_stroke))
        .inner_margin(egui::Margin::same(10))
        .corner_radius(egui::CornerRadius::same(8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;

            ui.label(
                RichText::new("歧义 · Agent 提问")
                    .strong()
                    .color(title_color)
                    .size(12.0),
            );
            ui.add(egui::Label::new(RichText::new(ambiguity).color(theme::text()).size(12.5)).wrap());

            let resolved = resolution.clone();
            if let Some(resolved_text) = resolved {
                ui.add(
                    egui::Label::new(RichText::new(resolved_text).color(theme::text()).size(12.5))
                        .wrap(),
                );
                ui.label(
                    RichText::new("已消解")
                        .strong()
                        .color(status_color)
                        .size(11.5),
                );
            } else {
                ui.add_space(2.0);
                field_label(ui, "你的决策 resolution");
                ui.add(
                    styled_text_edit(&mut insp.resolution_draft, true, 4, false)
                        .id_salt(("inspector_resolution_draft", target_id))
                        .hint_text("填写决策，确认后消除红色警告…"),
                );

                let can_confirm = !insp.resolution_draft.trim().is_empty();
                let button = egui::Button::new(
                    RichText::new("确认决策")
                        .strong()
                        .color(theme::on_primary()),
                )
                .fill(theme::primary())
                .stroke(Stroke::NONE)
                .corner_radius(egui::CornerRadius::same(6))
                .min_size(egui::vec2(ui.available_width(), 32.0));

                if ui.add_enabled(can_confirm, button).clicked() {
                    *resolution = Some(insp.resolution_draft.trim().to_string());
                }
            }
        });
}

fn field(ui: &mut egui::Ui, label: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        field_label(ui, label);
        add_contents(ui);
    });
}

fn field_label(ui: &mut egui::Ui, label: &str) {
    ui.label(RichText::new(label).size(12.0).color(theme::muted()));
}

fn input_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::bg())
        .stroke(Stroke::new(1.0, theme::border()))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, 6))
}

fn styled_text_edit<'a>(
    text: &'a mut dyn egui::TextBuffer,
    multiline: bool,
    rows: usize,
    monospace: bool,
) -> egui::TextEdit<'a> {
    let edit = if multiline {
        egui::TextEdit::multiline(text).desired_rows(rows)
    } else {
        egui::TextEdit::singleline(text)
    }
    .desired_width(f32::INFINITY)
    .text_color(theme::text())
    .frame(input_frame());

    if monospace {
        edit.font(FontId::monospace(12.0))
    } else {
        edit.font(FontId::proportional(13.0))
    }
}

fn optional_text_edit(
    ui: &mut egui::Ui,
    value: &mut Option<String>,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    multiline: bool,
    monospace: bool,
    hint: &'static str,
) -> bool {
    let buffer = value.get_or_insert_with(String::new);
    let edit = styled_text_edit(buffer, multiline, 4, monospace)
        .id_salt(id_salt)
        .hint_text(hint);
    let changed = ui.add(edit).changed();

    if value.as_deref().is_some_and(|text| text.trim().is_empty()) {
        *value = None;
    }

    changed
}

fn node_kind_label(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Goal => "Goal",
        NodeKind::Logic => "Logic",
        NodeKind::Decision => "Decision",
        NodeKind::Impact => "Impact",
        NodeKind::Task => "Task",
        NodeKind::Constraint => "Constraint",
    }
}

fn task_status_label(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Pending => "Pending",
        TaskStatus::Running => "Running",
        TaskStatus::Done => "Done",
        TaskStatus::Failed => "Failed",
    }
}

fn step_mode_label(mode: StepMode) -> &'static str {
    match mode {
        StepMode::Sync => "Sync",
        StepMode::Async => "Async",
    }
}
