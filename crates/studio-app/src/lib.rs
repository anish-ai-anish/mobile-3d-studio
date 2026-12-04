//! Touch-first egui shell for a lightweight 3D sculpting studio.
//!
//! This crate deliberately owns only editor presentation and interaction state. A renderer
//! can consume [`StudioApp::mesh`] and the selected display settings in a host application.

use egui::{
    Align, Color32, Context, Event, FontId, Layout, Pos2, Rect, Response, RichText, Sense, Stroke,
    TouchPhase, Vec2,
};
use std::collections::HashSet;
use studio_geometry::{
    cube,
    history::UndoStack,
    operations::{decimate_to_triangles, laplacian_smooth, subdivide_once},
    primitives::*,
    sculpt::{apply_brush, Brush, StrokeSample, Symmetry},
    uv_sphere, Mesh, Vec3,
};

/// Viewport display mode. These are renderer-facing presentation preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShadingMode {
    #[default]
    Solid,
    Matcap,
    Wireframe,
}

/// Top-level interaction mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Sculpt,
    View,
}

/// Persistent UI and geometry state for the editor shell.
pub struct StudioApp {
    mesh: Mesh,
    history: UndoStack,
    pub brush: Brush,
    pub symmetry: Symmetry,
    pub shading: ShadingMode,
    pub tool: Tool,
    pub brush_radius: f32,
    pub strength: f32,
    pub viewport_zoom: f32,
    camera_orbit: Vec2,
    camera_pan: Vec2,
    pub status: String,
    drag_origin: Option<Pos2>,
    active_touches: HashSet<(u64, u64)>,
    touch_start: Option<f64>,
    touch_peak: usize,
    touch_moved: bool,
}

impl Default for StudioApp {
    fn default() -> Self {
        Self::new()
    }
}

impl StudioApp {
    pub fn new() -> Self {
        Self {
            mesh: uv_sphere(32, 16).expect("valid default sphere"),
            history: UndoStack::default(),
            brush: Brush::Clay,
            symmetry: Symmetry::default(),
            shading: ShadingMode::Solid,
            tool: Tool::Sculpt,
            brush_radius: 0.28,
            strength: 0.55,
            viewport_zoom: 1.0,
            camera_orbit: Vec2::ZERO,
            camera_pan: Vec2::ZERO,
            status: "Ready · Sphere".into(),
            drag_origin: None,
            active_touches: HashSet::new(),
            touch_start: None,
            touch_peak: 0,
            touch_moved: false,
        }
    }

    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Apply a sampled sculpt interaction and record its sparse geometry delta.
    pub fn sculpt_sample(&mut self, sample: StrokeSample) -> Result<usize, String> {
        let delta = apply_brush(&mut self.mesh, sample, self.brush, self.symmetry)
            .map_err(|e| format!("Brush failed: {e:?}"))?;
        let changed = delta.changes.len();
        self.history
            .record_applied(&mut self.mesh, delta)
            .map_err(|e| format!("History limit: {e:?}"))?;
        self.status = if changed == 0 {
            "No vertices affected".into()
        } else {
            format!("Sculpted · {changed} vertices")
        };
        Ok(changed)
    }

    fn undo(&mut self) {
        match self.history.undo(&mut self.mesh) {
            Ok(true) => self.status = "Undo".into(),
            Ok(false) => self.status = "Nothing to undo".into(),
            Err(e) => self.status = format!("Undo failed: {e:?}"),
        }
    }
    fn redo(&mut self) {
        match self.history.redo(&mut self.mesh) {
            Ok(true) => self.status = "Redo".into(),
            Ok(false) => self.status = "Nothing to redo".into(),
            Err(e) => self.status = format!("Redo failed: {e:?}"),
        }
    }
    fn primitive(&mut self, name: &str) {
        self.mesh = match name {
            "Cube" => cube(),
            "Cylinder" => cylinder(32).expect("valid cylinder"),
            "Torus" => torus(32, 16, 0.25).expect("valid torus"),
            _ => uv_sphere(32, 16).expect("valid sphere"),
        };
        // A primitive replacement changes topology, so stale sparse vertex deltas are not safe.
        self.history = UndoStack::default();
        self.status = format!("Added {name}");
    }

