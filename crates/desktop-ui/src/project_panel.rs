use std::collections::HashSet;

use canvas_ir::{CanvasMeta, Project, Workspace};
use eframe::egui;
use egui::{Align, Layout, RichText, Stroke};

use crate::theme;

pub enum ProjectPanelAction {
    NewProject,
    SelectCanvas {
        project_id: String,
        canvas_id: String,
    },
    NewCanvas {
        project_id: String,
    },
    RenameProject {
        project_id: String,
    },
    RemoveProject {
        project_id: String,
    },
    RenameCanvas {
        project_id: String,
        canvas_id: String,
    },
    RemoveCanvas {
        project_id: String,
        canvas_id: String,
    },
    ApproveRequest {
        request_id: String,
    },
    RejectRequest {
        request_id: String,
    },
}

pub fn show_expanded(
    ui: &mut egui::Ui,
    workspace: &Workspace,
    open: &mut bool,
    expanded_projects: &mut HashSet<String>,
    unread_canvases: &HashSet<String>,
) -> Option<ProjectPanelAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.label(RichText::new("项目").strong().color(theme::text()).size(15.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;

            let collapse = egui::Button::new(RichText::new("◀").size(10.0).color(theme::muted()))
                .small()
                .fill(theme::surface())
                .stroke(Stroke::NONE);
            if ui
                .add(collapse)
                .on_hover_text("收起项目列表")
                .clicked()
            {
                *open = false;
            }

            let new_project = egui::Button::new(
                RichText::new("+ 新建项目").size(12.0).color(theme::text()),
            )
            .small()
            .fill(theme::surface_2())
            .stroke(Stroke::new(1.0, theme::border()));
            if ui.add(new_project).clicked() {
                action = Some(ProjectPanelAction::NewProject);
            }
        });
    });

    ui.add_space(6.0);

    egui::ScrollArea::vertical()
        .id_salt("project_panel_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;

            if !workspace.index.pending_requests.is_empty() {
                show_pending_requests(ui, workspace, &mut action);
                ui.add_space(2.0);
                ui.separator();
                ui.add_space(6.0);
            }

            if workspace.index.projects.is_empty() {
                ui.add_space(12.0);
                ui.label(
                    RichText::new("还没有项目")
                        .color(theme::muted())
                        .size(12.5),
                );
                ui.add_space(6.0);
                let create = egui::Button::new(
                    RichText::new("+ 新建项目").size(12.0).color(theme::text()),
                )
                .small()
                .fill(theme::surface_2())
                .stroke(Stroke::new(1.0, theme::border()));
                if ui.add(create).clicked() {
                    action = Some(ProjectPanelAction::NewProject);
                }
                return;
            }

            for project in &workspace.index.projects {
                let expanded = expanded_projects.contains(&project.id);
                show_project_row(
                    ui,
                    workspace,
                    project,
                    expanded,
                    expanded_projects,
                    unread_canvases,
                    &mut action,
                );
                if expanded {
                    for canvas in &project.canvases {
                        show_canvas_row(
                            ui,
                            workspace,
                            project,
                            canvas,
                            unread_canvases,
                            &mut action,
                        );
                    }
                }
            }
        });

    action
}

pub fn show_rail(ui: &mut egui::Ui, workspace: &Workspace, open: &mut bool) {
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;

        let expand = egui::Button::new(RichText::new("▶").size(12.0).color(theme::muted()))
            .small()
            .fill(theme::surface_2())
            .stroke(Stroke::new(1.0, theme::border()))
            .min_size(egui::vec2(26.0, 26.0));
        if ui
            .add(expand)
            .on_hover_text("展开项目列表")
            .clicked()
        {
            *open = true;
        }

        let active = workspace.active_project();
        let (initial, has_active) = match active {
            Some(project) => (
                project
                    .name
                    .trim()
                    .chars()
                    .next()
                    .map(|ch| ch.to_string())
                    .unwrap_or_else(|| "项".to_string()),
                true,
            ),
            None => ("—".to_string(), false),
        };

        let initial_button = egui::Button::new(
            RichText::new(initial)
                .strong()
                .color(if has_active {
                    theme::text()
                } else {
                    theme::muted()
                })
                .size(12.5),
        )
        .fill(if has_active {
            theme::selected_row_fill()
        } else {
            theme::surface_2()
        })
        .stroke(Stroke::new(1.0, theme::border()))
        .corner_radius(egui::CornerRadius::same(6))
        .min_size(egui::vec2(28.0, 28.0));
        let response = ui.add(initial_button);
        let response = match active {
            Some(project) => {
                response.on_hover_text(format!("{}\n{}", project.name, project.path))
            }
            None => response.on_hover_text("未打开项目"),
        };
        if response.clicked() {
            *open = true;
        }
    });
}

