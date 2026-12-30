use std::collections::HashMap;

use canvas_ir::{
    Contract, GroupKind, Participant, ParticipantKind, SequenceStep, StepGroup, StepMode,
};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Id, PointerButton, Pos2, Rect, RichText,
    Shape, Stroke, StrokeKind, Vec2,
};

use crate::{theme, viewport::Viewport};

const COLUMN_X0: f32 = 120.0;
const COLUMN_SPACING: f32 = 190.0;
const HEADER_TOP: f32 = 24.0;
const HEADER_WIDTH: f32 = 150.0;
const HEADER_HEIGHT: f32 = 44.0;
const LIFELINE_TOP: f32 = 68.0;
const STEP_BASE_Y: f32 = 130.0;
const STEP_SPACING: f32 = 74.0;
const GRID_SPACING: f32 = 24.0;
const GRID_DOT_RADIUS: f32 = 1.0;
const CONTRACT_MAX_CHARS: usize = 46;
const STEP_DRAG_THRESHOLD: f32 = 5.0;
const HUD_MARGIN: f32 = 14.0;

#[derive(Clone, Debug)]
struct StepDrag {
    source_index: usize,
    step_id: String,
    press_origin: Pos2,
    started: bool,
    target_index: Option<usize>,
}

#[derive(Clone, Debug)]
enum DragState {
    Pan,
    Step(StepDrag),
}

fn drag_state_id() -> Id {
    Id::unique("aw_sequence_drag")
}

pub fn show(
    ui: &mut egui::Ui,
    state: &mut canvas_ir::CanvasState,
    viewport: &mut crate::viewport::Viewport,
) {
    let rect = ui.available_rect_before_wrap();
    let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());
    viewport.set_origin(rect.min);
    let painter = ui.painter_at(rect);
    let drag_id = drag_state_id();

    let last_step_y = state
        .sequence
        .steps
        .len()
        .checked_sub(1)
        .map(step_y)
        .unwrap_or(HEADER_TOP + HEADER_HEIGHT);
    let columns: HashMap<String, f32> = state
        .sequence
        .participants
        .iter()
        .enumerate()
        .map(|(index, participant)| (participant.id.clone(), column_x(index)))
        .collect();
    let hit_rows = build_hit_rows(&state.sequence.steps, &columns);

    let hud = show_fit_hud(ui.ctx(), rect);
    let hud_rect = hud.response.rect.expand(8.0);
    if hud.inner {
        fit_view(state, viewport, rect, last_step_y);
    }

    let press_origin = ui.input(|input| input.pointer.press_origin());
    let pointer_pos = ui.input(|input| input.pointer.latest_pos());
    let pointer_over_hud = pointer_pos.is_some_and(|pos| hud_rect.contains(pos));
    let press_over_hud = press_origin.is_some_and(|pos| hud_rect.contains(pos));

    let click_pos = resp.interact_pointer_pos().or_else(|| resp.hover_pos());
    let click_over_hud =
        click_pos.is_some_and(|pos| hud_rect.contains(pos)) || pointer_over_hud || press_over_hud;
    let clicked_step = click_pos
        .map(|pos| viewport.screen_to_world(pos))
        .and_then(|world| step_index_at(&hit_rows, world));

    if resp.clicked() && !click_over_hud {
        match clicked_step {
            Some(index) => select_step(state, index),
            None => state.clear_selection(),
        }
    }

    if resp.double_clicked() && !click_over_hud {
        if let Some(index) = clicked_step {
            toggle_step_mode(state, index);
        }
    }

    if resp.dragged_by(PointerButton::Middle) && !press_over_hud {
        viewport.pan_by(resp.drag_delta());
    }
    handle_primary_drag(ui, &resp, state, viewport, &hit_rows, hud_rect, drag_id);

    let active_step_drag = ui
        .ctx()
        .data_mut(|data| data.get_temp::<DragState>(drag_id))
        .and_then(|drag| match drag {
            DragState::Step(step) if step.started => Some(step),
            _ => None,
        });

    painter.rect_filled(rect, CornerRadius::ZERO, theme::bg());
    paint_dot_grid(&painter, viewport, rect);

    let lifeline_end_y = last_step_y + 44.0;
    for index in 0..state.sequence.participants.len() {
        let x = column_x(index);
        let top = viewport.world_to_screen(Pos2::new(x, LIFELINE_TOP));
        let bottom = viewport.world_to_screen(Pos2::new(x, lifeline_end_y));
        let stroke = Stroke::new(1.0, theme::border());
        painter.extend(Shape::dashed_line(&[top, bottom], stroke, 4.0, 4.0));
    }

    for (start, end, group) in group_runs(&state.sequence.steps) {
        paint_group_envelope(
            &painter,
            viewport,
            &columns,
            &state.sequence.steps,
            start,
            end,
            group,
        );
    }

    for (index, participant) in state.sequence.participants.iter().enumerate() {
        paint_participant_header(&painter, viewport, index, participant);
    }

    paint_steps(
        &painter,
        viewport,
        &state.sequence,
        &state.selection,
        &columns,
        active_step_drag.as_ref(),
    );

    if let Some(drag) = active_step_drag.as_ref() {
        if let Some(target) = drag.target_index {
            paint_insertion_indicator(
                &painter,
                viewport,
                &columns,
                &state.sequence.steps,
                drag,
                target,
            );
        }
    }

    paint_canvas_hint(&painter, rect);

    let hovered_step = if pointer_over_hud {
        None
    } else {
        resp.hover_pos()
            .or(pointer_pos)
            .map(|pos| viewport.screen_to_world(pos))
            .and_then(|world| step_index_at(&hit_rows, world))
    };
    let dragging = active_step_drag.is_some()
        || ui
            .ctx()
            .data_mut(|data| data.get_temp::<DragState>(drag_id))
            .is_some()
        || resp.dragged_by(PointerButton::Primary)
        || resp.dragged_by(PointerButton::Middle);
    if dragging {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if hovered_step.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
}