    fn subdivide(&mut self) {
        match subdivide_once(&mut self.mesh, 250_000) {
            Ok(()) => {
                self.history = UndoStack::default();
                self.status = "Subdivision complete".into();
            }
            Err(error) => self.status = format!("Subdivision refused: {error:?}"),
        }
    }

    fn smooth_mesh(&mut self) {
        match laplacian_smooth(&mut self.mesh, 1, 0.15) {
            Ok(()) => {
                self.history = UndoStack::default();
                self.status = "Mesh smoothed".into();
            }
            Err(error) => self.status = format!("Smoothing failed: {error:?}"),
        }
    }

    /// Render the complete editor shell into a host egui context.
    pub fn ui(&mut self, ctx: &Context) {
        self.handle_touch_gestures(ctx);
        set_dark_style(ctx);
        egui::TopBottomPanel::top("topbar").exact_height(48.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(
                    RichText::new("◈  FORMA")
                        .strong()
                        .size(17.0)
                        .color(Color32::from_rgb(104, 197, 255)),
                );
                ui.separator();
                if ui.selectable_label(self.tool == Tool::Sculpt, "✳  Sculpt").clicked() {
                    self.tool = Tool::Sculpt;
                }
                if ui.selectable_label(self.tool == Tool::View, "⌖  Orbit").clicked() {
                    self.tool = Tool::View;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.menu_button("⋯", |ui| {
                        if ui.button("New sphere").clicked() {
                            self.primitive("Sphere");
                            ui.close_menu();
                        }
                        if ui.button("New cube").clicked() {
                            self.primitive("Cube");
                            ui.close_menu();
                        }
                        if ui.button("New cylinder").clicked() {
                            self.primitive("Cylinder");
                            ui.close_menu();
                        }
                        if ui.button("New torus").clicked() {
                            self.primitive("Torus");
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.label("Studio shell · geometry API connected");
                    });
                    let redo = ui.add_enabled(self.can_redo(), egui::Button::new("↷ Redo"));
                    if redo.clicked() {
                        self.redo();
                    }
                    let undo = ui.add_enabled(self.can_undo(), egui::Button::new("↶ Undo"));
                    if undo.clicked() {
                        self.undo();
                    }
                });
            });
        });

        egui::TopBottomPanel::bottom("tool_dock").exact_height(66.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new("TOOLS").small().strong().color(Color32::GRAY));
                ui.separator();
                for (label, brush) in [
                    ("Clay", Brush::Clay),
                    ("Smooth", Brush::Smooth),
                    ("Inflate", Brush::Inflate),
                    ("Grab", Brush::Grab),
                    ("Flatten", Brush::Flatten),
                    ("Pinch", Brush::Pinch),
                ] {
                    if ui.selectable_label(self.brush == brush, label).clicked() {
                        self.brush = brush;
                        self.tool = Tool::Sculpt;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} verts", self.mesh.positions.len()))
                            .monospace()
                            .color(Color32::GRAY),
                    );
                });
            });
        });

        egui::SidePanel::left("inspector").resizable(false).default_width(208.0).show(ctx, |ui| {
            ui.add_space(8.0);
            section_title(ui, "BRUSH SETTINGS");
            ui.add_space(6.0);
            ui.label("Radius");
            ui.add(
                egui::Slider::new(&mut self.brush_radius, 0.03..=1.5).show_value(true).suffix(" m"),
            );
            ui.add_space(5.0);
            ui.label("Strength");
            ui.add(egui::Slider::new(&mut self.strength, 0.01..=1.0).show_value(true));
            ui.add_space(14.0);
            section_title(ui, "SYMMETRY");
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                axis_toggle(ui, "X", &mut self.symmetry.x, Color32::from_rgb(255, 102, 102));
                axis_toggle(ui, "Y", &mut self.symmetry.y, Color32::from_rgb(121, 221, 147));
                axis_toggle(ui, "Z", &mut self.symmetry.z, Color32::from_rgb(105, 166, 255));
            });
            ui.add_space(14.0);
            section_title(ui, "SHADING");
            ui.add_space(5.0);
            egui::ComboBox::from_id_salt("shading_mode")
                .selected_text(match self.shading {
                    ShadingMode::Solid => "Solid",
                    ShadingMode::Matcap => "Matcap",
                    ShadingMode::Wireframe => "Wireframe",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.shading, ShadingMode::Solid, "Solid");
                    ui.selectable_value(&mut self.shading, ShadingMode::Matcap, "Matcap");
                    ui.selectable_value(&mut self.shading, ShadingMode::Wireframe, "Wireframe");
                });
            ui.add_space(14.0);
            section_title(ui, "ADD PRIMITIVE");
            ui.add_space(6.0);
            if ui.button("＋  UV Sphere").clicked() {
                self.primitive("Sphere");
            }
            if ui.button("＋  Cube").clicked() {
                self.primitive("Cube");
            }
            if ui.button("＋  Cylinder").clicked() {
                self.primitive("Cylinder");
            }
            if ui.button("＋  Torus").clicked() {
                self.primitive("Torus");
            }
            ui.add_space(14.0);
            section_title(ui, "MESH OPERATIONS");
            ui.add_space(6.0);
            if ui.button("Subdivide once").clicked() {
                self.subdivide();
            }
            if ui.button("Laplacian smooth").clicked() {
                self.smooth_mesh();
            }
            if ui.button("Decimate to 10k faces").clicked() {
                match decimate_to_triangles(&mut self.mesh, 10_000) {
                    Ok(()) => {
                        self.history = UndoStack::default();
                        self.status = "Decimated to mobile budget".into();
                    }
                    Err(error) => self.status = format!("Decimation failed: {error:?}"),
                }
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("VIEWPORT").small().strong().color(Color32::GRAY));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("−").clicked() {
                        self.viewport_zoom = (self.viewport_zoom / 1.12).max(0.35);
                    }
                    ui.label(format!("{:0.0}%", self.viewport_zoom * 100.0));
                    if ui.small_button("＋").clicked() {
                        self.viewport_zoom = (self.viewport_zoom * 1.12).min(3.0);
                    }
                });
            });
            ui.add_space(4.0);
            let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
            self.paint_viewport(ui, rect, &response);
            self.handle_viewport_input(ctx, rect, &response);
            ui.painter().text(
                Pos2::new(rect.left() + 12.0, rect.bottom() - 16.0),
                egui::Align2::LEFT_BOTTOM,
                &self.status,
                FontId::proportional(11.0),
                Color32::from_gray(145),
            );
        });
    }

    fn paint_viewport(&self, ui: &egui::Ui, rect: Rect, response: &Response) {
        let p = ui.painter();
        p.rect_filled(rect, 12.0, Color32::from_rgb(22, 25, 32));
        p.rect_stroke(rect, 12.0, Stroke::new(1.0_f32, Color32::from_rgb(46, 51, 62)));
        let center = rect.center() + Vec2::new(0.0, -8.0) + self.camera_pan;
        let radius = (rect.height().min(rect.width()) * 0.235 * self.viewport_zoom)
            .min(rect.height() * 0.39);
        // A lightweight shaded mesh preview keeps the shell useful before a host GPU renderer exists.
        let mut points: Vec<_> = self
            .mesh
            .positions
            .iter()
            .map(|v| project(*v, center, radius, self.camera_orbit))
            .collect();
        if points.is_empty() {
            points.push(center);
        }
        let base = match self.shading {
            ShadingMode::Matcap => Color32::from_rgb(99, 163, 194),
            _ => Color32::from_rgb(81, 111, 145),
        };
        // The UI-only fallback preview is deliberately bounded; production mesh rendering
        // is delegated to the native GPU backend rather than submitting every face to egui.
        let stride = (self.mesh.triangles.len() / 1500).max(1);
        for tri in self.mesh.triangles.iter().step_by(stride) {
            let [a, b, c] = tri.0.map(|i| i as usize);
            if a >= points.len() || b >= points.len() || c >= points.len() {
                continue;
            }
            let pa = points[a];
            let pb = points[b];
            let pc = points[c];
            let depth = (rotated(self.mesh.positions[a], self.camera_orbit).z
                + rotated(self.mesh.positions[b], self.camera_orbit).z
                + rotated(self.mesh.positions[c], self.camera_orbit).z)
                / 3.0;
            let factor = (0.72 + depth * 0.18).clamp(0.45, 1.0);
            let color = Color32::from_rgb(
                (base.r() as f32 * factor) as u8,
                (base.g() as f32 * factor) as u8,
                (base.b() as f32 * factor) as u8,
            );
            p.add(egui::Shape::convex_polygon(
                vec![pa, pb, pc],
                color,
                Stroke::new(0.35_f32, Color32::from_rgb(48, 64, 82)),
            ));
            if self.shading == ShadingMode::Wireframe {
                p.line_segment([pa, pb], Stroke::new(0.55_f32, Color32::from_rgb(166, 194, 216)));
                p.line_segment([pb, pc], Stroke::new(0.55_f32, Color32::from_rgb(166, 194, 216)));
                p.line_segment([pc, pa], Stroke::new(0.55_f32, Color32::from_rgb(166, 194, 216)));
            }
        }
        // Ground grid and axis gizmo.
        for offset in -5..=5 {
            let t = offset as f32 * 22.0;
            p.line_segment(
                [
                    Pos2::new(center.x - 128.0, center.y + radius * 0.73 + t * 0.18),
                    Pos2::new(center.x + 128.0, center.y + radius * 0.73 + t * 0.18),
                ],
                Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(
                        92,
                        101,
                        117,
                        if offset == 0 { 75 } else { 30 },
                    ),
                ),
            );
        }
        let axis = Pos2::new(rect.left() + 31.0, rect.top() + 32.0);
        for (end, color, label) in [
            (axis + Vec2::new(20.0, 0.0), Color32::from_rgb(255, 102, 102), "X"),
            (axis + Vec2::new(0.0, -20.0), Color32::from_rgb(121, 221, 147), "Y"),
            (axis + Vec2::new(-12.0, 12.0), Color32::from_rgb(105, 166, 255), "Z"),
        ] {
            p.line_segment([axis, end], Stroke::new(2.0_f32, color));
            p.text(end, egui::Align2::CENTER_CENTER, label, FontId::proportional(10.0), color);
        }
        if response.hovered() {
            if let Some(pos) = response.hover_pos() {
                p.circle_stroke(
                    pos,
                    self.brush_radius * radius,
                    Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(119, 198, 255, 190)),
                );
            }
        }
    }

    fn handle_viewport_input(&mut self, ctx: &Context, rect: Rect, response: &Response) {
        if let Some(gesture) = ctx.multi_touch() {
            self.viewport_zoom = (self.viewport_zoom * gesture.zoom_delta).clamp(0.35, 3.0);
            self.camera_pan += gesture.translation_delta;
            self.drag_origin = None;
            ctx.request_repaint();
            return;
        }
        if !response.dragged() {
            self.drag_origin = None;
            return;
        }
        let Some(pos) = response.interact_pointer_pos() else {
            return;
        };
        let previous = self.drag_origin.replace(pos).unwrap_or(pos);
        let picked = self.surface_pick(pos, rect);
        if self.tool == Tool::View || picked.is_none() {
            let motion = pos - previous;
            self.camera_orbit.x += motion.x * 0.008;
            self.camera_orbit.y = (self.camera_orbit.y + motion.y * 0.008).clamp(-1.35, 1.35);
            ctx.request_repaint();
            return;
        }
        let sample = StrokeSample {
            center: picked.unwrap(),
            grab_delta: Vec3::new(
                (pos.x - previous.x) / (rect.width() * 0.28),
                -(pos.y - previous.y) / (rect.height() * 0.28),
                0.0,
            ),
            radius: self.brush_radius,
            strength: self.strength,
            pressure: 1.0,
            velocity: ((pos - previous).length() / 40.0).clamp(0.0, 1.0),
        };
        if let Err(error) = self.sculpt_sample(sample) {
            self.status = error;
        }
        ctx.request_repaint();
    }

    fn handle_touch_gestures(&mut self, ctx: &Context) {
        let (events, time) = ctx.input(|input| (input.events.clone(), input.time));
        for event in events {
            if let Event::Touch { device_id, id, phase, .. } = event {
                let key = (device_id.0, id.0);
                match phase {
                    TouchPhase::Start => {
                        if self.active_touches.is_empty() {
                            self.touch_start = Some(time);
                            self.touch_peak = 0;
                            self.touch_moved = false;
                        }
                        self.active_touches.insert(key);
                        self.touch_peak = self.touch_peak.max(self.active_touches.len());
                    }
                    TouchPhase::Move => self.touch_moved = true,
                    TouchPhase::End | TouchPhase::Cancel => {
                        if phase == TouchPhase::Cancel {
                            self.touch_moved = true;
                        }
                        self.active_touches.remove(&key);
                        if self.active_touches.is_empty() {
                            let elapsed = self.touch_start.map(|start| time - start).unwrap_or(1.0);
                            if !self.touch_moved && elapsed <= 0.30 {
                                match self.touch_peak {
                                    2 => self.undo(),
                                    3 => self.redo(),
                                    _ => {}
                                }
                            }
                            self.touch_start = None;
                            self.touch_peak = 0;
                        }
                    }
                }
            }
        }
    }

    fn surface_pick(&self, pointer: Pos2, rect: Rect) -> Option<Vec3> {
        let center = rect.center() + Vec2::new(0.0, -8.0) + self.camera_pan;
        let radius = (rect.height().min(rect.width()) * 0.235 * self.viewport_zoom)
            .min(rect.height() * 0.39);
        let mut best: Option<(f32, f32, Vec3)> = None;
        for &position in &self.mesh.positions {
            let projected = project(position, center, radius, self.camera_orbit);
            let distance = projected.distance_sq(pointer);
            let depth = rotated(position, self.camera_orbit).z;
            if best.is_none_or(|(best_distance, best_depth, _)| {
                distance < best_distance || (distance == best_distance && depth > best_depth)
            }) {
                best = Some((distance, depth, position));
            }
        }
        best.filter(|(distance, _, _)| *distance <= (radius * 0.18).powi(2)).map(|(_, _, p)| p)
    }
}

