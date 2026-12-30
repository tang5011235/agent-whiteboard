use canvas_ir::{FlowEdge, FlowNode, NodeKind, TaskStatus};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Painter, PointerButton, Pos2, Rect,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};

use crate::{theme, viewport::Viewport};

const GRID_SPACING: f32 = 24.0;
const GRID_DOT_RADIUS: f32 = 1.0;

const NODE_WIDTH: f32 = 220.0;
const NODE_HEIGHT: f32 = 64.0;
const DECISION_WIDTH: f32 = 170.0;
const DECISION_HEIGHT: f32 = 86.0;

const DANGLING_STUB_LENGTH: f32 = 110.0;
const DANGLING_END_BAR_HALF: f32 = 9.0;

const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 3.0;
const ZOOM_STEP: f32 = 1.15;
const FIT_MARGIN: f32 = 40.0;

const ANCHOR_RADIUS: f32 = 5.0;
const ANCHOR_HIT_RADIUS: f32 = 9.0;

const NODE_MENU: [(NodeKind, &str); 6] = [
    (NodeKind::Goal, "Goal · 目标"),
    (NodeKind::Logic, "Logic · 逻辑"),
    (NodeKind::Decision, "Decision · 决策"),
    (NodeKind::Impact, "Impact · 影响面"),
    (NodeKind::Task, "Task · 任务"),
    (NodeKind::Constraint, "Constraint · 约束"),
];

fn drag_state_id() -> Id {
    Id::unique("aw_flowchart_drag")
}

fn context_anchor_id() -> Id {
    Id::unique("aw_flowchart_ctx_anchor")
}

fn inline_edit_id() -> Id {
    Id::unique("aw_flowchart_inline_edit")
}

