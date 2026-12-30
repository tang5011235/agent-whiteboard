use std::path::PathBuf;

use canvas_ir::mermaid::DiagramKind;
use eframe::egui;
use egui::{RichText, Stroke};

use crate::theme;

pub enum RemoveKind {
    Project {
        project_id: String,
        name: String,
    },
    Canvas {
        project_id: String,
        canvas_id: String,
        name: String,
    },
}

pub enum DialogState {
    Open {
        path: String,
        error: Option<String>,
    },
    SaveAs {
        path: String,
        error: Option<String>,
    },
    ExportMermaid {
        kind: DiagramKind,
        text: String,
        feedback: Option<Feedback>,
    },
    NewProject {
        name: String,
        path: String,
        error: Option<String>,
    },
    RenameProject {
        project_id: String,
        name: String,
        error: Option<String>,
    },
    NewCanvas {
        project_id: String,
        name: String,
        error: Option<String>,
    },
    RenameCanvas {
        project_id: String,
        canvas_id: String,
        name: String,
        error: Option<String>,
    },
    ConfirmRemove {
        kind: RemoveKind,
        delete_files_armed: bool,
        error: Option<String>,
    },
}

pub struct Feedback {
    pub message: String,
    pub error: bool,
}

pub enum DialogAction {
    None,
    Close,
    Open(PathBuf),
    SaveAs(PathBuf),
    SaveMermaid {
        kind: DiagramKind,
        text: String,
    },
    NewProject {
        name: String,
        path: String,
    },
    RenameProject {
        project_id: String,
        name: String,
    },
    NewCanvas {
        project_id: String,
        name: String,
    },
    RenameCanvas {
        project_id: String,
        canvas_id: String,
        name: String,
    },
    RemoveProject {
        project_id: String,
        delete_files: bool,
    },
    RemoveCanvas {
        project_id: String,
        canvas_id: String,
        delete_files: bool,
    },
}

impl DialogState {
    pub fn open(path: String) -> Self {
        Self::Open { path, error: None }
    }

    pub fn save_as(path: String) -> Self {
        Self::SaveAs { path, error: None }
    }

    pub fn export_mermaid(kind: DiagramKind, text: String) -> Self {
        Self::ExportMermaid {
            kind,
            text,
            feedback: None,
        }
    }

    pub fn new_project() -> Self {
        Self::NewProject {
            name: String::new(),
            path: String::new(),
            error: None,
        }
    }

    pub fn rename_project(project_id: String, name: String) -> Self {
        Self::RenameProject {
            project_id,
            name,
            error: None,
        }
    }

    pub fn new_canvas(project_id: String, name: String) -> Self {
        Self::NewCanvas {
            project_id,
            name,
            error: None,
        }
    }

    pub fn rename_canvas(project_id: String, canvas_id: String, name: String) -> Self {
        Self::RenameCanvas {
            project_id,
            canvas_id,
            name,
            error: None,
        }
    }

    pub fn confirm_remove_project(project_id: String, name: String) -> Self {
        Self::ConfirmRemove {
            kind: RemoveKind::Project { project_id, name },
            delete_files_armed: false,
            error: None,
        }
    }

    pub fn confirm_remove_canvas(project_id: String, canvas_id: String, name: String) -> Self {
        Self::ConfirmRemove {
            kind: RemoveKind::Canvas {
                project_id,
                canvas_id,
                name,
            },
            delete_files_armed: false,
            error: None,
        }
    }
}

pub fn diagram_kind_label(kind: DiagramKind) -> &'static str {
    match kind {
        DiagramKind::Flowchart => "流程图",
        DiagramKind::Sequence => "时序图",
    }
}