fn project(v: Vec3, center: Pos2, radius: f32, orbit: Vec2) -> Pos2 {
    // Isometric projection used only for the shell preview, not as a substitute for a GPU renderer.
    let v = rotated(v, orbit);
    Pos2::new(center.x + (v.x - v.z * 0.45) * radius, center.y - (v.y - v.z * 0.28) * radius)
}
fn rotated(v: Vec3, orbit: Vec2) -> Vec3 {
    let (sin_yaw, cos_yaw) = orbit.x.sin_cos();
    let yawed = Vec3::new(v.x * cos_yaw + v.z * sin_yaw, v.y, -v.x * sin_yaw + v.z * cos_yaw);
    let (sin_pitch, cos_pitch) = orbit.y.sin_cos();
    Vec3::new(
        yawed.x,
        yawed.y * cos_pitch - yawed.z * sin_pitch,
        yawed.y * sin_pitch + yawed.z * cos_pitch,
    )
}
fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(10.0).strong().color(Color32::from_rgb(137, 148, 167)));
}
fn axis_toggle(ui: &mut egui::Ui, axis: &str, value: &mut bool, color: Color32) {
    let text =
        RichText::new(axis).strong().color(if *value { color } else { Color32::from_gray(130) });
    if ui.add_sized([48.0, 30.0], egui::SelectableLabel::new(*value, text)).clicked() {
        *value = !*value;
    }
}