fn build_hit_rows(steps: &[SequenceStep], columns: &HashMap<String, f32>) -> Vec<(Rect, usize)> {
    let mut hit_rows = Vec::with_capacity(steps.len());
    for (index, step) in steps.iter().enumerate() {
        let (Some(&x1), Some(&x2)) = (
            columns.get(step.from.as_str()),
            columns.get(step.to.as_str()),
        ) else {
            continue;
        };
        let y = step_y(index);
        let min_x = x1.min(x2);
        let max_x = x1.max(x2);
        hit_rows.push((
            Rect::from_min_max(
                Pos2::new(min_x - 30.0, y - 26.0),
                Pos2::new(max_x + 30.0, y + 30.0),
            ),
            index,
        ));
    }
    hit_rows
}

fn select_step(state: &mut canvas_ir::CanvasState, index: usize) {
    let Some(step_id) = state
        .sequence
        .steps
        .get(index)
        .map(|step| step.id.clone())
    else {
        return;
    };
    state.selection.steps = vec![step_id];
    state.selection.nodes.clear();
    state.selection.edges.clear();
}

fn toggle_step_mode(state: &mut canvas_ir::CanvasState, index: usize) {
    let Some(step) = state.sequence.steps.get_mut(index) else {
        return;
    };
    step.mode = match step.mode {
        StepMode::Sync => StepMode::Async,
        StepMode::Async => StepMode::Sync,
    };
    let step_id = step.id.clone();
    state.selection.steps = vec![step_id];
    state.selection.nodes.clear();
    state.selection.edges.clear();
}