fn inline_editor_text_id() -> Id {
    Id::unique("aw_flowchart_inline_edit_text")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnchorSide {
    Top,
    Right,
    Bottom,
    Left,
}

const ANCHOR_SIDES: [AnchorSide; 4] = [
    AnchorSide::Top,
    AnchorSide::Right,
    AnchorSide::Bottom,
    AnchorSide::Left,
];

impl AnchorSide {
    fn screen_pos(self, rect: Rect) -> Pos2 {
        match self {
            AnchorSide::Top => Pos2::new(rect.center().x, rect.min.y),
            AnchorSide::Right => Pos2::new(rect.max.x, rect.center().y),
            AnchorSide::Bottom => Pos2::new(rect.center().x, rect.max.y),
            AnchorSide::Left => Pos2::new(rect.min.x, rect.center().y),
        }
    }
}

#[derive(Clone)]
enum DragState {
    Pan,
    Node {
        id: String,
        grab_offset: Vec2,
    },
    Edge {
        from_id: String,
        anchor_side: AnchorSide,
    },
    BoxSelect {
        start: Pos2,
    },
}

#[derive(Clone)]
struct ContextAnchor {
    world: Pos2,
    node_id: Option<String>,
}

#[derive(Clone)]
struct InlineEdit {
    node_id: String,
    buffer: String,
    needs_focus: bool,
}

pub fn show(
    ui: &mut Ui,
    state: &mut canvas_ir::CanvasState,
    viewport: &mut crate::viewport::Viewport,
) {
    let rect = ui.available_rect_before_wrap();
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    viewport.set_origin(rect.min);

    let drag_id = drag_state_id();
    let hud_rect = show_zoom_hud(ui, state, viewport, rect);

    let pointer_pos = ui.input(|i| i.pointer.interact_pos());
    let hover_pos = ui.input(|i| i.pointer.hover_pos());

    if let Some(p) = hover_pos.filter(|p| pointer_on_canvas(ui, rect, hud_rect, *p)) {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y != 0.0 {
            let factor = (scroll_y * 0.0015).exp();
            let new_zoom = (viewport.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
            viewport.zoom_at(p, new_zoom);
        }
    }

    let middle_dragging = if resp.dragged_by(PointerButton::Middle) {
        let press_on_hud = ui
            .input(|i| i.pointer.press_origin())
            .is_some_and(|p| hud_rect.contains(p));
        if press_on_hud {
            false
        } else {
            viewport.pan_by(resp.drag_delta());
            true
        }
    } else {
        false
    };

    if resp.drag_started_by(PointerButton::Primary) {
        let press_origin = ui.input(|i| i.pointer.press_origin());
        let start_pos = press_origin.or(resp.interact_pointer_pos()).or(pointer_pos);
        match start_pos {
            Some(p) if !hud_rect.contains(p) => {
                let shift = ui.input(|i| i.modifiers.shift);
                let anchor_node_idx = hovered_node_for_anchors(state, viewport, p);
                let drag = if let Some((from_id, anchor_side)) =
                    hit_test_anchor(state, viewport, p, anchor_node_idx)
                {
                    DragState::Edge {
                        from_id,
                        anchor_side,
                    }
                } else if let Some(idx) = hit_test_node(state, viewport, p) {
                    let (id, node_pos) = {
                        let node = &state.flowchart.nodes[idx];
                        (node.id.clone(), Pos2::new(node.pos[0], node.pos[1]))
                    };
                    select_only_node(state, &id);
                    DragState::Node {
                        id,
                        grab_offset: viewport.screen_to_world(p) - node_pos,
                    }
                } else if shift {
                    DragState::BoxSelect { start: p }
                } else {
                    DragState::Pan
                };
                ui.ctx().data_mut(|d| d.insert_temp(drag_id, drag));
            }
            _ => {
                ui.ctx().data_mut(|d| d.remove::<DragState>(drag_id));
            }
        }
    }

    let active_drag: Option<DragState> = ui.ctx().data_mut(|d| d.get_temp::<DragState>(drag_id));

    let mut panning = middle_dragging;
    if !middle_dragging && resp.dragged_by(PointerButton::Primary) {
        match &active_drag {
            Some(DragState::Pan) => {
                viewport.pan_by(resp.drag_delta());
                panning = true;
            }
            Some(DragState::Node { id, grab_offset }) => {
                if let Some(p) = pointer_pos {
                    let new_pos = viewport.screen_to_world(p) - *grab_offset;
                    if let Some(node) = state.flowchart.nodes.iter_mut().find(|n| n.id == *id) {
                        node.pos = [new_pos.x, new_pos.y];
                    }
                }
            }
            Some(DragState::Edge { .. }) | Some(DragState::BoxSelect { .. }) | None => {}
        }
    }

    if resp.drag_stopped() {
        if let Some(done_drag) = &active_drag {
            finish_drag(ui, state, viewport, done_drag, pointer_pos);
        }
        ui.ctx().data_mut(|d| d.remove::<DragState>(drag_id));
    }

    if resp.clicked_by(PointerButton::Primary) {
        let click_pos = resp.interact_pointer_pos().or(pointer_pos);
        if let Some(p) = click_pos.filter(|p| !hud_rect.contains(*p)) {
            let shift = ui.input(|i| i.modifiers.shift);
            if let Some(idx) = hit_test_node(state, viewport, p) {
                let id = state.flowchart.nodes[idx].id.clone();
                if shift {
                    toggle_node_selection(state, &id);
                } else {
                    select_only_node(state, &id);
                }
            } else {
                state.clear_selection();
            }
        }
    }

    if resp.double_clicked_by(PointerButton::Primary) {
        let click_pos = resp.interact_pointer_pos().or(pointer_pos);
        if let Some(p) = click_pos.filter(|p| !hud_rect.contains(*p)) {
            if let Some(idx) = hit_test_node(state, viewport, p) {
                let (id, label) = {
                    let node = &state.flowchart.nodes[idx];
                    (node.id.clone(), node.label.clone())
                };
                start_inline_edit(ui, state, &id, &label);
            }
        }
    }

    if resp.secondary_clicked() {
        let click_pos = resp.interact_pointer_pos().or(pointer_pos);
        match click_pos.filter(|p| !hud_rect.contains(*p)) {
            Some(p) => {
                let world = viewport.screen_to_world(p);
                let node_id = hit_test_node(state, viewport, p)
                    .map(|idx| state.flowchart.nodes[idx].id.clone());
                ui.ctx().data_mut(|d| {
                    d.insert_temp(context_anchor_id(), ContextAnchor { world, node_id });
                });
            }
            None => {
                ui.ctx()
                    .data_mut(|d| d.remove::<ContextAnchor>(context_anchor_id()));
            }
        }
    }

    let context_anchor: Option<ContextAnchor> = ui
        .ctx()
        .data_mut(|d| d.get_temp::<ContextAnchor>(context_anchor_id()));
    let _ = resp.context_menu(|ui| {
        let Some(anchor) = context_anchor.as_ref() else {
            ui.close();
            return;
        };
        if let Some(node_id) = anchor.node_id.as_deref() {
            if state.flowchart.nodes.iter().any(|n| n.id == node_id) {
                if ui.button("删除节点").clicked() {
                    delete_node(state, node_id);
                    ui.close();
                }
                ui.separator();
            }
        }
        let mut insert_kind: Option<NodeKind> = None;
        let _ = ui.menu_button("新增节点", |ui| {
            for (kind, label) in NODE_MENU {
                if ui.button(label).clicked() {
                    insert_kind = Some(kind);
                    ui.close();
                }
            }
        });
        if let Some(kind) = insert_kind {
            insert_node(state, kind, anchor.world);
            ui.close();
        }
        if anchor.node_id.is_none() && ui.button("适配居中").clicked() {
            fit_view(viewport, state, rect);
            ui.close();
        }
    });

    let pointer_down = ui.input(|i| i.pointer.any_down());
    let dragging_active = active_drag.is_some() && pointer_down;
    if panning
        || dragging_active
        || resp.dragged_by(PointerButton::Primary)
        || resp.dragged_by(PointerButton::Middle)
    {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() {
        let pointer = hover_pos.filter(|p| pointer_on_canvas(ui, rect, hud_rect, *p));
        let over_anchor = pointer.is_some_and(|p| {
            let hovered = hovered_node_for_anchors(state, viewport, p);
            hit_test_anchor(state, viewport, p, hovered).is_some()
        });
        let over_node = pointer.is_some_and(|p| hit_test_node(state, viewport, p).is_some());
        ui.ctx().set_cursor_icon(if over_anchor {
            CursorIcon::Crosshair
        } else if over_node {
            CursorIcon::Grab
        } else {
            CursorIcon::Default
        });
    }

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 0.0, theme::bg());
    paint_dot_grid(&painter, rect, viewport);

    paint_edges(&painter, state, viewport);
    for node in &state.flowchart.nodes {
        let selected = state
            .selection
            .nodes
            .iter()
            .any(|selected_id| selected_id == &node.id);
        paint_node(&painter, node, viewport, selected);
    }

    let hovered_node = hover_pos
        .filter(|p| pointer_on_canvas(ui, rect, hud_rect, *p))
        .and_then(|p| hovered_node_for_anchors(state, viewport, p));
    paint_anchors(&painter, state, viewport, hovered_node);

    if let Some(drag) = &active_drag {
        if resp.dragged_by(PointerButton::Primary) {
            match drag {
                DragState::Edge {
                    from_id,
                    anchor_side,
                } => {
                    if let (Some(node), Some(cursor)) = (
                        state.flowchart.nodes.iter().find(|n| n.id == *from_id),
                        pointer_pos,
                    ) {
                        let start = anchor_side.screen_pos(node_screen_rect(node, viewport));
                        paint_drag_edge(&painter, start, cursor, viewport.zoom);
                    }
                }
                DragState::BoxSelect { start } => {
                    if let Some(cursor) = pointer_pos {
                        paint_marquee(&painter, *start, cursor);
                    }
                }
                DragState::Pan | DragState::Node { .. } => {}
            }
        }
    }

    paint_canvas_hint(&painter, rect);
    show_inline_editor(ui, state, viewport);
}

fn show_zoom_hud(
    ui: &mut Ui,
    state: &canvas_ir::CanvasState,
    viewport: &mut Viewport,
    canvas_rect: Rect,
) -> Rect {
    let mut zoom_target: Option<f32> = None;
    let mut fit_requested = false;
    let zoom = viewport.zoom;
    let percent = format!("{:.0}%", zoom * 100.0);

    let area = egui::Area::new(Id::unique("aw_flow_zoom_hud"))
        .order(egui::Order::Middle)
        .constrain(false)
        .fade_in(false)
        .default_size(Vec2::new(200.0, 32.0))
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(Pos2::new(
            canvas_rect.min.x + 10.0,
            canvas_rect.max.y - 10.0,
        ))
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(theme::surface())
                .stroke(Stroke::new(1.0, theme::border()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(6, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("-").size(13.0))
                                    .min_size(Vec2::new(24.0, 22.0)),
                            )
                            .clicked()
                        {
                            zoom_target = Some((zoom / ZOOM_STEP).clamp(MIN_ZOOM, MAX_ZOOM));
                        }
                        ui.add_sized(
                            Vec2::new(42.0, 22.0),
                            egui::Label::new(
                                egui::RichText::new(&percent)
                                    .size(12.0)
                                    .color(theme::text()),
                            ),
                        );
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("+").size(13.0))
                                    .min_size(Vec2::new(24.0, 22.0)),
                            )
                            .clicked()
                        {
                            zoom_target = Some((zoom * ZOOM_STEP).clamp(MIN_ZOOM, MAX_ZOOM));
                        }
                        ui.add_space(2.0);
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("适配居中").size(12.0))
                                    .min_size(Vec2::new(0.0, 22.0)),
                            )
                            .clicked()
                        {
                            fit_requested = true;
                        }
                    });
                });
        });

    let hud_rect = area.response.rect;
    if fit_requested {
        fit_view(viewport, state, canvas_rect);
    } else if let Some(target) = zoom_target {
        viewport.zoom_at(canvas_rect.center(), target);
    }
    hud_rect.expand(2.0)
}