pub fn show(ctx: &egui::Context, dialog: &mut DialogState) -> DialogAction {
    match dialog {
        DialogState::Open { path, error } => show_path_dialog(
            ctx,
            "打开画布",
            "画布文件路径",
            "打开",
            path,
            error,
            DialogAction::Open,
        ),
        DialogState::SaveAs { path, error } => show_path_dialog(
            ctx,
            "另存为",
            "保存到文件路径",
            "保存",
            path,
            error,
            DialogAction::SaveAs,
        ),
        DialogState::ExportMermaid {
            kind,
            text,
            feedback,
        } => show_export(ctx, *kind, text, feedback),
        DialogState::NewProject { name, path, error } => show_new_project(ctx, name, path, error),
        DialogState::RenameProject {
            project_id,
            name,
            error,
        } => {
            let project_id = project_id.clone();
            show_name_dialog(
                ctx,
                NameDialogSpec {
                    title: "重命名项目",
                    label: "项目名称",
                    confirm_label: "保存",
                    hint: "",
                },
                name,
                error,
                |name| DialogAction::RenameProject {
                    project_id: project_id.clone(),
                    name,
                },
            )
        }
        DialogState::NewCanvas {
            project_id,
            name,
            error,
        } => {
            let project_id = project_id.clone();
            show_name_dialog(
                ctx,
                NameDialogSpec {
                    title: "新建画布",
                    label: "画布名称",
                    confirm_label: "创建",
                    hint: "画布名称",
                },
                name,
                error,
                |name| DialogAction::NewCanvas {
                    project_id: project_id.clone(),
                    name,
                },
            )
        }
        DialogState::RenameCanvas {
            project_id,
            canvas_id,
            name,
            error,
        } => {
            let project_id = project_id.clone();
            let canvas_id = canvas_id.clone();
            show_name_dialog(
                ctx,
                NameDialogSpec {
                    title: "重命名画布",
                    label: "画布名称",
                    confirm_label: "保存",
                    hint: "",
                },
                name,
                error,
                |name| DialogAction::RenameCanvas {
                    project_id: project_id.clone(),
                    canvas_id: canvas_id.clone(),
                    name,
                },
            )
        }
        DialogState::ConfirmRemove {
            kind,
            delete_files_armed,
            error,
        } => show_confirm_remove(ctx, kind, delete_files_armed, error),
    }
}

fn show_path_dialog(
    ctx: &egui::Context,
    title: &str,
    label: &str,
    confirm_label: &str,
    path: &mut String,
    error: &mut Option<String>,
    make_action: fn(PathBuf) -> DialogAction,
) -> DialogAction {
    let mut action = DialogAction::None;

    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_min_width(420.0);
            ui.label(RichText::new(label).color(theme::muted()).size(12.5));
            let response = ui.add(
                egui::TextEdit::singleline(path)
                    .desired_width(f32::INFINITY)
                    .hint_text("canvas.json"),
            );
            if response.changed() {
                *error = None;
            }
            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                action = make_action(PathBuf::from(path.trim()));
            }

            if let Some(message) = error.as_ref() {
                ui.add_space(4.0);
                ui.colored_label(theme::danger(), message);
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(confirm_label).clicked() {
                    action = make_action(PathBuf::from(path.trim()));
                }
                if ui.button("取消").clicked() {
                    action = DialogAction::Close;
                }
            });
        });

    action
}

fn show_new_project(
    ctx: &egui::Context,
    name: &mut String,
    path: &mut String,
    error: &mut Option<String>,
) -> DialogAction {
    let mut action = DialogAction::None;

    egui::Window::new("新建项目")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_min_width(420.0);

            ui.label(
                RichText::new("项目名称（可选）")
                    .color(theme::muted())
                    .size(12.5),
            );
            let name_response = ui.add(
                egui::TextEdit::singleline(name)
                    .desired_width(f32::INFINITY)
                    .hint_text("默认取目录名"),
            );
            if name_response.changed() {
                *error = None;
            }
            let mut submit = name_response.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter));

            ui.add_space(6.0);
            ui.label(
                RichText::new("项目目录路径")
                    .color(theme::muted())
                    .size(12.5),
            );
            let path_response = ui.add(
                egui::TextEdit::singleline(path)
                    .desired_width(f32::INFINITY)
                    .hint_text("/path/to/project"),
            );
            if path_response.changed() {
                *error = None;
            }
            submit |= path_response.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter));

            if let Some(message) = error.as_ref() {
                ui.add_space(4.0);
                ui.colored_label(theme::danger(), message);
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("创建").clicked() || submit {
                    action = DialogAction::NewProject {
                        name: name.trim().to_string(),
                        path: path.trim().to_string(),
                    };
                }
                if ui.button("取消").clicked() {
                    action = DialogAction::Close;
                }
            });
        });

    action
}

#[derive(Clone, Copy)]
struct NameDialogSpec {
    title: &'static str,
    label: &'static str,
    confirm_label: &'static str,
    hint: &'static str,
}

fn show_name_dialog<F>(
    ctx: &egui::Context,
    spec: NameDialogSpec,
    name: &mut String,
    error: &mut Option<String>,
    make_action: F,
) -> DialogAction
where
    F: Fn(String) -> DialogAction,
{
    let mut action = DialogAction::None;

    egui::Window::new(spec.title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_min_width(380.0);
            ui.label(RichText::new(spec.label).color(theme::muted()).size(12.5));
            let response = ui.add(
                egui::TextEdit::singleline(name)
                    .desired_width(f32::INFINITY)
                    .hint_text(spec.hint),
            );
            if response.changed() {
                *error = None;
            }
            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                action = make_action(name.trim().to_string());
            }

            if let Some(message) = error.as_ref() {
                ui.add_space(4.0);
                ui.colored_label(theme::danger(), message);
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(spec.confirm_label).clicked() {
                    action = make_action(name.trim().to_string());
                }
                if ui.button("取消").clicked() {
                    action = DialogAction::Close;
                }
            });
        });

    action
}