fn handle_primary_drag(
    ui: &egui::Ui,
    resp: &egui::Response,
    state: &mut canvas_ir::CanvasState,
    viewport: &mut Viewport,
    hit_rows: &[(Rect, usize)],
    hud_rect: Rect,
    drag_id: Id,
) {
    let press_origin = ui.input(|input| input.pointer.press_origin());
    let pointer_pos = ui.input(|input| input.pointer.latest_pos());

    if resp.drag_started_by(PointerButton::Primary) {
        let origin = press_origin
            .or_else(|| resp.interact_pointer_pos())
            .or(pointer_pos);
        let new_drag = origin.and_then(|origin| {
            if hud_rect.contains(origin) {
                return None;
            }
            let world = viewport.screen_to_world(origin);
            match step_index_at(hit_rows, world) {
                Some(index) if index < state.sequence.steps.len() => {
                    Some(DragState::Step(StepDrag {
                        source_index: index,
                        step_id: state.sequence.steps[index].id.clone(),
                        press_origin: origin,
                        started: false,
                        target_index: None,
                    }))
                }
                _ => Some(DragState::Pan),
            }
        });
        ui.ctx().data_mut(|data| match new_drag {
            Some(drag) => {
                data.insert_temp(drag_id, drag);
            }
            None => {
                data.remove::<DragState>(drag_id);
            }
        });
    }

    if resp.dragged_by(PointerButton::Primary) {
        let Some(drag) = ui
            .ctx()
            .data_mut(|data| data.get_temp::<DragState>(drag_id))
        else {
            return;
        };
        match drag {
            DragState::Pan => viewport.pan_by(resp.drag_delta()),
            DragState::Step(mut step_drag) => {
                let Some(pointer_pos) = pointer_pos else {
                    return;
                };
                if !step_drag.started
                    && pointer_pos.distance(step_drag.press_origin) >= STEP_DRAG_THRESHOLD
                {
                    step_drag.started = true;
                }
                if step_drag.started {
                    let steps_len = state.sequence.steps.len();
                    let Some(source) = resolve_step_index(
                        &state.sequence.steps,
                        step_drag.source_index,
                        &step_drag.step_id,
                    ) else {
                        ui.ctx()
                            .data_mut(|data| data.remove::<DragState>(drag_id));
                        return;
                    };
                    if steps_len == 0 {
                        ui.ctx()
                            .data_mut(|data| data.remove::<DragState>(drag_id));
                        return;
                    }
                    step_drag.source_index = source;
                    let world = viewport.screen_to_world(pointer_pos);
                    let target = ((world.y - STEP_BASE_Y) / STEP_SPACING)
                        .round()
                        .clamp(0.0, (steps_len - 1) as f32) as usize;
                    step_drag.target_index = Some(target);
                    if !state
                        .selection
                        .steps
                        .iter()
                        .any(|id| id == &step_drag.step_id)
                    {
                        state.selection.steps = vec![step_drag.step_id.clone()];
                        state.selection.nodes.clear();
                        state.selection.edges.clear();
                    }
                }
                ui.ctx()
                    .data_mut(|data| data.insert_temp(drag_id, DragState::Step(step_drag)));
            }
        }
    }

    if resp.drag_stopped_by(PointerButton::Primary) {
        let stopped = ui
            .ctx()
            .data_mut(|data| data.get_temp::<DragState>(drag_id));
        ui.ctx()
            .data_mut(|data| data.remove::<DragState>(drag_id));
        if let Some(DragState::Step(mut step_drag)) = stopped {
            if step_drag.started {
                let steps_len = state.sequence.steps.len();
                if steps_len > 0 {
                    if let Some(pointer_pos) = pointer_pos {
                        let world = viewport.screen_to_world(pointer_pos);
                        step_drag.target_index = Some(
                            ((world.y - STEP_BASE_Y) / STEP_SPACING)
                                .round()
                                .clamp(0.0, (steps_len - 1) as f32)
                                as usize,
                        );
                    }
                    apply_step_reorder(state, &step_drag);
                }
            }
        }
    }
}

fn resolve_step_index(steps: &[SequenceStep], index: usize, step_id: &str) -> Option<usize> {
    if steps.get(index).is_some_and(|step| step.id == step_id) {
        Some(index)
    } else {
        steps.iter().position(|step| step.id == step_id)
    }
}

fn apply_step_reorder(state: &mut canvas_ir::CanvasState, drag: &StepDrag) {
    let Some(target) = drag.target_index else {
        return;
    };
    let steps_len = state.sequence.steps.len();
    if steps_len == 0 {
        return;
    }
    let Some(source) = resolve_step_index(&state.sequence.steps, drag.source_index, &drag.step_id)
    else {
        return;
    };
    let target = target.min(steps_len - 1);
    if source != target {
        let step = state.sequence.steps.remove(source);
        state.sequence.steps.insert(target, step);
    }
    state.selection.steps = vec![drag.step_id.clone()];
    state.selection.nodes.clear();
    state.selection.edges.clear();
}

fn show_fit_hud(ctx: &egui::Context, canvas_rect: Rect) -> egui::InnerResponse<bool> {
    egui::Area::new(Id::unique("aw_sequence_fit_hud"))
        .fixed_pos(Pos2::new(
            canvas_rect.left() + HUD_MARGIN,
            canvas_rect.bottom() - HUD_MARGIN,
        ))
        .pivot(Align2::LEFT_BOTTOM)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme::surface())
                .stroke(Stroke::new(1.0, theme::border()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(6, 5))
                .show(ui, |ui| {
                    ui.add(
                        egui::Button::new(RichText::new("适配居中").size(12.0).color(theme::text()))
                            .min_size(Vec2::new(72.0, 24.0)),
                    )
                    .clicked()
                })
                .inner
        })
}