fn fit_view(viewport: &mut Viewport, state: &canvas_ir::CanvasState, canvas_rect: Rect) {
    if state.flowchart.nodes.is_empty() {
        viewport.zoom = 1.0;
        viewport.pan = Vec2::ZERO;
        return;
    }

    let mut min = Pos2::new(f32::INFINITY, f32::INFINITY);
    let mut max = Pos2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
    for node in &state.flowchart.nodes {
        let world = node_world_rect(node);
        min = min.min(world.min);
        max = max.max(world.max);
    }
    let margin = Vec2::splat(FIT_MARGIN);
    let min = min - margin;
    let max = max + margin;
    let bbox_w = (max.x - min.x).max(1.0);
    let bbox_h = (max.y - min.y).max(1.0);
    let zoom = ((canvas_rect.width() - 120.0) / bbox_w)
        .min((canvas_rect.height() - 120.0) / bbox_h)
        .clamp(MIN_ZOOM, 1.5);
    let world_center = Pos2::new((min.x + max.x) * 0.5, (min.y + max.y) * 0.5);
    viewport.zoom = zoom;
    viewport.pan = Vec2::new(
        canvas_rect.center().x - viewport.origin.x - world_center.x * zoom,
        canvas_rect.center().y - viewport.origin.y - world_center.y * zoom,
    );
}

fn pointer_on_canvas(ui: &Ui, canvas_rect: Rect, hud_rect: Rect, pointer: Pos2) -> bool {
    canvas_rect.contains(pointer)
        && !hud_rect.contains(pointer)
        && ui
            .ctx()
            .layer_id_at(pointer)
            .is_none_or(|layer| layer == egui::LayerId::background())
}

fn finish_drag(
    ui: &Ui,
    state: &mut canvas_ir::CanvasState,
    viewport: &Viewport,
    drag: &DragState,
    pointer_pos: Option<Pos2>,
) {
    let release_pos = ui
        .input(|i| i.pointer.latest_pos())
        .or(pointer_pos)
        .or(ui.input(|i| i.pointer.interact_pos()));
    match drag {
        DragState::Edge { from_id, .. } => {
            let Some(p) = release_pos else {
                return;
            };
            let Some(idx) = hit_test_node(state, viewport, p) else {
                return;
            };
            let target_id = state.flowchart.nodes[idx].id.clone();
            if target_id == *from_id {
                return;
            }
            let edge_id = next_edge_id(state);
            state.flowchart.edges.push(FlowEdge {
                id: edge_id.clone(),
                from: from_id.clone(),
                to: target_id,
                label: String::new(),
                is_error_path: false,
                is_dangling: false,
            });
            state.selection.edges = vec![edge_id];
            state.selection.nodes.clear();
            state.selection.steps.clear();
        }
        DragState::BoxSelect { start } => {
            let Some(end) = release_pos else {
                return;
            };
            let marquee = Rect::from_two_pos(*start, end);
            let world_rect = Rect::from_min_max(
                viewport.screen_to_world(marquee.min),
                viewport.screen_to_world(marquee.max),
            );
            let matched: Vec<String> = state
                .flowchart
                .nodes
                .iter()
                .filter(|node| node_world_rect(node).intersects(world_rect))
                .map(|node| node.id.clone())
                .collect();
            state.selection.nodes = matched;
            state.selection.edges.clear();
            state.selection.steps.clear();
        }
        DragState::Pan | DragState::Node { .. } => {}
    }
}

