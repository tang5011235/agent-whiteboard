use std::path::Path;

use canvas_ir::AgentProjectMode;
use eframe::egui;
use egui::{RichText, Stroke};

use crate::theme;

pub enum SettingsAction {
    None,
    Close,
    SetAgentProjectMode(AgentProjectMode),
}

pub fn show(
    ctx: &egui::Context,
    mode: AgentProjectMode,
    data_dir: &Path,
    workspace_file: &Path,
    mcp_endpoint_text: &str,
) -> SettingsAction {
    let mut action = SettingsAction::None;

    egui::Window::new("设置中心")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_min_width(460.0);

            ui.label(
                RichText::new("Agent 申请新项目")
                    .strong()
                    .color(theme::text())
                    .size(13.5),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for option in [AgentProjectMode::Approval, AgentProjectMode::Direct] {
                    let selected = mode == option;
                    let button = egui::Button::selectable(
                        selected,
                        RichText::new(option.label()).size(12.5),
                    )
                    .min_size(egui::vec2(96.0, 28.0));
                    if ui.add(button).clicked() && !selected {
                        action = SettingsAction::SetAgentProjectMode(option);
                    }
                }
            });
            ui.add_space(6.0);
            let description = match mode {
                AgentProjectMode::Approval => {
                    "Agent 调用 request_add_project 后，在左侧项目栏生成待审批申请，人点同意后才创建项目与主画布。"
                }
                AgentProjectMode::Direct => {
                    "Agent 调用 request_add_project 时立即创建项目与主画布，并自动切换过去（仍按目录路径去重）。"
                }
            };
            ui.add(
                egui::Label::new(
                    RichText::new(description)
                        .color(theme::muted())
                        .size(12.0),
                )
                .wrap(),
            );

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            ui.label(
                RichText::new("只读信息")
                    .strong()
                    .color(theme::text())
                    .size(13.5),
            );
            ui.add_space(4.0);

            let data_dir_text = data_dir.display().to_string();
            let workspace_file_text = workspace_file.display().to_string();
            readonly_field(ui, "工作区数据目录", &data_dir_text, 1);
            readonly_field(ui, "工作区索引文件", &workspace_file_text, 1);
            readonly_field(
                ui,
                "MCP 端点",
                mcp_endpoint_text,
                mcp_endpoint_text.lines().count().max(1),
            );

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let close = egui::Button::new(
                    RichText::new("关闭")
                        .strong()
                        .color(theme::on_primary())
                        .size(12.5),
                )
                .fill(theme::primary())
                .stroke(Stroke::NONE);
                if ui.add(close).clicked() {
                    action = SettingsAction::Close;
                }
            });
        });

    action
}

fn readonly_field(ui: &mut egui::Ui, label: &str, value: &str, rows: usize) {
    ui.label(RichText::new(label).color(theme::muted()).size(11.5));
    let mut read_only = value;
    ui.add(
        egui::TextEdit::multiline(&mut read_only)
            .code_editor()
            .desired_width(f32::INFINITY)
            .desired_rows(rows.max(1)),
    );
    ui.add_space(4.0);
}