fn fit_view(
    state: &canvas_ir::CanvasState,
    viewport: &mut Viewport,
    canvas_rect: Rect,
    last_step_y: f32,
) {
    let participant_count = state.sequence.participants.len();
    if participant_count == 0 {
        viewport.pan = Vec2::ZERO;
        return;
    }
    let x_min = 20.0;
    let x_max = column_x(participant_count - 1) + HEADER_WIDTH * 0.5 + 40.0;
    let y_min = 0.0;
    let y_max = last_step_y + 80.0;
    let world_center = Pos2::new((x_min + x_max) * 0.5, (y_min + y_max) * 0.5);
    viewport.pan = canvas_rect.center().to_vec2()
        - viewport.origin
        - world_center.to_vec2() * viewport.zoom;
}

fn paint_steps(
    painter: &egui::Painter,
    viewport: &Viewport,
    sequence: &canvas_ir::SequenceDiagram,
    selection: &canvas_ir::Selection,
    columns: &HashMap<String, f32>,
    active_drag: Option<&StepDrag>,
) {
    for (index, step) in sequence.steps.iter().enumerate() {
        let (Some(&x1), Some(&x2)) = (
            columns.get(step.from.as_str()),
            columns.get(step.to.as_str()),
        ) else {
            continue;
        };
        let y = step_y(index);
        let min_x = x1.min(x2);
        let max_x = x1.max(x2);
        let is_dragged = active_drag.is_some_and(|drag| drag.step_id == step.id);
        let is_selected = is_dragged || selection.steps.iter().any(|id| id == &step.id);
        if is_selected {
            let band = world_rect_to_screen(
                viewport,
                Rect::from_min_max(
                    Pos2::new(min_x - 90.0, y - 28.0),
                    Pos2::new(max_x + 90.0, y + 30.0),
                ),
            );
            painter.rect(
                band,
                6.0,
                theme::selected_row_fill(),
                Stroke::new(1.0, theme::primary()),
                StrokeKind::Inside,
            );
        }
        paint_step(painter, viewport, step, x1, x2, y, is_dragged);
    }
}

fn paint_insertion_indicator(
    painter: &egui::Painter,
    viewport: &Viewport,
    columns: &HashMap<String, f32>,
    steps: &[SequenceStep],
    drag: &StepDrag,
    target_index: usize,
) {
    if steps.is_empty() {
        return;
    }
    let Some(source) = resolve_step_index(steps, drag.source_index, &drag.step_id) else {
        return;
    };
    let step = &steps[source];
    let target = target_index.min(steps.len() - 1);
    let target_y = step_y(target);

    let (min_x, max_x) = match (
        columns.get(step.from.as_str()),
        columns.get(step.to.as_str()),
    ) {
        (Some(&x1), Some(&x2)) => (x1.min(x2) - 90.0, x1.max(x2) + 90.0),
        _ => {
            let mut min_x = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            for x in columns.values() {
                min_x = min_x.min(*x - HEADER_WIDTH * 0.5);
                max_x = max_x.max(*x + HEADER_WIDTH * 0.5);
            }
            if !min_x.is_finite() || !max_x.is_finite() {
                return;
            }
            (min_x, max_x)
        }
    };

    let start = viewport.world_to_screen(Pos2::new(min_x, target_y));
    let end = viewport.world_to_screen(Pos2::new(max_x, target_y));
    painter.line_segment([start, end], Stroke::new(2.5, theme::primary()));
    painter.circle_filled(start, 3.5, theme::primary());
    painter.circle_filled(end, 3.5, theme::primary());
}

