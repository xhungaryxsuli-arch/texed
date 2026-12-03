//! A szerkesztő felülete. Elrendezés: fent eszköztár, balra textúrák, blokkok és entitások. Textúra-módban
//! középen a vászon, jobbra a rétegek/tulajdonságok és a 3D előnézet; entitás-módban (az „Entitások”
//! fül) középen a 3D modell, jobbra a részek, alul az animációs idővonal (`entity`).
//!
//! Minden módosítás közvetlenül a `Project::content`-en történik; a képkocka végén a `track_changes`
//! veti össze az előző állapottal (visszavonás, újrarajzolás, mentetlen jelzés).

mod anim;
mod canvas;
mod entity;
mod inspector;
mod palette;
mod preview_panel;
mod sidebar;
mod tools;

use crate::doc::history::History;
use crate::doc::palette::Palettes;
use crate::doc::project::{Content, Project};
use crate::doc::shape::Shape;
use canvas::{Canvas, ViewMode};
use tools::{Tool, ToolState};

pub struct App {
    project: Project,
    history: History,
    /// A változás előtti állapot, amíg az egér lent van (egy húzás = egy visszavonási lépés).
    pending: Option<Content>,
    /// Minden tartalmi változásnál nő; ebből tudják a gyorsítótárak, hogy újra kell számolni.
    revision: u64,
    unsaved: bool,

    /// A szerkesztett textúra indexe.
    current: Option<usize>,
    /// Kijelölt alakzat a szerkesztett textúrában.
    selected: Option<usize>,
    tool: Tool,
    tools: ToolState,
    canvas: Canvas,
    sidebar: sidebar::State,
    preview: preview_panel::State,
    /// Az új alakzatok színe (az utoljára választott).
    paint: [u8; 4],
    /// Globális színpaletták (saját fájl, nem része a visszavonásnak).
    palettes: Palettes,
    palette: palette::State,
    /// Textúra átméretezésekor az alakzatok nyúljanak-e (különben a vászon bővül).
    resize_stretch: bool,
    entity: entity::State,
    /// A textúra-animáció szerkesztésének állapota.
    anim: anim::State,
    status: String,
}

impl App {
    pub fn new(project: Project, warnings: Vec<String>) -> Self {
        let current = (!project.content.textures.is_empty()).then_some(0);
        let entity = (!project.content.entities.is_empty()).then_some(0);
        let (palettes, palette_error) = Palettes::load(&project.assets);
        let mut warnings = warnings;
        warnings.extend(palette_error);
        let status = if warnings.is_empty() { String::new() } else { format!("figyelem: {}", warnings.join("; ")) };
        Self {
            project,
            history: History::default(),
            pending: None,
            revision: 0,
            unsaved: false,
            current,
            selected: None,
            tool: Tool::Select,
            tools: ToolState::default(),
            canvas: Canvas::default(),
            sidebar: sidebar::State::default(),
            preview: preview_panel::State::default(),
            paint: [150, 150, 150, 255],
            palettes,
            palette: palette::State::default(),
            resize_stretch: true,
            entity: entity::State { current: entity, ..Default::default() },
            anim: anim::State::default(),
            status,
        }
    }

    fn shapes(&self) -> Option<&Vec<Shape>> {
        self.current.map(|i| &self.project.content.textures[i].tex.shapes)
    }

    fn shapes_mut(&mut self) -> Option<&mut Vec<Shape>> {
        self.current.map(|i| &mut self.project.content.textures[i].tex.shapes)
    }

    fn select_texture(&mut self, index: Option<usize>) {
        if self.current != index {
            self.current = index;
            self.selected = None;
            self.tools.reset();
            self.canvas.fit_next_frame();
        }
    }

    fn save(&mut self) {
        match self.project.save() {
            Ok(report) => {
                self.status = report;
                self.unsaved = false;
            }
            Err(e) => self.status = e,
        }
    }

    fn undo(&mut self, redo: bool) {
        let done = if redo { self.history.redo(&mut self.project.content) } else { self.history.undo(&mut self.project.content) };
        if done {
            self.after_external_change();
        }
    }