fn select_only_node(state: &mut canvas_ir::CanvasState, node_id: &str) {
    state.selection.nodes = vec![node_id.to_owned()];
    state.selection.edges.clear();
    state.selection.steps.clear();
}

fn toggle_node_selection(state: &mut canvas_ir::CanvasState, node_id: &str) {
    if let Some(pos) = state
        .selection
        .nodes
        .iter()
        .position(|selected| selected == node_id)
    {
        state.selection.nodes.remove(pos);
    } else {
        state.selection.nodes.push(node_id.to_owned());
    }
    state.selection.steps.clear();
}

fn delete_node(state: &mut canvas_ir::CanvasState, node_id: &str) {
    state.flowchart.nodes.retain(|node| node.id != node_id);
    state
        .flowchart
        .edges
        .retain(|edge| edge.from != node_id && edge.to != node_id);
    state.selection.nodes.retain(|id| id != node_id);
    let remaining_edge_ids: Vec<String> = state
        .flowchart
        .edges
        .iter()
        .map(|edge| edge.id.clone())
        .collect();
    state
        .selection
        .edges
        .retain(|id| remaining_edge_ids.contains(id));
}

fn insert_node(state: &mut canvas_ir::CanvasState, kind: NodeKind, world: Pos2) -> String {
    let id = next_node_id(state);
    let label = match kind {
        NodeKind::Goal => "新目标",
        NodeKind::Logic => "新逻辑",
        NodeKind::Decision => "新决策？",
        NodeKind::Impact => "新影响面",
        NodeKind::Task => "新任务",
        NodeKind::Constraint => "新约束",
    };
    state.flowchart.nodes.push(FlowNode {
        id: id.clone(),
        kind,
        label: label.to_owned(),
        pos: [world.x, world.y],
        code_ref: None,
        ambiguity: None,
        resolution: None,
        status: (kind == NodeKind::Task).then_some(TaskStatus::Pending),
    });
    state.selection.nodes = vec![id.clone()];
    state.selection.edges.clear();
    state.selection.steps.clear();
    id
}

fn next_node_id(state: &canvas_ir::CanvasState) -> String {
    let mut n = 1usize;
    loop {
        let id = format!("n_{n}");
        if !state.flowchart.nodes.iter().any(|node| node.id == id) {
            return id;
        }
        n += 1;
    }
}

fn next_edge_id(state: &canvas_ir::CanvasState) -> String {
    let mut n = 1usize;
    loop {
        let id = format!("e_{n}");
        if !state.flowchart.edges.iter().any(|edge| edge.id == id) {
            return id;
        }
        n += 1;
    }
}

fn start_inline_edit(ui: &Ui, state: &mut canvas_ir::CanvasState, node_id: &str, label: &str) {
    let edit_id = inline_edit_id();
    let existing: Option<InlineEdit> = ui.ctx().data_mut(|d| d.get_temp(edit_id));
    if let Some(mut existing) = existing {
        if existing.node_id == node_id {
            existing.needs_focus = true;
            ui.ctx().data_mut(|d| d.insert_temp(edit_id, existing));
            return;
        }
        if let Some(node) = state
            .flowchart
            .nodes
            .iter_mut()
            .find(|node| node.id == existing.node_id)
        {
            node.label = existing.buffer;
        }
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            edit_id,
            InlineEdit {
                node_id: node_id.to_owned(),
                buffer: label.to_owned(),
                needs_focus: true,
            },
        )
    });
}

fn show_inline_editor(ui: &mut Ui, state: &mut canvas_ir::CanvasState, viewport: &Viewport) {
    let edit_id = inline_edit_id();
    let Some(mut edit) = ui.ctx().data_mut(|d| d.get_temp::<InlineEdit>(edit_id)) else {
        return;
    };

    let node_rect = state
        .flowchart
        .nodes
        .iter()
        .find(|node| node.id == edit.node_id)
        .map(|node| node_screen_rect(node, viewport));
    let Some(node_rect) = node_rect else {
        ui.ctx().data_mut(|d| d.remove::<InlineEdit>(edit_id));
        return;
    };

    let editor_width = node_rect.width().max(160.0);
    let text_id = inline_editor_text_id();
    let mut commit = false;
    let mut cancel = false;

    egui::Area::new(Id::unique("aw_flowchart_inline_editor"))
        .order(egui::Order::Middle)
        .constrain(false)
        .fade_in(false)
        .default_size(Vec2::new(editor_width, 34.0))
        .fixed_pos(node_rect.min)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(theme::surface())
                .stroke(Stroke::new(1.0, theme::border()))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ui.set_width((editor_width - 8.0).max(80.0));
                    let text_resp = ui.add(
                        egui::TextEdit::singleline(&mut edit.buffer)
                            .id(text_id)
                            .desired_width(f32::INFINITY)
                            .font(FontId::proportional(14.0)),
                    );
                    if edit.needs_focus {
                        text_resp.request_focus();
                        edit.needs_focus = false;
                    }
                    let escape = ui.input(|i| i.key_pressed(Key::Escape));
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    if escape && (text_resp.has_focus() || text_resp.lost_focus()) {
                        cancel = true;
                    } else if (text_resp.has_focus() && enter) || text_resp.lost_focus() {
                        commit = true;
                    }
                });
        });

    if commit {
        ui.ctx().data_mut(|d| d.remove::<InlineEdit>(edit_id));
        if let Some(node) = state
            .flowchart
            .nodes
            .iter_mut()
            .find(|node| node.id == edit.node_id)
        {
            node.label = edit.buffer;
        }
    } else if cancel {
        ui.ctx().data_mut(|d| d.remove::<InlineEdit>(edit_id));
    } else {
        ui.ctx().data_mut(|d| d.insert_temp(edit_id, edit));
    }
}