fn paint_canvas_hint(painter: &egui::Painter, canvas_rect: Rect) {
    let text = "点箭头选中 · 拖拽步骤换序 · 双击切换同步/异步";
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(11.0),
        theme::muted(),
    );
    let padding = Vec2::new(10.0, 6.0);
    let chip_size = galley.size() + padding * 2.0;
    let chip_rect = Rect::from_min_max(
        Pos2::new(
            canvas_rect.right() - HUD_MARGIN - chip_size.x,
            canvas_rect.bottom() - HUD_MARGIN - chip_size.y,
        ),
        Pos2::new(
            canvas_rect.right() - HUD_MARGIN,
            canvas_rect.bottom() - HUD_MARGIN,
        ),
    );
    painter.rect(
        chip_rect,
        CornerRadius::same(8),
        theme::surface(),
        Stroke::new(1.0, theme::border()),
        StrokeKind::Inside,
    );
    painter.galley(chip_rect.min + padding, galley, theme::muted());
}

fn column_x(index: usize) -> f32 {
    COLUMN_X0 + index as f32 * COLUMN_SPACING
}

fn step_y(index: usize) -> f32 {
    STEP_BASE_Y + index as f32 * STEP_SPACING
}

fn world_rect_to_screen(viewport: &Viewport, rect: Rect) -> Rect {
    Rect::from_two_pos(
        viewport.world_to_screen(rect.min),
        viewport.world_to_screen(rect.max),
    )
}

fn step_index_at(hit_rows: &[(Rect, usize)], world_pos: Pos2) -> Option<usize> {
    hit_rows
        .iter()
        .find(|(row, _)| row.contains(world_pos))
        .map(|(_, index)| *index)
}

fn paint_dot_grid(painter: &egui::Painter, viewport: &Viewport, rect: Rect) {
    if !viewport.zoom.is_finite() || viewport.zoom <= 0.0 {
        return;
    }

    let world_min = viewport.screen_to_world(rect.min);
    let world_max = viewport.screen_to_world(rect.max);
    let cols = ((world_max.x - world_min.x) / GRID_SPACING).ceil() as i64;
    let rows = ((world_max.y - world_min.y) / GRID_SPACING).ceil() as i64;
    if !(0..=2_000).contains(&cols) || !(0..=2_000).contains(&rows) {
        return;
    }

    let start_x = (world_min.x / GRID_SPACING).floor() * GRID_SPACING;
    let start_y = (world_min.y / GRID_SPACING).floor() * GRID_SPACING;

    for row in 0..=rows {
        let world_y = start_y + row as f32 * GRID_SPACING;
        for col in 0..=cols {
            let world_x = start_x + col as f32 * GRID_SPACING;
            let pos = viewport.world_to_screen(Pos2::new(world_x, world_y));
            if rect.contains(pos) {
                painter.circle_filled(pos, GRID_DOT_RADIUS, theme::grid_dot());
            }
        }
    }
}

fn group_runs(steps: &[SequenceStep]) -> Vec<(usize, usize, &StepGroup)> {
    let mut runs = Vec::new();
    let mut index = 0;
    while index < steps.len() {
        let Some(group) = steps[index].group.as_ref() else {
            index += 1;
            continue;
        };
        let mut end = index + 1;
        while end < steps.len()
            && steps[end]
                .group
                .as_ref()
                .map(|candidate| candidate.id.as_str())
                == Some(group.id.as_str())
        {
            end += 1;
        }
        runs.push((index, end - 1, group));
        index = end;
    }
    runs
}

fn paint_group_envelope(
    painter: &egui::Painter,
    viewport: &Viewport,
    columns: &HashMap<String, f32>,
    steps: &[SequenceStep],
    start: usize,
    end: usize,
    group: &StepGroup,
) {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut tint_danger = false;

    for step in &steps[start..=end] {
        if let (Some(&x1), Some(&x2)) = (
            columns.get(step.from.as_str()),
            columns.get(step.to.as_str()),
        ) {
            min_x = min_x.min(x1).min(x2);
            max_x = max_x.max(x1).max(x2);
        }
        if group.kind == GroupKind::Alt
            && (step.label.contains("401") || step.label.contains("INVALID"))
        {
            tint_danger = true;
        }
    }

    if !min_x.is_finite() || !max_x.is_finite() {
        return;
    }

    let world_rect = Rect::from_min_max(
        Pos2::new(min_x - 95.0, step_y(start) - 36.0),
        Pos2::new(max_x + 95.0, step_y(end) + 30.0),
    );
    let screen_rect = world_rect_to_screen(viewport, world_rect);
    let fill = if tint_danger {
        theme::envelope_danger_fill()
    } else {
        theme::envelope_fill()
    };
    painter.rect(
        screen_rect,
        6.0,
        fill,
        Stroke::new(1.0, theme::border()),
        StrokeKind::Inside,
    );

    let tab_text = format!("{} [{}]", group_kind_label(group.kind), group.condition);
    let galley = painter.layout_no_wrap(tab_text, FontId::proportional(11.0), theme::muted());
    let padding = Vec2::new(8.0, 3.0);
    let tab_world = Rect::from_min_size(
        Pos2::new(world_rect.left() + 5.0, world_rect.top() + 5.0),
        galley.size() + padding * 2.0,
    );
    let tab_screen = world_rect_to_screen(viewport, tab_world);
    painter.rect_filled(tab_screen, 4.0, theme::surface_2());
    painter.galley(tab_screen.min + padding, galley, theme::muted());
}