fn set_dark_style(ctx: &Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.panel_fill = Color32::from_rgb(27, 30, 38);
    style.visuals.window_fill = Color32::from_rgb(27, 30, 38);
    style.visuals.extreme_bg_color = Color32::from_rgb(18, 20, 26);
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(39, 43, 53);
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(52, 62, 77);
    style.visuals.widgets.active.bg_fill = Color32::from_rgb(46, 106, 145);
    style.spacing.item_spacing = Vec2::new(8.0, 7.0);
    ctx.set_style(style);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_sculpt_edit_round_trips_through_history() {
        let mut app = StudioApp::new();
        let before = app.mesh.positions.clone();
        let sample = StrokeSample {
            center: Vec3::new(0.0, 1.0, 0.0),
            grab_delta: Vec3::ZERO,
            radius: 0.8,
            strength: 0.9,
            pressure: 1.0,
            velocity: 0.0,
        };
        app.sculpt_sample(sample).unwrap();
        let after = app.mesh.positions.clone();
        assert_ne!(before, after);
        app.undo();
        assert_eq!(app.mesh.positions, before);
        app.redo();
        assert_eq!(app.mesh.positions, after);
    }

    #[test]
    fn primitive_change_clears_incompatible_history() {
        let mut app = StudioApp::new();
        app.primitive("Torus");
        assert!(app.mesh.validate().is_ok());
        assert_eq!(app.mesh.triangles.len(), 32 * 16 * 2);
        assert!(!app.can_undo());
    }
}
