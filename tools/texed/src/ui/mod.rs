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
mod actions;
mod menu;
mod palette;
mod preview_panel;
mod selection;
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
    /// Kijelölt alakzatok a szerkesztett textúrában (az elsődleges: `selected()`).
    selection: selection::Selection,
    tool: Tool,
    tools: ToolState,
    canvas: Canvas,
    /// A textúra összegző sora a panelen (gyorsítótár).
    tex_stats: inspector::Stats,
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
            selection: Default::default(),
            tool: Tool::Select,
            tools: ToolState::default(),
            canvas: Canvas::default(),
            tex_stats: Default::default(),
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

    /// Az elsődleges kijelölt alakzat (ezt mutatja a tulajdonságpanel, ezt alakítja a csomópont-szerkesztés).
    fn selected(&self) -> Option<usize> {
        self.selection.primary()
    }

    fn select_texture(&mut self, index: Option<usize>) {
        if self.current != index {
            self.current = index;
            self.selection.clear();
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
        self.selection.clamp(shapes);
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
                let text = format!("{} {} ({:?})", tool.icon(), tool.name(), tool.key());
                if ui.selectable_label(self.tool == tool, text).on_hover_text(tool.help()).clicked() {
                    self.tool = tool;
                    self.tools.reset();
                }
            }
            ui.separator();
            ui.label("🎨 Szín").on_hover_text("Az új alakzatok színe; kattintásra színválasztó palettákkal");
            let paint = self.paint;
            if let Some(c) = palette::color_button(self, ui, "paint", paint) {
                self.paint = c;
            }
            ui.separator();
            for mode in ViewMode::ALL {
                ui.selectable_value(&mut self.canvas.mode, mode, format!("{} {}", mode.icon(), mode.name()));
            }
            ui.separator();
            ui.checkbox(&mut self.canvas.smooth, "📐 Vektor").on_hover_text("8x felbontás; kikapcsolva a játék pixelei");
            ui.checkbox(&mut self.canvas.grid, "⊞ Rács");
            ui.checkbox(&mut self.canvas.tiled, "🔀 Ismétlés").on_hover_text("A szomszédos csempék halványan");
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
        ui.selectable_value(&mut e.gizmo, entity::Gizmo::Move, "✋ Mozgatás (G)");
        ui.selectable_value(&mut e.gizmo, entity::Gizmo::Rotate, "⟳ Forgatás (R)");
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
        if ui.button("⟲ Nézet alaphelyzet").clicked() {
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
        self.frame_ui(ui);
    }
}