fn paint_participant_header(
    painter: &egui::Painter,
    viewport: &Viewport,
    index: usize,
    participant: &Participant,
) {
    let x = column_x(index);
    let world_rect = Rect::from_min_size(
        Pos2::new(x - HEADER_WIDTH * 0.5, HEADER_TOP),
        Vec2::new(HEADER_WIDTH, HEADER_HEIGHT),
    );
    let screen_rect = world_rect_to_screen(viewport, world_rect);
    painter.rect(
        screen_rect,
        8.0,
        theme::surface(),
        Stroke::new(1.0, theme::border()),
        StrokeKind::Inside,
    );

    let text_left = world_rect.left() + 12.0;
    painter.text(
        viewport.world_to_screen(Pos2::new(text_left, world_rect.top() + 6.0)),
        Align2::LEFT_TOP,
        participant_kind_label(participant.kind),
        FontId::proportional(10.0),
        theme::muted(),
    );
    painter.text(
        viewport.world_to_screen(Pos2::new(text_left, world_rect.top() + 20.0)),
        Align2::LEFT_TOP,
        &participant.label,
        FontId::proportional(15.0),
        theme::text(),
    );

    if let Some(code_ref) = participant.code_ref.as_deref() {
        let galley =
            painter.layout_no_wrap(code_ref.to_string(), FontId::monospace(9.5), theme::muted());
        let anchor = viewport.world_to_screen(Pos2::new(x, world_rect.bottom() + 3.0));
        let text_pos = Pos2::new(anchor.x - galley.size().x * 0.5, anchor.y);
        let mask = Rect::from_min_size(text_pos, galley.size()).expand2(Vec2::new(3.0, 1.0));
        painter.rect_filled(mask, 2.0, theme::bg());
        painter.galley(text_pos, galley, theme::muted());
    }
}

fn paint_step(
    painter: &egui::Painter,
    viewport: &Viewport,
    step: &SequenceStep,
    x1: f32,
    x2: f32,
    y: f32,
    dimmed: bool,
) {
    let unresolved = step.has_unresolved_ambiguity();
    let resolved = step.is_resolved();
    let arrow_color = if unresolved {
        theme::danger()
    } else {
        theme::edge()
    };
    let arrow_width = if unresolved { 2.2 } else { 1.6 };

    let start = viewport.world_to_screen(Pos2::new(x1, y));
    let end = viewport.world_to_screen(Pos2::new(x2, y));
    paint_arrow(painter, start, end, step.mode, arrow_color, arrow_width);

    let mid_x = (x1 + x2) * 0.5;
    let label_color = if unresolved {
        theme::danger()
    } else if dimmed {
        theme::muted()
    } else {
        theme::text()
    };
    painter.text(
        viewport.world_to_screen(Pos2::new(mid_x, y - 10.0)),
        Align2::CENTER_CENTER,
        &step.label,
        FontId::proportional(13.0),
        label_color,
    );

    if let Some(contract) = step.contract.as_ref() {
        if contract.request.is_some() || contract.response.is_some() {
            paint_contract_preview(painter, viewport, contract, mid_x, y);
        }
    }

    let dir = if x2 >= x1 { 1.0 } else { -1.0 };
    if unresolved {
        paint_pending_badge(painter, viewport, x2, y);
    } else if resolved {
        let anchor = if dir >= 0.0 {
            Align2::RIGHT_BOTTOM
        } else {
            Align2::LEFT_BOTTOM
        };
        painter.text(
            viewport.world_to_screen(Pos2::new(x2 - dir * 6.0, y - 8.0)),
            anchor,
            "已消解",
            FontId::proportional(10.0),
            theme::success(),
        );
    }
}

