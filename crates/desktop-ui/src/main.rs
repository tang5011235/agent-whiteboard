mod app;
mod dialogs;
mod fonts;
mod flowchart_view;
mod inspector;
mod project_panel;
mod sequence_view;
mod settings_center;
mod theme;
mod viewport;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 640.0])
            .with_title("Agent Whiteboard"),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "Agent Whiteboard",
        options,
        Box::new(|cc| Ok(Box::new(app::WhiteboardApp::new(cc)))),
    )
}
