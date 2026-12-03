//! Bal oldal: a textúrák listája, a blokkok regisztrálása (melyik oldalra melyik textúra) és az
//! entitások listája (az „Entitások” fül entitás-módba kapcsolja a szerkesztőt).

use super::App;
use crate::doc::Texture;
use crate::doc::project::Block;
use f::engine::{Cube, EntityModel, ModelKind, Part, Side};

#[derive(Default)]
pub struct State {
    tab: Tab,
    new_block: String,
}

#[derive(Default, PartialEq)]
enum Tab {
    #[default]
    Textures,
    Blocks,
    Entities,
}

impl State {
    pub fn is_entities(&self) -> bool {
        self.tab == Tab::Entities
    }

    pub fn show_textures(&mut self) {
        self.tab = Tab::Textures;
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut app.sidebar.tab, Tab::Textures, "🖼 Textúrák");
        ui.selectable_value(&mut app.sidebar.tab, Tab::Blocks, "⬛ Blokkok");
        ui.selectable_value(&mut app.sidebar.tab, Tab::Entities, "🎬 Entitások");
    });
    ui.separator();
    match app.sidebar.tab {
        Tab::Textures => textures(app, ui),
        Tab::Blocks => blocks(app, ui),
        Tab::Entities => entities(app, ui),
    }
}

fn textures(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        if ui.button("➕ Új").clicked() {
            let index = app.project.add_texture("uj", Texture::with_background([Texture::DEFAULT_SIZE; 2], [120, 120, 120, 255]));
            app.select_texture(Some(index));
        }
        if let Some(i) = app.current {
            if ui.button("🗐 Másolat").clicked() {
                let entry = app.project.content.textures[i].clone();
                let index = app.project.add_texture(&entry.name, entry.tex);
                app.select_texture(Some(index));
            }
            let users = app.project.texture_users(&app.project.content.textures[i].name);
            let delete = ui.add_enabled(users.is_empty(), egui::Button::new("🗑 Törlés"));
            if delete.on_disabled_hover_text(format!("használja: {}", users.join(", "))).clicked() {
                app.project.content.textures.remove(i);
                let count = app.project.content.textures.len();
                app.current = None;
                app.select_texture((count > 0).then(|| i.min(count - 1)));
            }
        }
    });
    ui.separator();
    let mut clicked = None;
    let mut tex_action: Option<(usize, bool)> = None;
    egui::ScrollArea::vertical().id_salt("textures").show(ui, |ui| {
        for (i, entry) in app.project.content.textures.iter().enumerate() {
            let label = match &entry.tex.animation {
                Some(a) => format!("{}   {}×{}  ▶ {} kocka", entry.name, entry.tex.size[0], entry.tex.size[1], a.frames()),
                None => format!("{}   {}×{}", entry.name, entry.tex.size[0], entry.tex.size[1]),
            };
            let r = ui.selectable_label(app.current == Some(i), label);
            if r.clicked() {
                clicked = Some(i);
            }
            r.context_menu(|ui| {
                if ui.button("🗐 Másolat").clicked() {
                    tex_action = Some((i, false));
                    ui.close();
                }
                let users = app.project.texture_users(&entry.name);
                let del = ui.add_enabled(users.is_empty(), egui::Button::new("🗑 Törlés"));
                if del.on_disabled_hover_text(format!("használja: {}", users.join(", "))).clicked() {
                    tex_action = Some((i, true));
                    ui.close();
                }
            });
        }
    });
    if clicked.is_some() {
        app.select_texture(clicked);
    }
    match tex_action {
        Some((i, false)) => {
            let entry = app.project.content.textures[i].clone();
            let index = app.project.add_texture(&entry.name, entry.tex);
            app.select_texture(Some(index));
        }
        Some((i, true)) => {
            app.project.content.textures.remove(i);
            let count = app.project.content.textures.len();
            app.current = None;
            app.select_texture((count > 0).then(|| i.min(count - 1)));
        }
        None => {}
    }
}