fn hit_test_node(
    state: &canvas_ir::CanvasState,
    viewport: &Viewport,
    pointer: Pos2,
) -> Option<usize> {
    state
        .flowchart
        .nodes
        .iter()
        .enumerate()
        .rev()
        .find_map(|(idx, node)| {
            node_screen_rect(node, viewport)
                .contains(pointer)
                .then_some(idx)
        })
}

fn hovered_node_for_anchors(
    state: &canvas_ir::CanvasState,
    viewport: &Viewport,
    pointer: Pos2,
) -> Option<usize> {
    if let Some(idx) = hit_test_node(state, viewport, pointer) {
        return Some(idx);
    }
    state
        .flowchart
        .nodes
        .iter()
        .enumerate()
        .rev()
        .find_map(|(idx, node)| {
            let rect = node_screen_rect(node, viewport);
            ANCHOR_SIDES
                .iter()
                .any(|side| (side.screen_pos(rect) - pointer).length() <= ANCHOR_HIT_RADIUS)
                .then_some(idx)
        })
}

fn hit_test_anchor(
    state: &canvas_ir::CanvasState,
    viewport: &Viewport,
    pointer: Pos2,
    hovered_node: Option<usize>,
) -> Option<(String, AnchorSide)> {
    for (idx, node) in state.flowchart.nodes.iter().enumerate().rev() {
        let selected = state
            .selection
            .nodes
            .iter()
            .any(|selected_id| selected_id == &node.id);
        if !selected && Some(idx) != hovered_node {
            continue;
        }
        let rect = node_screen_rect(node, viewport);
        for side in ANCHOR_SIDES {
            if (side.screen_pos(rect) - pointer).length() <= ANCHOR_HIT_RADIUS {
                return Some((node.id.clone(), side));
            }
        }
    }
    None
}

fn node_size(kind: NodeKind) -> Vec2 {
    match kind {
        NodeKind::Decision => Vec2::new(DECISION_WIDTH, DECISION_HEIGHT),
        _ => Vec2::new(NODE_WIDTH, NODE_HEIGHT),
    }
}

fn node_screen_rect(node: &FlowNode, viewport: &Viewport) -> Rect {
    let size = node_size(node.kind);
    let min = viewport.world_to_screen(Pos2::new(node.pos[0], node.pos[1]));
    let max = viewport.world_to_screen(Pos2::new(node.pos[0] + size.x, node.pos[1] + size.y));
    Rect::from_min_max(min, max)
}

fn node_world_rect(node: &FlowNode) -> Rect {
    Rect::from_min_size(Pos2::new(node.pos[0], node.pos[1]), node_size(node.kind))
}

fn paint_dot_grid(painter: &Painter, canvas_rect: Rect, viewport: &Viewport) {
    let spacing_screen = GRID_SPACING * viewport.zoom;
    if spacing_screen < 4.0 {
        return;
    }

    let min_world = viewport.screen_to_world(canvas_rect.min);
    let max_world = viewport.screen_to_world(canvas_rect.max);
    let start_x = (min_world.x / GRID_SPACING).floor() * GRID_SPACING;
    let start_y = (min_world.y / GRID_SPACING).floor() * GRID_SPACING;
    let cols = ((max_world.x - start_x) / GRID_SPACING).ceil() as i32 + 1;
    let rows = ((max_world.y - start_y) / GRID_SPACING).ceil() as i32 + 1;
    if !(1..=512).contains(&cols) || !(1..=512).contains(&rows) {
        return;
    }

    let radius = GRID_DOT_RADIUS * viewport.zoom;
    for row in 0..rows {
        let world_y = start_y + row as f32 * GRID_SPACING;
        for col in 0..cols {
            let world_x = start_x + col as f32 * GRID_SPACING;
            let screen = viewport.world_to_screen(Pos2::new(world_x, world_y));
            painter.circle_filled(screen, radius, theme::grid_dot());
        }
    }
}

fn paint_edges(painter: &Painter, state: &canvas_ir::CanvasState, viewport: &Viewport) {
    for edge in &state.flowchart.edges {
        let Some(source) = state
            .flowchart
            .nodes
            .iter()
            .find(|node| node.id == edge.from)
        else {
            continue;
        };
        let source_rect = node_screen_rect(source, viewport);
        let selected = state
            .selection
            .edges
            .iter()
            .any(|selected_id| selected_id == &edge.id);

        let target = if edge.is_dangling {
            None
        } else {
            state.flowchart.nodes.iter().find(|node| node.id == edge.to)
        };

        match target {
            Some(target_node) => {
                let target_rect = node_screen_rect(target_node, viewport);
                paint_solid_edge(
                    painter,
                    source_rect,
                    target_rect,
                    edge,
                    selected,
                    viewport.zoom,
                );
            }
            None => paint_dangling_edge(painter, source_rect, edge, viewport, selected),
        }
    }
}

fn paint_solid_edge(
    painter: &Painter,
    source: Rect,
    target: Rect,
    edge: &FlowEdge,
    selected: bool,
    zoom: f32,
) {
    let (color, width) = if selected {
        (theme::primary(), 2.0)
    } else if edge.is_error_path {
        (theme::danger(), 2.0)
    } else {
        (theme::edge(), 1.5)
    };
    let stroke = Stroke::new(width, color);

    let source_center = source.center();
    let target_center = target.center();
    let direction = target_center - source_center;
    if direction.length_sq() < 1e-4 {
        return;
    }

    let start = rect_exit_point(source, source_center, direction);
    let end = rect_exit_point(target, target_center, -direction);
    let dir_norm = direction.normalized();

    painter.line_segment([start, end], stroke);
    paint_arrowhead(painter, end, dir_norm, color, zoom);

    if !edge.label.is_empty() {
        let midpoint = start + (end - start) * 0.5;
        paint_edge_label(painter, midpoint, &edge.label, color, zoom);
    }
}

