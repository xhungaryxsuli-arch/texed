//! Az entitások a lemezen: `entities/<név>.ent` (modell + animációk, RON) és a texed exportja:
//! `entities/tiles.txt` (a textúrák helye az atlaszban, a `blocks.txt` `tiles:` szintaxisával) és az
//! atlaszok, `textures/<név>.png`. Csak CPU-adat; a GPU-ra az `EntityRenderer` viszi.

use super::model::EntityModel;
use crate::engine::assets::{AssetError, Assets, Image};
use crate::engine::blocks::{BlockFile, TileMaterial, TileRect};
use std::collections::HashMap;
use std::path::PathBuf;

/// A betöltött entitások: modellek név szerint és a közös textúra-atlasz.
#[derive(Clone, Debug)]
pub struct EntityLibrary {
    /// Név szerint rendezve.
    pub models: Vec<(String, EntityModel)>,
    pub atlas: Image,
    /// Az anyag-atlasz (R, G: normál; A: világítás), ha van.
    pub material: Option<Image>,
    /// Textúra neve → helye és anyaga az atlaszban.
    pub tiles: HashMap<String, (TileRect, TileMaterial)>,
}

impl EntityLibrary {
    pub fn model(&self, name: &str) -> Option<&EntityModel> {
        self.models.iter().find(|(n, _)| n == name).map(|(_, m)| m)
    }
}

/// A mappa, a csempék fájlja és a modellek kiterjesztése.
pub const DIR: &str = "entities";
pub const TILES: &str = "entities/tiles.txt";
pub const EXTENSION: &str = "ent";

impl Assets {
    /// Az összes entitás az `entities/` mappából. Minden hibát egyszerre ad vissza.
    pub fn load_entities(&self) -> Result<EntityLibrary, AssetError> {
        let error = |path: &str, message: String| AssetError { path: PathBuf::from(path), message };
        let text = self.read_string(TILES)?;
        let file = BlockFile::parse(&text).map_err(|e| error(TILES, format!("\n  {}", e.join("\n  "))))?;
        let atlas = self.load_image(format!("textures/{}.png", file.atlas))?;
        let material = match &file.material {
            Some(name) => Some(self.load_image(format!("textures/{name}.png"))?),
            None => None,
        };
        let tiles = file.tiles.iter().map(|t| (t.name.clone(), (t.rect, t.material))).collect();

        let dir = self.path(DIR)?;
        let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(|e| error(DIR, e.to_string()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == EXTENSION))
            .collect();
        paths.sort();
        let mut models = Vec::new();
        let mut errors = Vec::new();
        for path in paths {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            let result = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| EntityModel::from_ron(&t));
            match result {
                Ok(model) => models.push((name, model)),
                Err(e) => errors.push(format!("{name}.{EXTENSION}: {e}")),
            }
        }
        if !errors.is_empty() {
            return Err(error(DIR, format!("\n  {}", errors.join("\n  "))));
        }
        Ok(EntityLibrary { models, atlas, material, tiles })
    }
}