    /// Visszavonás után a kijelölések érvénytelenek lehetnek.
    fn after_external_change(&mut self) {
        let count = self.project.content.textures.len();
        self.current = self.current.filter(|&i| i < count).or((count > 0).then_some(0));
        let shapes = self.shapes().map_or(0, Vec::len);
        self.selected = self.selected.filter(|&i| i < shapes);
        self.tools.reset();
        let entities = self.project.content.entities.len();
        if self.entity.current.is_some_and(|i| i >= entities) {
            self.entity.select_entity((entities > 0).then_some(0));
        }
        let model = self.entity.current.map(|i| self.project.content.entities[i].model.clone());
        self.entity.clamp(model.as_ref());
        self.revision += 1;
        self.unsaved = true;
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        let (save, undo, redo, redo2) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::S),
                i.consume_key(Modifiers::COMMAND, Key::Z),
                i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z),
                i.consume_key(Modifiers::COMMAND, Key::Y),
            )
        });
        if save {
            self.save();
        }
        if redo || redo2 {
            self.undo(true);
        } else if undo {
            self.undo(false);
        }
        // Eszközök betűvel, ha nem szövegmezőbe gépelünk (entitás-módban a 3D nézet a saját betűit kezeli).
        if !ctx.egui_wants_keyboard_input() && !self.sidebar.is_entities() {
            for tool in Tool::ALL {
                if ctx.input(|i| i.key_pressed(tool.key()) && i.modifiers.is_none()) {
                    self.tool = tool;
                    self.tools.reset();
                }
            }
        }
    }

    fn track_changes(&mut self, before: Content, ctx: &egui::Context) {
        if self.project.content != before {
            self.revision += 1;
            self.unsaved = true;
            self.pending.get_or_insert(before);
        }
        if !ctx.input(|i| i.pointer.any_down())
            && let Some(before) = self.pending.take()
        {
            self.history.push(&before);
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let label = if self.unsaved { "💾 Mentés + export *" } else { "💾 Mentés + export" };
            if ui.button(label).on_hover_text("Ctrl+S: források, atlaszok és blocks.txt").clicked() {
                self.save();
            }
            if ui.button("⟲").on_hover_text("Visszavonás (Ctrl+Z)").clicked() {
                self.undo(false);
            }
            if ui.button("⟳").on_hover_text("Újra (Ctrl+Y)").clicked() {
                self.undo(true);
            }
            ui.separator();
            if self.sidebar.is_entities() {
                self.entity_toolbar(ui);
                return;
            }
            for tool in Tool::ALL {
                let text = format!("{} ({:?})", tool.name(), tool.key());
                if ui.selectable_label(self.tool == tool, text).on_hover_text(tool.help()).clicked() {
                    self.tool = tool;
                    self.tools.reset();
                }
            }
            ui.separator();
            ui.label("Szín").on_hover_text("Az új alakzatok színe; kattintásra színválasztó palettákkal");
            let paint = self.paint;
            if let Some(c) = palette::color_button(self, ui, "paint", paint) {
                self.paint = c;
            }
            ui.separator();
            for mode in ViewMode::ALL {
                ui.selectable_value(&mut self.canvas.mode, mode, mode.name());
            }
            ui.separator();
            ui.checkbox(&mut self.canvas.smooth, "Vektor").on_hover_text("8x felbontás; kikapcsolva a játék pixelei");
            ui.checkbox(&mut self.canvas.grid, "Rács");
            ui.checkbox(&mut self.canvas.tiled, "Ismétlés").on_hover_text("A szomszédos csempék halványan");
            egui::ComboBox::from_id_salt("snap")
                .selected_text(format!("illesztés: {}", snap_name(self.tools.snap)))
                .show_ui(ui, |ui| {
                    for step in [0.0, 0.25, 0.5, 1.0, 2.0, 4.0] {
                        ui.selectable_value(&mut self.tools.snap, step, snap_name(step));
                    }
                });
        });
    }
}

impl App {
    /// Entitás-módban: gizmó, illesztés, a szín (az új textúrákhoz).
    fn entity_toolbar(&mut self, ui: &mut egui::Ui) {
        let e = &mut self.entity;
        ui.selectable_value(&mut e.gizmo, entity::Gizmo::Move, "Mozgatás (G)");
        ui.selectable_value(&mut e.gizmo, entity::Gizmo::Rotate, "Forgatás (R)");
        ui.separator();
        egui::ComboBox::from_id_salt("entity_snap").selected_text(format!("illesztés: {}", if e.snap == 0.0 { "nincs".into() } else { format!("{} egység", e.snap) })).show_ui(ui, |ui| {
            for step in [0.0, 0.25, 0.5, 1.0, 2.0, 4.0] {
                ui.selectable_value(&mut e.snap, step, if step == 0.0 { "nincs".into() } else { format!("{step} egység") });
            }
        });
        egui::ComboBox::from_id_salt("entity_angle").selected_text(format!("szög: {}°", e.angle_snap)).show_ui(ui, |ui| {
            for step in [0.0, 1.0, 5.0, 15.0, 45.0] {
                ui.selectable_value(&mut e.angle_snap, step, format!("{step}°"));
            }
        });
        if ui.button("Nézet alaphelyzet").clicked() {
            e.view = Default::default();
        }
        ui.separator();
        ui.label("Szín").on_hover_text("Az új (generált) textúrák alapszíne");
        let paint = self.paint;
        if let Some(c) = palette::color_button(self, ui, "paint", paint) {
            self.paint = c;
        }
    }

    /// Átváltás a textúra szerkesztésére (pl. egy entitás oldaláról).
    pub(super) fn goto_texture(&mut self, name: &str) {
        if let Some(i) = self.project.texture_index(name) {
            self.sidebar.show_textures();
            self.select_texture(Some(i));
        }
    }
}

fn snap_name(step: f32) -> String {
    if step == 0.0 { "nincs".into() } else { format!("{step} texel") }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        let before = self.project.content.clone();

        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        let entities = self.sidebar.is_entities();
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                if !entities {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(self.tool.help()));
                }
            });
        });
        egui::Panel::left("sidebar").default_size(250.0).resizable(true).show(ui, |ui| sidebar::show(self, ui));
        if self.sidebar.is_entities() {
            let animated = self.entity.current.and_then(|i| self.project.content.entities.get(i)).is_none_or(|e| e.model.kind == f::engine::ModelKind::Entity);
            if animated {
                egui::Panel::bottom("timeline").default_size(230.0).min_size(150.0).resizable(true).show(ui, |ui| entity::timeline(self, ui));
            }
            egui::Panel::right("entity_inspector").default_size(380.0).resizable(true).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| entity::inspector(self, ui));
            });
            egui::CentralPanel::default().show(ui, |ui| entity::viewport(self, ui));
            self.track_changes(before, &ctx);
            return;
        }
        egui::Panel::right("inspector").default_size(330.0).resizable(true).show(ui, |ui| {
            // Az előnézet alul rögzítve (nem görgetődik el, a görgő a közelítésé), fölötte a szerkesztés.
            egui::Panel::bottom("preview").resizable(false).show(ui, |ui| preview_panel::show(self, ui));
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| inspector::show(self, ui));
        });
        egui::CentralPanel::default().show(ui, |ui| canvas::show(self, ui));

        self.track_changes(before, &ctx);
    }
}