impl App {
    /// Egy képkocka (az `eframe` nélkül is hívható, így a tesztek szimulált egérrel is meghajthatják).
    fn frame_ui(&mut self, ui: &mut egui::Ui) {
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

#[cfg(test)]
mod tests {
    use super::App;
    use crate::doc::Texture;
    use crate::doc::project::Project;
    use crate::doc::shape::Shape;
    use egui::{Event, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};

    /// Szimulált egér a szerkesztőn: egy 64-es textúra háttérrel és két kis téglalappal (A, B).
    struct Harness {
        ctx: egui::Context,
        app: App,
        time: f64,
        clipboard: String,
    }

    impl Harness {
        fn new() -> Self {
            let (mut project, _) = Project::load(std::path::Path::new("/nincs/texed-teszt"), std::path::Path::new("/nincs"));
            let mut tex = Texture::with_background([64, 64], [100, 100, 100, 255]);
            tex.shapes.push(Shape::rect("A", Rect::from_min_max(pos2(8.0, 8.0), pos2(16.0, 16.0))));
            tex.shapes.push(Shape::rect("B", Rect::from_min_max(pos2(40.0, 40.0), pos2(48.0, 48.0))));
            project.add_texture("teszt", tex);
            let mut h = Self { ctx: egui::Context::default(), app: App::new(project, Vec::new()), time: 0.0, clipboard: String::new() };
            h.frame(Vec::new(), Modifiers::NONE);
            h.frame(Vec::new(), Modifiers::NONE);
            h
        }

        fn frame(&mut self, mut events: Vec<Event>, modifiers: Modifiers) {
            events.insert(0, Event::ModifiersChanged(modifiers));
            self.time += 1.0 / 60.0;
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1500.0, 920.0))),
                events,
                time: Some(self.time),
                ..Default::default()
            };
            let app = &mut self.app;
            let out = self.ctx.run_ui(raw, |ui| app.frame_ui(ui));
            for cmd in out.platform_output.commands {
                if let egui::OutputCommand::CopyText(text) = cmd {
                    self.clipboard = text;
                }
            }
        }

        fn screen(&self, doc: Pos2) -> Pos2 {
            self.app.canvas.last.expect("a vászon kirajzolódott").to_screen(doc)
        }

        fn button(&mut self, at: Pos2, pressed: bool, modifiers: Modifiers) {
            self.frame(vec![Event::PointerMoved(at), Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers }], modifiers);
        }

        /// Húzás két dokumentum-pont között, több lépésben.
        fn drag(&mut self, from: Pos2, to: Pos2, modifiers: Modifiers) {
            let (a, b) = (self.screen(from), self.screen(to));
            self.frame(vec![Event::PointerMoved(a)], modifiers);
            self.button(a, true, modifiers);
            for k in 1..=6 {
                self.frame(vec![Event::PointerMoved(a.lerp(b, k as f32 / 6.0))], modifiers);
            }
            self.button(b, false, modifiers);
            self.frame(Vec::new(), Modifiers::NONE);
        }

        fn click(&mut self, doc: Pos2, modifiers: Modifiers) {
            let p = self.screen(doc);
            self.frame(vec![Event::PointerMoved(p)], modifiers);
            self.button(p, true, modifiers);
            self.button(p, false, modifiers);
            self.frame(Vec::new(), Modifiers::NONE);
        }

        fn shapes(&self) -> &Vec<Shape> {
            self.app.shapes().unwrap()
        }
    }

    #[test]
    fn marquee_on_background_selects_without_moving_it() {
        let mut h = Harness::new();
        let before = h.shapes().clone();
        h.drag(pos2(4.0, 4.0), pos2(30.0, 30.0), Modifiers::NONE);
        assert_eq!(h.app.selection.sorted(), vec![1], "csak a bekeretezett A");
        assert_eq!(h.shapes(), &before, "a háttér nem mozdult");
        // Nagy keret: A és B is (a háttér nincs teljesen benne).
        h.drag(pos2(2.0, 2.0), pos2(60.0, 60.0), Modifiers::NONE);
        assert_eq!(h.app.selection.sorted(), vec![1, 2]);
    }

    #[test]
    fn ctrl_click_multi_select_then_move_and_delete() {
        let mut h = Harness::new();
        h.click(pos2(12.0, 12.0), Modifiers::NONE);
        assert_eq!(h.app.selection.sorted(), vec![1]);
        h.click(pos2(44.0, 44.0), Modifiers::COMMAND);
        assert_eq!(h.app.selection.sorted(), vec![1, 2], "Ctrl + katt.: hozzáad");
        // A kijelölt A-t húzva mindkettő mozog.
        h.drag(pos2(12.0, 12.0), pos2(15.0, 14.0), Modifiers::NONE);
        assert_eq!(h.shapes()[1].bounds().min, pos2(11.0, 10.0));
        assert_eq!(h.shapes()[2].bounds().min, pos2(43.0, 42.0));
        assert_eq!(h.shapes()[0].bounds().min, pos2(0.0, 0.0), "a háttér marad");
        h.click(pos2(44.0, 44.0), Modifiers::COMMAND);
        assert_eq!(h.app.selection.sorted(), vec![1], "Ctrl + katt. a kijelöltre: elvesz");
        h.frame(vec![Event::Key { key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }], Modifiers::NONE);
        assert_eq!(h.shapes().len(), 2);
        assert!(h.app.selection.is_empty());
    }

    #[test]
    fn copy_and_paste_rotated_and_in_place() {
        use crate::ui::actions::Turn;
        use crate::ui::tools::clipboard::PasteMode;
        let mut h = Harness::new();
        // A-t 8×4-esre: a 90°-os forgatás látszik a méretén.
        h.app.project.content.textures[0].tex.shapes[1] = Shape::rect("A", Rect::from_min_max(pos2(8.0, 8.0), pos2(16.0, 12.0)));
        h.click(pos2(12.0, 10.0), Modifiers::NONE);
        h.frame(vec![Event::Copy], Modifiers::NONE);
        assert!(h.clipboard.starts_with("texed-alakzat"), "{}", h.clipboard);
        h.app.tools.paste = Some(PasteMode::Turned(Turn::Rotate(1)));
        let text = h.clipboard.clone();
        h.frame(vec![Event::Paste(text.clone())], Modifiers::NONE);
        assert_eq!(h.shapes().len(), 4);
        assert_eq!(h.app.selection.sorted(), vec![2], "a beillesztett az eredeti fölé kerül, kijelölve");
        assert_eq!(h.shapes()[2].bounds().size(), vec2(4.0, 8.0));
        // Ctrl+Shift+V: pontosan helyben (a sima Ctrl+V eltolná, mert ott már van ugyanilyen).
        h.frame(vec![Event::Paste(text)], Modifiers::COMMAND | Modifiers::SHIFT);
        assert_eq!(h.shapes()[3].bounds(), h.shapes()[1].bounds());
    }

    #[test]
    fn dragging_an_unselected_shape_grabs_it_and_undo_is_one_step() {
        let mut h = Harness::new();
        h.drag(pos2(44.0, 44.0), pos2(46.0, 44.0), Modifiers::NONE);
        assert_eq!(h.app.selection.sorted(), vec![2]);
        assert_eq!(h.shapes()[2].bounds().min, pos2(42.0, 40.0));
        h.app.undo(false);
        assert_eq!(h.shapes()[2].bounds().min, pos2(40.0, 40.0), "egy húzás = egy visszavonás");
    }

    /// Minden ikon, amit a felület használ, benne van-e az egui betűiben (különben üres négyzet látszik).
    #[test]
    fn icons_have_glyphs() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(Default::default(), |_| {});
        let mut probe: String = "•⬇↔⌖⏫⏬⏮⏶⏷⏸▣⬜▶☰⛶✂✏✖➖⟲⟳⊞⬌⬍➕🎨👁💧💾📋🔄🔒🔓🖼🗐🗑✋🔍📐🔀⬛🎬".into();
        for tool in super::tools::Tool::ALL {
            probe += tool.icon();
        }
        for mode in super::canvas::ViewMode::ALL {
            probe += mode.icon();
        }
        let missing: String = ctx.fonts_mut(|f| probe.chars().filter(|&c| !f.has_glyph(&egui::FontId::proportional(14.0), c)).collect());
        assert!(missing.is_empty(), "hiányzó ikonok: {missing}");
    }
}