fn rect_exit_point(rect: Rect, origin: Pos2, direction: Vec2) -> Pos2 {
    let eps = 1e-6;
    let tx = if direction.x > eps {
        (rect.max.x - origin.x) / direction.x
    } else if direction.x < -eps {
        (rect.min.x - origin.x) / direction.x
    } else {
        f32::INFINITY
    };
    let ty = if direction.y > eps {
        (rect.max.y - origin.y) / direction.y
    } else if direction.y < -eps {
        (rect.min.y - origin.y) / direction.y
    } else {
        f32::INFINITY
    };
    let t = tx.min(ty);
    if t.is_finite() && t >= 0.0 {
        origin + direction * t
    } else {
        origin
    }
}

fn paint_arrowhead(painter: &Painter, tip: Pos2, dir_norm: Vec2, color: Color32, zoom: f32) {
    let base = tip - dir_norm * (8.5 * zoom).max(3.0);
    let perp = Vec2::new(-dir_norm.y, dir_norm.x) * (4.0 * zoom).max(1.5);
    painter.add(Shape::convex_polygon(
        vec![tip, base + perp, base - perp],
        color,
        Stroke::NONE,
    ));
}

fn paint_edge_label(painter: &Painter, center: Pos2, label: &str, color: Color32, zoom: f32) {
    let font_id = FontId::proportional((12.0 * zoom).max(7.0));
    let galley = painter.layout_no_wrap(label.to_owned(), font_id, color);
    let size = galley.size();
    let background = Rect::from_center_size(center, size + Vec2::new(8.0, 4.0) * zoom);
    painter.rect_filled(background, (3.0 * zoom).max(1.0), theme::bg());
    painter.galley(center - size * 0.5, galley, color);
}

fn paint_dangling_edge(
    painter: &Painter,
    source: Rect,
    edge: &FlowEdge,
    viewport: &Viewport,
    selected: bool,
) {
    let zoom = viewport.zoom;
    let color = if selected {
        theme::primary()
    } else {
        theme::danger()
    };
    let stroke = Stroke::new(2.0, color);
    let start = Pos2::new(source.max.x, source.center().y);
    let end = Pos2::new(start.x + DANGLING_STUB_LENGTH * zoom, start.y);

    let dash_length = (6.0 * zoom).max(2.0);
    let gap_length = (4.0 * zoom).max(1.5);
    for shape in Shape::dashed_line(&[start, end], stroke, dash_length, gap_length) {
        painter.add(shape);
    }

    let bar_half = DANGLING_END_BAR_HALF * zoom;
    painter.line_segment(
        [
            Pos2::new(end.x, end.y - bar_half),
            Pos2::new(end.x, end.y + bar_half),
        ],
        stroke,
    );

    if !edge.label.is_empty() {
        let font_id = FontId::proportional((12.0 * zoom).max(7.0));
        let galley = painter.layout_no_wrap(edge.label.clone(), font_id, color);
        let size = galley.size();
        let text_pos = Pos2::new(start.x, start.y - size.y - 8.0 * zoom);
        let background = Rect::from_min_size(
            text_pos - Vec2::new(3.0, 2.0) * zoom,
            size + Vec2::new(6.0, 4.0) * zoom,
        );
        painter.rect_filled(background, (3.0 * zoom).max(1.0), theme::bg());
        painter.galley(text_pos, galley, color);
    }

    let badge_text = "待确认";
    let badge_font = FontId::proportional((10.0 * zoom).max(6.0));
    let badge_size = badge_size(painter, badge_text, &badge_font, zoom);
    let badge_rect = Rect::from_min_size(
        Pos2::new(end.x + 10.0 * zoom, end.y - badge_size.y * 0.5),
        badge_size,
    );
    paint_badge(
        painter,
        badge_rect,
        badge_text,
        theme::danger(),
        theme::badge_text(),
        &badge_font,
    );
}