fn show_confirm_remove(
    ctx: &egui::Context,
    kind: &RemoveKind,
    delete_files_armed: &mut bool,
    error: &mut Option<String>,
) -> DialogAction {
    let mut action = DialogAction::None;
    let (title, subject) = match kind {
        RemoveKind::Project { name, .. } => (
            "移除项目",
            format!("确定从列表中移除项目「{name}」？"),
        ),
        RemoveKind::Canvas { name, .. } => (
            "移除画布",
            format!("确定从列表中移除画布「{name}」？"),
        ),
    };

    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_min_width(420.0);
            ui.add(
                egui::Label::new(RichText::new(subject).color(theme::text()).size(13.0)).wrap(),
            );
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new("默认只从列表移除，不删除磁盘上的画布文件。")
                        .color(theme::muted())
                        .size(12.0),
                )
                .wrap(),
            );

            if *delete_files_armed {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "再次点击“移除并删除文件”将删除数据目录 projects 下的对应画布文件，且不可恢复。",
                        )
                        .color(theme::danger())
                        .size(12.0),
                    )
                    .wrap(),
                );
            }

            if let Some(message) = error.as_ref() {
                ui.add_space(4.0);
                ui.colored_label(theme::danger(), message);
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let keep_button = egui::Button::new(
                    RichText::new("仅从列表移除")
                        .strong()
                        .color(theme::on_primary())
                        .size(12.5),
                )
                .fill(theme::primary())
                .stroke(Stroke::NONE);
                if ui.add(keep_button).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    action = remove_action(kind, false);
                }

                let delete_button = if *delete_files_armed {
                    egui::Button::new(
                        RichText::new("移除并删除文件")
                            .strong()
                            .color(theme::badge_text())
                            .size(12.5),
                    )
                    .fill(theme::danger())
                    .stroke(Stroke::new(1.0, theme::danger()))
                } else {
                    egui::Button::new(
                        RichText::new("移除并删除文件")
                            .color(theme::danger())
                            .size(12.5),
                    )
                    .fill(theme::surface_2())
                    .stroke(Stroke::new(1.0, theme::danger()))
                };
                if ui.add(delete_button).clicked() {
                    if *delete_files_armed {
                        action = remove_action(kind, true);
                    } else {
                        *delete_files_armed = true;
                        *error = None;
                    }
                }

                if ui.button("取消").clicked() {
                    action = DialogAction::Close;
                }
            });
        });

    action
}

fn remove_action(kind: &RemoveKind, delete_files: bool) -> DialogAction {
    match kind {
        RemoveKind::Project { project_id, .. } => DialogAction::RemoveProject {
            project_id: project_id.clone(),
            delete_files,
        },
        RemoveKind::Canvas {
            project_id,
            canvas_id,
            ..
        } => DialogAction::RemoveCanvas {
            project_id: project_id.clone(),
            canvas_id: canvas_id.clone(),
            delete_files,
        },
    }
}

fn show_export(
    ctx: &egui::Context,
    kind: DiagramKind,
    text: &str,
    feedback: &mut Option<Feedback>,
) -> DialogAction {
    let mut action = DialogAction::None;

    egui::Window::new("导出 Mermaid")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_min_width(560.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("当前图表：").color(theme::muted()).size(12.5));
                ui.label(RichText::new(diagram_kind_label(kind)).strong().size(12.5));
            });
            ui.add_space(4.0);

            let mut read_only = text;
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut read_only)
                            .code_editor()
                            .desired_width(560.0)
                            .desired_rows(14),
                    );
                });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("复制").clicked() {
                    ui.ctx().copy_text(text.to_owned());
                    *feedback = Some(Feedback {
                        message: "已复制".to_string(),
                        error: false,
                    });
                }
                if ui.button("保存为 .mmd").clicked() {
                    action = DialogAction::SaveMermaid {
                        kind,
                        text: text.to_owned(),
                    };
                }
                if ui.button("关闭").clicked() {
                    action = DialogAction::Close;
                }
            });

            if let Some(feedback) = feedback.as_ref() {
                ui.add_space(4.0);
                let color = if feedback.error {
                    theme::danger()
                } else {
                    theme::success()
                };
                ui.colored_label(color, &feedback.message);
            }
        });

    action
}