fn paint_arrow(
    painter: &egui::Painter,
    start: Pos2,
    end: Pos2,
    mode: StepMode,
    color: Color32,
    width: f32,
) {
    let dir = if end.x >= start.x { 1.0 } else { -1.0 };
    let stroke = Stroke::new(width, color);
    let head_len = 9.0;
    let head_half = 4.5;
    let base_x = end.x - dir * head_len;

    match mode {
        StepMode::Sync => {
            painter.line_segment([start, Pos2::new(end.x - dir, end.y)], stroke);
            let base_top = Pos2::new(base_x, end.y - head_half);
            let base_bottom = Pos2::new(base_x, end.y + head_half);
            let points = if dir > 0.0 {
                vec![end, base_bottom, base_top]
            } else {
                vec![end, base_top, base_bottom]
            };
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        StepMode::Async => {
            painter.extend(Shape::dashed_line(&[start, end], stroke, 6.0, 4.0));
            painter.line_segment([end, Pos2::new(base_x, end.y - head_half)], stroke);
            painter.line_segment([end, Pos2::new(base_x, end.y + head_half)], stroke);
        }
    }
}

fn paint_pending_badge(painter: &egui::Painter, viewport: &Viewport, target_x: f32, step_y: f32) {
    let galley = painter.layout_no_wrap(
        "待确认".to_string(),
        FontId::proportional(10.0),
        theme::badge_text(),
    );
    let padding = Vec2::new(6.0, 3.0);
    let size = galley.size() + padding * 2.0;
    let world_rect = Rect::from_min_size(
        Pos2::new(target_x - size.x * 0.5, step_y - 8.0 - size.y),
        size,
    );
    let screen_rect = world_rect_to_screen(viewport, world_rect);
    let radius = CornerRadius::same((size.y * 0.5).round() as u8);
    painter.rect_filled(screen_rect, radius, theme::danger());
    let text_pos = Pos2::new(
        screen_rect.center().x - galley.size().x * 0.5,
        screen_rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(text_pos, galley, theme::badge_text());
}

fn paint_contract_preview(
    painter: &egui::Painter,
    viewport: &Viewport,
    contract: &Contract,
    mid_x: f32,
    step_y: f32,
) {
    let summary = match (contract.request.as_deref(), contract.response.as_deref()) {
        (Some(request), Some(response)) => format!("{request} → {response}"),
        (Some(request), None) => request.to_string(),
        (None, Some(response)) => response.to_string(),
        (None, None) => return,
    };
    let summary = truncate_summary(&summary, CONTRACT_MAX_CHARS);

    let font = FontId::monospace(10.0);
    let summary_galley = painter.layout_no_wrap(summary, font.clone(), theme::muted());
    let error_galley = if contract.errors.is_empty() {
        None
    } else {
        let codes = contract
            .errors
            .iter()
            .map(|error| error.code.as_str())
            .collect::<Vec<_>>()
            .join("/");
        Some(painter.layout_no_wrap(format!(" · ! {codes}"), font, theme::danger()))
    };

    let summary_width = summary_galley.size().x;
    let total_width = summary_width + error_galley.as_ref().map_or(0.0, |g| g.size().x);
    let center = viewport.world_to_screen(Pos2::new(mid_x, step_y + 13.0));
    let left = center.x - total_width * 0.5;
    let top = center.y - summary_galley.size().y * 0.5;

    painter.galley(Pos2::new(left, top), summary_galley, theme::muted());
    if let Some(error_galley) = error_galley {
        painter.galley(
            Pos2::new(left + summary_width, top),
            error_galley,
            theme::danger(),
        );
    }
}

fn truncate_summary(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut truncated: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        truncated.push('…');
        truncated
    }
}

fn participant_kind_label(kind: ParticipantKind) -> &'static str {
    match kind {
        ParticipantKind::Client => "CLIENT",
        ParticipantKind::Service => "SERVICE",
        ParticipantKind::Database => "DATABASE",
        ParticipantKind::External => "EXTERNAL",
    }
}

fn group_kind_label(kind: GroupKind) -> &'static str {
    match kind {
        GroupKind::Alt => "alt",
        GroupKind::Loop => "loop",
        GroupKind::Opt => "opt",
    }
}