fn paint_node(painter: &Painter, node: &FlowNode, viewport: &Viewport, selected: bool) {
    let zoom = viewport.zoom;
    let rect = node_screen_rect(node, viewport);
    let unresolved = node.has_unresolved_ambiguity();
    let resolved = node.is_resolved();

    let (base_fill, base_stroke, base_radius) = match node.kind {
        NodeKind::Goal => (theme::node_goal_fill(), theme::node_goal_stroke(), 9.0),
        NodeKind::Logic | NodeKind::Task => (theme::surface(), theme::border(), 9.0),
        NodeKind::Decision => (theme::surface(), theme::border(), 9.0),
        NodeKind::Impact => (theme::surface_2(), theme::border(), 9.0),
        NodeKind::Constraint => (
            theme::node_constraint_fill(),
            theme::node_constraint_stroke(),
            6.0,
        ),
    };

    let mut fill = base_fill;
    let mut stroke_color = base_stroke;
    let mut stroke_width = 1.0;
    if unresolved {
        fill = theme::node_unresolved_fill();
        stroke_color = theme::danger();
        stroke_width = 2.0;
    }
    if selected && !unresolved {
        fill = mix_color(fill, theme::node_selected_fill(), 0.55);
        stroke_color = theme::primary();
        stroke_width = 2.0;
    }

    let corner_radius = scaled_radius(base_radius, zoom);

    if selected && unresolved {
        painter.rect(
            rect.expand(4.0 * zoom),
            CornerRadius::same(scaled_radius(base_radius + 3.0, zoom)),
            Color32::TRANSPARENT,
            Stroke::new(1.5, theme::primary()),
            StrokeKind::Outside,
        );
    }

    let stroke = Stroke::new(stroke_width, stroke_color);
    if node.kind == NodeKind::Decision {
        let center = rect.center();
        painter.add(Shape::convex_polygon(
            vec![
                Pos2::new(center.x, rect.min.y),
                Pos2::new(rect.max.x, center.y),
                Pos2::new(center.x, rect.max.y),
                Pos2::new(rect.min.x, center.y),
            ],
            fill,
            stroke,
        ));
    } else {
        painter.rect(
            rect,
            CornerRadius::same(corner_radius),
            fill,
            stroke,
            StrokeKind::Inside,
        );
    }

    let content_painter = painter.with_clip_rect(rect.shrink(6.0 * zoom));

    if node.kind == NodeKind::Decision {
        let center = rect.center();
        content_painter.text(
            Pos2::new(center.x, center.y - 14.0 * zoom),
            Align2::CENTER_CENTER,
            "DECISION",
            FontId::proportional((10.0 * zoom).max(6.0)),
            theme::muted(),
        );

        let title_font = FontId::proportional((15.0 * zoom).max(7.0));
        let title = truncate_text(
            &content_painter,
            &node.label,
            &title_font,
            theme::text(),
            rect.width() - 30.0 * zoom,
        );
        content_painter.text(
            Pos2::new(center.x, center.y + 5.0 * zoom),
            Align2::CENTER_CENTER,
            title,
            title_font,
            theme::text(),
        );

        if let Some(code_ref) = &node.code_ref {
            let mono_font = FontId::monospace((11.0 * zoom).max(6.0));
            let code = truncate_text(
                &content_painter,
                code_ref,
                &mono_font,
                theme::muted(),
                rect.width() - 46.0 * zoom,
            );
            content_painter.text(
                Pos2::new(center.x, center.y + 23.0 * zoom),
                Align2::CENTER_CENTER,
                code,
                mono_font,
                theme::muted(),
            );
        }
    } else {
        let left = rect.min.x + 12.0 * zoom;
        let caption = match node.kind {
            NodeKind::Goal => "GOAL · 验收标准",
            NodeKind::Logic => "LOGIC",
            NodeKind::Decision => "DECISION",
            NodeKind::Impact => "IMPACT",
            NodeKind::Task => "TASK",
            NodeKind::Constraint => "CONSTRAINT · 强约束便签",
        };
        content_painter.text(
            Pos2::new(left, rect.min.y + 8.0 * zoom),
            Align2::LEFT_TOP,
            caption,
            FontId::proportional((10.0 * zoom).max(6.0)),
            theme::muted(),
        );

        let title_font = FontId::proportional((15.0 * zoom).max(7.0));
        let max_label_width = rect.width() - 24.0 * zoom;
        if node.kind == NodeKind::Constraint && node.code_ref.is_none() {
            let wrap_font = FontId::proportional((13.0 * zoom).max(6.5));
            let full_width = content_painter
                .layout_no_wrap(node.label.clone(), wrap_font.clone(), theme::text())
                .size()
                .x;
            let label = if full_width > max_label_width && node.label.contains('，') {
                node.label.replace('，', "，\n")
            } else {
                node.label.clone()
            };
            let galley = content_painter.layout(label, wrap_font, theme::text(), max_label_width);
            if galley.size().y <= rect.height() - 28.0 * zoom {
                content_painter.galley(
                    Pos2::new(left, rect.min.y + 22.0 * zoom),
                    galley,
                    theme::text(),
                );
            } else {
                let title = truncate_text(
                    &content_painter,
                    &node.label,
                    &title_font,
                    theme::text(),
                    max_label_width,
                );
                content_painter.text(
                    Pos2::new(left, rect.min.y + 24.0 * zoom),
                    Align2::LEFT_TOP,
                    title,
                    title_font,
                    theme::text(),
                );
            }
        } else {
            let title = truncate_text(
                &content_painter,
                &node.label,
                &title_font,
                theme::text(),
                max_label_width,
            );
            content_painter.text(
                Pos2::new(left, rect.min.y + 24.0 * zoom),
                Align2::LEFT_TOP,
                title,
                title_font,
                theme::text(),
            );
        }

        if let Some(code_ref) = &node.code_ref {
            let mono_font = FontId::monospace((11.0 * zoom).max(6.0));
            let code = truncate_text(
                &content_painter,
                code_ref,
                &mono_font,
                theme::muted(),
                rect.width() - 24.0 * zoom,
            );
            content_painter.text(
                Pos2::new(left, rect.min.y + 44.0 * zoom),
                Align2::LEFT_TOP,
                code,
                mono_font,
                theme::muted(),
            );
        }
    }

    if resolved {
        content_painter.text(
            Pos2::new(rect.max.x - 10.0 * zoom, rect.min.y + 8.0 * zoom),
            Align2::RIGHT_TOP,
            "已消解",
            FontId::proportional((10.0 * zoom).max(6.0)),
            theme::success(),
        );
    }

    if node.kind == NodeKind::Task {
        let status = node.status.unwrap_or(TaskStatus::Pending);
        let (text, color) = match status {
            TaskStatus::Running => ("Running", theme::warning()),
            TaskStatus::Done => ("Done", theme::success()),
            TaskStatus::Pending => ("Pending", theme::muted()),
            TaskStatus::Failed => ("Failed", theme::danger()),
        };
        paint_task_pill(painter, rect, text, color, zoom);
    }

    if unresolved {
        let badge_text = "待确认";
        let badge_font = FontId::proportional((10.0 * zoom).max(6.0));
        let badge_size = badge_size(painter, badge_text, &badge_font, zoom);
        let badge_rect = Rect::from_min_size(
            Pos2::new(
                rect.max.x - 4.0 * zoom - badge_size.x,
                rect.min.y - 8.0 * zoom,
            ),
            badge_size,
        );
        paint_badge(
            painter,
            badge_rect,
            badge_text,
            theme::danger(),
            theme::badge_text(),
            &badge_font,
        );
    }
}