fn show_project_row(
    ui: &mut egui::Ui,
    workspace: &Workspace,
    project: &Project,
    expanded: bool,
    expanded_projects: &mut HashSet<String>,
    unread_canvases: &HashSet<String>,
    action: &mut Option<ProjectPanelAction>,
) {
    let active_project = workspace.index.active_project.as_deref() == Some(project.id.as_str());
    let unresolved = workspace.project_unresolved_count(&project.id);
    let has_unread = project
        .canvases
        .iter()
        .any(|canvas| unread_canvases.contains(&canvas.id));

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.spacing_mut().button_padding = egui::vec2(3.0, 1.0);

        let arrow = if expanded { "▾" } else { "▸" };
        let arrow_response = ui
            .add(
                egui::Button::new(RichText::new(arrow).size(11.0).color(theme::muted()))
                    .small()
                    .frame(false),
            )
            .on_hover_text(if expanded {
                "收起画布列表"
            } else {
                "展开画布列表"
            });
        if arrow_response.clicked() {
            if expanded {
                expanded_projects.remove(&project.id);
            } else {
                expanded_projects.insert(project.id.clone());
            }
        }

        let controls_width = (if unresolved > 0 { 29.0 } else { 0.0 })
            + (if has_unread { 15.0 } else { 0.0 })
            + 3.0 * 18.0
            + 4.0 * 3.0;
        let name_width = (ui.available_width() - controls_width).max(36.0);

        let name_button = egui::Button::new(
            RichText::new(&project.name)
                .color(theme::text())
                .size(12.5),
        )
        .fill(if active_project {
            theme::selected_row_fill()
        } else {
            theme::surface()
        })
        .stroke(if active_project {
            Stroke::new(1.0, theme::border())
        } else {
            Stroke::NONE
        })
        .corner_radius(egui::CornerRadius::same(5))
        .truncate()
        .min_size(egui::vec2(name_width, 24.0));

        let name_response = ui
            .add_sized(egui::vec2(name_width, 24.0), name_button)
            .on_hover_text(project.path.as_str());
        if name_response.clicked() {
            expanded_projects.insert(project.id.clone());
            let target_canvas = if active_project {
                workspace
                    .index
                    .active_canvas
                    .clone()
                    .or_else(|| project.canvases.first().map(|canvas| canvas.id.clone()))
            } else {
                project.canvases.first().map(|canvas| canvas.id.clone())
            };
            if let Some(canvas_id) = target_canvas {
                *action = Some(ProjectPanelAction::SelectCanvas {
                    project_id: project.id.clone(),
                    canvas_id,
                });
            }
        }

        if has_unread {
            update_dot(ui, "项目内有新更新");
        }

        if unresolved > 0 {
            unresolved_badge(ui, unresolved, "项目未决歧义数");
        }

        if compact_button(ui, "+", theme::muted())
            .on_hover_text("新建画布")
            .clicked()
        {
            *action = Some(ProjectPanelAction::NewCanvas {
                project_id: project.id.clone(),
            });
        }
        if compact_button(ui, "改", theme::muted())
            .on_hover_text("重命名项目")
            .clicked()
        {
            *action = Some(ProjectPanelAction::RenameProject {
                project_id: project.id.clone(),
            });
        }
        if compact_button(ui, "删", theme::danger())
            .on_hover_text("移除项目")
            .clicked()
        {
            *action = Some(ProjectPanelAction::RemoveProject {
                project_id: project.id.clone(),
            });
        }
    });
}

