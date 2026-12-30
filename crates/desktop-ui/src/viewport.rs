use egui::{Pos2, Vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub pan: Vec2,
    pub zoom: f32,
    pub origin: Vec2,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: 1.0,
            origin: Vec2::ZERO,
        }
    }
}

impl Viewport {
    pub fn set_origin(&mut self, origin: Pos2) {
        self.origin = origin.to_vec2();
    }

    pub fn world_to_screen(&self, p: Pos2) -> Pos2 {
        Pos2::new(
            p.x * self.zoom + self.pan.x + self.origin.x,
            p.y * self.zoom + self.pan.y + self.origin.y,
        )
    }

    pub fn screen_to_world(&self, p: Pos2) -> Pos2 {
        Pos2::new(
            (p.x - self.origin.x - self.pan.x) / self.zoom,
            (p.y - self.origin.y - self.pan.y) / self.zoom,
        )
    }

    pub fn pan_by(&mut self, delta: Vec2) {
        self.pan += delta;
    }

    /// Zoom to `new_zoom`, keeping the world point under `screen_point` fixed.
    pub fn zoom_at(&mut self, screen_point: Pos2, new_zoom: f32) {
        let world = self.screen_to_world(screen_point);
        self.zoom = new_zoom;
        self.pan = Vec2::new(
            screen_point.x - self.origin.x - world.x * new_zoom,
            screen_point.y - self.origin.y - world.y * new_zoom,
        );
    }
}