fn paint_anchors(
    painter: &Painter,
    state: &canvas_ir::CanvasState,
    viewport: &Viewport,
    hovered_node: Option<usize>,
) {
    let stroke = Stroke::new(1.5, theme::primary());
    for (idx, node) in state.flowchart.nodes.iter().enumerate() {
        let selected = state
            .selection
            .nodes
            .iter()
            .any(|selected_id| selected_id == &node.id);
        if !selected && hovered_node != Some(idx) {
            continue;
        }
        let rect = node_screen_rect(node, viewport);
        for side in ANCHOR_SIDES {
            painter.circle(
                side.screen_pos(rect),
                ANCHOR_RADIUS,
                theme::surface(),
                stroke,
            );
        }
    }
}

fn paint_drag_edge(painter: &Painter, start: Pos2, end: Pos2, zoom: f32) {
    let stroke = Stroke::new(2.0, theme::primary());
    let dash_length = (6.0 * zoom).max(3.0);
    let gap_length = (4.0 * zoom).max(2.0);
    for shape in Shape::dashed_line(&[start, end], stroke, dash_length, gap_length) {
        painter.add(shape);
    }
}

fn paint_marquee(painter: &Painter, start: Pos2, end: Pos2) {
    let marquee = Rect::from_two_pos(start, end);
    let primary = theme::primary();
    let fill = Color32::from_rgba_unmultiplied(primary.r(), primary.g(), primary.b(), 36);
    painter.rect_filled(marquee, 0.0, fill);
    let stroke = Stroke::new(1.5, primary);
    for shape in Shape::dashed_line(
        &[
            marquee.left_top(),
            marquee.right_top(),
            marquee.right_bottom(),
            marquee.left_bottom(),
            marquee.left_top(),
        ],
        stroke,
        6.0,
        4.0,
    ) {
        painter.add(shape);
    }
}

fn paint_canvas_hint(painter: &Painter, canvas_rect: Rect) {
    painter.text(
        Pos2::new(canvas_rect.max.x - 12.0, canvas_rect.max.y - 10.0),
        Align2::RIGHT_BOTTOM,
        "拖拽节点 · 滚轮缩放 · Shift+拖拽框选 · 右键菜单 · 锚点拉线 · 双击编辑",
        FontId::proportional(11.0),
        theme::muted(),
    );
}

fn paint_task_pill(painter: &Painter, node_rect: Rect, text: &str, color: Color32, zoom: f32) {
    let font_id = FontId::proportional((10.0 * zoom).max(6.0));
    let text_width = painter
        .layout_no_wrap(text.to_owned(), font_id.clone(), color)
        .size()
        .x;
    let pill_height = 18.0 * zoom;
    let dot_radius = (2.0 * zoom).max(1.0);
    let pad_left = 7.0 * zoom;
    let dot_gap = 4.0 * zoom;
    let pad_right = 6.0 * zoom;
    let width = pad_left + dot_radius * 2.0 + dot_gap + text_width + pad_right;

    let pill_rect = Rect::from_min_size(
        Pos2::new(
            node_rect.max.x - 8.0 * zoom - width,
            node_rect.min.y + 6.0 * zoom,
        ),
        Vec2::new(width, pill_height),
    );
    let fill = mix_color(theme::surface(), color, 0.16);
    let stroke_color = mix_color(theme::surface(), color, 0.45);
    painter.rect(
        pill_rect,
        CornerRadius::same((pill_height * 0.5).round().clamp(1.0, 48.0) as u8),
        fill,
        Stroke::new(1.0, stroke_color),
        StrokeKind::Inside,
    );

    let dot_center = Pos2::new(
        pill_rect.min.x + pad_left + dot_radius,
        pill_rect.center().y,
    );
    painter.circle_filled(dot_center, dot_radius, color);
    painter.text(
        Pos2::new(dot_center.x + dot_radius + dot_gap, pill_rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font_id,
        color,
    );
}

fn badge_size(painter: &Painter, text: &str, font_id: &FontId, zoom: f32) -> Vec2 {
    let text_size = painter
        .layout_no_wrap(text.to_owned(), font_id.clone(), theme::text())
        .size();
    Vec2::new(
        text_size.x + 12.0 * zoom,
        (text_size.y + 5.0 * zoom).max(16.0 * zoom),
    )
}

fn paint_badge(
    painter: &Painter,
    rect: Rect,
    text: &str,
    fill: Color32,
    text_color: Color32,
    font_id: &FontId,
) {
    let radius = (rect.height() * 0.5).round().clamp(1.0, 255.0) as u8;
    painter.rect_filled(rect, CornerRadius::same(radius), fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font_id.clone(),
        text_color,
    );
}

fn scaled_radius(base: f32, zoom: f32) -> u8 {
    (base * zoom).round().clamp(2.0, 48.0) as u8
}

fn truncate_text(
    painter: &Painter,
    text: &str,
    font_id: &FontId,
    color: Color32,
    max_width: f32,
) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let full_width = painter
        .layout_no_wrap(text.to_owned(), font_id.clone(), color)
        .size()
        .x;
    if full_width <= max_width {
        return text.to_owned();
    }

    let ellipsis = "…";
    let ellipsis_width = painter
        .layout_no_wrap(ellipsis.to_owned(), font_id.clone(), color)
        .size()
        .x;

    let mut result = String::new();
    for ch in text.chars() {
        let mut candidate = result.clone();
        candidate.push(ch);
        let width = painter
            .layout_no_wrap(candidate.clone(), font_id.clone(), color)
            .size()
            .x;
        if width + ellipsis_width > max_width {
            break;
        }
        result = candidate;
    }
    result.push('…');
    result
}

fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}