fn show_canvas_row(
    ui: &mut egui::Ui,
    workspace: &Workspace,
    project: &Project,
    canvas: &CanvasMeta,
    unread_canvases: &HashSet<String>,
    action: &mut Option<ProjectPanelAction>,
) {
    let active = workspace.index.active_project.as_deref() == Some(project.id.as_str())
        && workspace.index.active_canvas.as_deref() == Some(canvas.id.as_str());
    let unresolved = workspace
        .canvas(&canvas.id)
        .map(Workspace::canvas_unresolved_count)
        .unwrap_or(0);
    let can_remove = project.canvases.len() > 1;
    let unread = unread_canvases.contains(&canvas.id);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.spacing_mut().button_padding = egui::vec2(3.0, 1.0);
        ui.add_space(14.0);

        let controls_width = (if unresolved > 0 { 29.0 } else { 0.0 })
            + (if unread { 15.0 } else { 0.0 })
            + if can_remove {
                2.0 * 18.0 + 2.0 * 3.0
            } else {
                18.0 + 3.0
            };
        let name_width = (ui.available_width() - controls_width).max(36.0);

        let name_button = egui::Button::new(
            RichText::new(&canvas.name)
                .color(theme::text())
                .size(12.0),
        )
        .fill(if active {
            theme::selected_row_fill()
        } else {
            theme::surface()
        })
        .stroke(if active {
            Stroke::new(1.0, theme::border())
        } else {
            Stroke::NONE
        })
        .corner_radius(egui::CornerRadius::same(5))
        .truncate()
        .min_size(egui::vec2(name_width, 22.0));

        if ui
            .add_sized(egui::vec2(name_width, 22.0), name_button)
            .clicked()
        {
            *action = Some(ProjectPanelAction::SelectCanvas {
                project_id: project.id.clone(),
                canvas_id: canvas.id.clone(),
            });
        }

        if unread {
            update_dot(ui, "Agent 有新更新");
        }

        if unresolved > 0 {
            unresolved_badge(ui, unresolved, "画布未决歧义数");
        }

        if compact_button(ui, "改", theme::muted())
            .on_hover_text("重命名画布")
            .clicked()
        {
            *action = Some(ProjectPanelAction::RenameCanvas {
                project_id: project.id.clone(),
                canvas_id: canvas.id.clone(),
            });
        }
        if can_remove
            && compact_button(ui, "删", theme::danger())
                .on_hover_text("移除画布")
                .clicked()
        {
            *action = Some(ProjectPanelAction::RemoveCanvas {
                project_id: project.id.clone(),
                canvas_id: canvas.id.clone(),
            });
        }
    });
}

fn update_dot(ui: &mut egui::Ui, tooltip: &str) {
    ui.add_sized(
        egui::vec2(12.0, 18.0),
        egui::Label::new(RichText::new("●").color(theme::primary()).size(11.0)),
    )
    .on_hover_text(tooltip);
}

fn show_pending_requests(
    ui: &mut egui::Ui,
    workspace: &Workspace,
    action: &mut Option<ProjectPanelAction>,
) {
    let count = workspace.index.pending_requests.len();
    ui.label(
        RichText::new(format!("待审批申请 ({count})"))
            .strong()
            .color(theme::warning())
            .size(11.5),
    );
    ui.add_space(2.0);

    for request in &workspace.index.pending_requests {
        egui::Frame::new()
            .fill(theme::surface_2())
            .stroke(Stroke::new(1.0, theme::border()))
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(&request.name)
                        .strong()
                        .color(theme::text())
                        .size(12.5),
                );
                if let Some(requester) = request.requester.as_deref() {
                    ui.label(
                        RichText::new(format!("来源: {requester}"))
                            .color(theme::muted())
                            .size(11.0),
                    );
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(&request.path)
                            .color(theme::muted())
                            .size(10.5),
                    )
                    .truncate(),
                )
                .on_hover_text(request.path.as_str());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let approve = egui::Button::new(
                        RichText::new("同意")
                            .strong()
                            .color(theme::on_primary())
                            .size(12.0),
                    )
                    .fill(theme::primary())
                    .stroke(Stroke::NONE);
                    if ui.add(approve).clicked() {
                        *action = Some(ProjectPanelAction::ApproveRequest {
                            request_id: request.id.clone(),
                        });
                    }
                    let reject = egui::Button::new(
                        RichText::new("拒绝").color(theme::danger()).size(12.0),
                    )
                    .fill(theme::surface_2())
                    .stroke(Stroke::new(1.0, theme::border()));
                    if ui.add(reject).clicked() {
                        *action = Some(ProjectPanelAction::RejectRequest {
                            request_id: request.id.clone(),
                        });
                    }
                });
            });
        ui.add_space(4.0);
    }
}

fn compact_button(ui: &mut egui::Ui, label: &str, color: egui::Color32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(10.5).color(color))
            .small()
            .fill(theme::surface_2())
            .stroke(Stroke::new(1.0, theme::border()))
            .corner_radius(egui::CornerRadius::same(4))
            .min_size(egui::vec2(18.0, 18.0)),
    )
}

fn unresolved_badge(ui: &mut egui::Ui, count: usize, tooltip: &str) {
    egui::Frame::new()
        .fill(theme::danger())
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(count.to_string())
                    .strong()
                    .color(theme::badge_text())
                    .size(10.0),
            )
            .on_hover_text(tooltip);
        });
}