/// Egy kockás kezdő modell az adott fajtához.
fn starter(kind: ModelKind, texture: &str) -> EntityModel {
    let mut part = Part::new(if kind == ModelKind::Prism { "prism" } else { "test" }, None, [0.0, if kind == ModelKind::Prism { 0.0 } else { 8.0 }, 0.0]);
    part.cubes.push(match kind {
        ModelKind::Prism => Cube::new([0.0; 3], [16.0; 3], texture),
        _ => Cube::new([-4.0, -4.0, -4.0], [8.0, 8.0, 8.0], texture),
    });
    EntityModel { kind, parts: vec![part], animations: vec![] }
}

fn entities(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.menu_button("➕ Új", |ui| {
            for kind in ModelKind::ALL {
                let hint = match kind {
                    ModelKind::Entity => "Mozgó, animálható, több részes",
                    ModelKind::Block => "Blokkhoz kötött, mozdulatlan, több részes",
                    ModelKind::Prism => "Egyetlen doboz (rönk, lap, oszlop)",
                };
                if ui.button(kind.name()).on_hover_text(hint).clicked() {
                    let texture = app.project.content.textures.first().map(|e| e.name.clone()).unwrap_or_default();
                    let model = starter(kind, &texture);
                    let name = match kind {
                        ModelKind::Prism => "prism",
                        _ => "uj",
                    };
                    let index = app.project.add_entity(name, model);
                    app.entity.select_entity(Some(index));
                    ui.close();
                }
            }
        });
        if let Some(i) = app.entity.current {
            if ui.button("🗐 Másolat").clicked() {
                let entry = app.project.content.entities[i].clone();
                let index = app.project.add_entity(&entry.name, entry.model);
                app.entity.select_entity(Some(index));
            }
            if ui.button("🗑 Törlés").clicked() {
                app.project.content.entities.remove(i);
                let count = app.project.content.entities.len();
                app.entity.select_entity((count > 0).then(|| i.min(count - 1)));
            }
        }
    });
    if let Some(i) = app.entity.current {
        for problem in app.project.entity_problems(&app.project.content.entities[i]) {
            ui.colored_label(egui::Color32::from_rgb(240, 120, 90), problem);
        }
    }
    ui.separator();
    let mut clicked = None;
    let mut ent_action: Option<(usize, bool)> = None;
    egui::ScrollArea::vertical().id_salt("entities").show(ui, |ui| {
        for (i, entry) in app.project.content.entities.iter().enumerate() {
            let m = &entry.model;
            let cubes: usize = m.parts.iter().map(|p| p.cubes.len()).sum();
            let label = match m.kind {
                ModelKind::Entity => format!("{}   {} rész, {} kocka, {} anim", entry.name, m.parts.len(), cubes, m.animations.len()),
                ModelKind::Block => format!("{}   [blokk] {} rész, {} kocka", entry.name, m.parts.len(), cubes),
                ModelKind::Prism => format!("{}   [prism] {}", entry.name, m.prism_size().map_or(String::new(), |s| s.map(|v| format!("{v}")).join("×"))),
            };
            let r = ui.selectable_label(app.entity.current == Some(i), label);
            if r.clicked() {
                clicked = Some(i);
            }
            r.context_menu(|ui| {
                if ui.button("🗐 Másolat").clicked() {
                    ent_action = Some((i, false));
                    ui.close();
                }
                if ui.button("🗑 Törlés").clicked() {
                    ent_action = Some((i, true));
                    ui.close();
                }
            });
        }
    });
    if clicked.is_some() {
        app.entity.select_entity(clicked);
    }
    match ent_action {
        Some((i, false)) => {
            let entry = app.project.content.entities[i].clone();
            let index = app.project.add_entity(&entry.name, entry.model);
            app.entity.select_entity(Some(index));
        }
        Some((i, true)) => {
            app.project.content.entities.remove(i);
            let count = app.project.content.entities.len();
            app.entity.current = None;
            app.entity.select_entity((count > 0).then(|| i.min(count - 1)));
        }
        None => {}
    }
    if app.project.content.entities.is_empty() {
        ui.weak("Még nincs entitás. Az entitások kockákból és lapokból állnak, a részek (csontok) animálhatók.");
    }
}

fn blocks(app: &mut App, ui: &mut egui::Ui) {
    let names: Vec<String> = app.project.content.textures.iter().map(|e| e.name.clone()).collect();
    let Some(first) = names.first().cloned() else {
        ui.label("Előbb kell legalább egy textúra.");
        return;
    };

    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.sidebar.new_block).hint_text("Blokk neve").desired_width(130.0));
        let name = app.sidebar.new_block.trim().to_string();
        let free = !name.is_empty() && !app.project.content.blocks.iter().any(|b| b.name == name);
        if ui.add_enabled(free, egui::Button::new("➕ Blokk")).clicked() {
            app.project.content.blocks.push(Block { name, sides: std::array::from_fn(|_| first.clone()), liquid: false, transparent: false });
            app.sidebar.new_block.clear();
        }
    });
    let missing: Vec<String> = app
        .project
        .enum_names
        .iter()
        .filter(|n| !app.project.content.blocks.iter().any(|b| &b.name == *n))
        .cloned()
        .collect();
    if !missing.is_empty() && ui.button(format!("Hiányzók az enumból ({})", missing.len())).clicked() {
        for name in missing {
            app.project.content.blocks.push(Block { name, sides: std::array::from_fn(|_| first.clone()), liquid: false, transparent: false });
        }
    }
    if !app.project.enum_names.is_empty() {
        ui.weak(format!("enum: {}", app.project.enum_names.join(", ")));
    }
    for problem in app.project.problems() {
        ui.colored_label(egui::Color32::from_rgb(240, 120, 90), problem);
    }
    ui.separator();

    let mut remove = None;
    let mut preview = None;
    egui::ScrollArea::vertical().id_salt("blocks").show(ui, |ui| {
        for (bi, block) in app.project.content.blocks.iter_mut().enumerate() {
            egui::CollapsingHeader::new(&block.name).id_salt(("block", bi)).default_open(true).show(ui, |ui| {
                // „mind”: egyszerre az összes oldal.
                let all_same = block.sides.iter().all(|s| *s == block.sides[0]);
                let mut all = if all_same { block.sides[0].clone() } else { String::new() };
                if texture_combo(ui, ("all", bi), "mind", &mut all, &names) {
                    block.sides = std::array::from_fn(|_| all.clone());
                }
                for side in Side::ALL {
                    texture_combo(ui, (side.letter(), bi), side_name(side), &mut block.sides[side as usize], &names);
                }
                ui.checkbox(&mut block.transparent, "Átlátszó").on_hover_text("Kivágott (alfa) csempe, pl. lomb: nem takarja a szomszédos oldalakat, de tömör");
                ui.checkbox(&mut block.liquid, "Folyadék").on_hover_text("Nem tömör, nem kerül a chunk meshbe (víz): a lapjait a játék rajzoltatja");
                ui.horizontal(|ui| {
                    if ui.small_button("🔍 Előnézet").clicked() {
                        preview = Some(bi);
                    }
                    if ui.small_button("🗑 Törlés").clicked() {
                        remove = Some(bi);
                    }
                });
            });
        }
    });
    if let Some(bi) = remove {
        app.project.content.blocks.remove(bi);
    }
    if let Some(bi) = preview {
        app.preview.show_block(bi);
    }
}

fn texture_combo(ui: &mut egui::Ui, id: impl egui::AsIdSalt, label: &str, value: &mut String, names: &[String]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([46.0, 18.0], egui::Label::new(label));
        egui::ComboBox::from_id_salt(id).width(150.0).selected_text(value.as_str()).show_ui(ui, |ui| {
            for name in names {
                changed |= ui.selectable_value(value, name.clone(), name).changed();
            }
        });
    });
    changed
}

fn side_name(side: Side) -> &'static str {
    match side {
        Side::Top => "teteje",
        Side::Bottom => "alja",
        Side::North => "észak",
        Side::South => "dél",
        Side::East => "kelet",
        Side::West => "nyugat",
    }
}
