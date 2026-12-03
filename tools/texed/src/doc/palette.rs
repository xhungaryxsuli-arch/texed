//! Globális színpaletták: `<assets>/textures/palettes.ron`. Minden textúrából elérhetők, és a
//! fájllal együtt a csapat többi tagjához is eljutnak. Nem része a visszavonásnak: minden
//! változás azonnal a lemezre kerül.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub type Color = [u8; 4];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Palette {
    pub name: String,
    pub colors: Vec<Color>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Palettes {
    pub palettes: Vec<Palette>,
}

impl Palettes {
    pub fn path(assets: &Path) -> PathBuf {
        assets.join("textures/palettes.ron")
    }

    /// Betöltés; ha nincs fájl, az alappaletták. Hibás fájlnál az alappaletták és a hiba.
    pub fn load(assets: &Path) -> (Self, Option<String>) {
        let path = Self::path(assets);
        match std::fs::read_to_string(&path) {
            Err(_) => (Self::defaults(), None),
            Ok(text) => match ron::from_str::<Self>(&text) {
                Ok(p) if !p.palettes.is_empty() => (p, None),
                Ok(_) => (Self::defaults(), None),
                Err(e) => (Self::defaults(), Some(format!("{}: {e}", path.display()))),
            },
        }
    }

    pub fn save(&self, assets: &Path) -> Result<(), String> {
        let path = Self::path(assets);
        let config = ron::ser::PrettyConfig::new().depth_limit(2).struct_names(false);
        let text = ron::ser::to_string_pretty(self, config).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn defaults() -> Self {
        let p = |name: &str, colors: &[[u8; 3]]| Palette {
            name: name.into(),
            colors: colors.iter().map(|c| [c[0], c[1], c[2], 255]).collect(),
        };
        Self {
            palettes: vec![
                p("Kő", &[[46, 46, 50], [72, 72, 78], [98, 98, 104], [124, 124, 128], [150, 150, 152], [178, 176, 172]]),
                p("Föld", &[[58, 40, 28], [84, 58, 38], [110, 78, 52], [134, 98, 66], [160, 124, 88], [190, 160, 120]]),
                p("Növény", &[[34, 66, 30], [52, 92, 40], [72, 120, 48], [96, 148, 58], [128, 172, 72], [164, 196, 96]]),
                p("Fa", &[[52, 34, 20], [78, 52, 30], [106, 74, 44], [138, 100, 60], [172, 132, 84], [204, 168, 116]]),
                p("Érc", &[[200, 60, 50], [230, 170, 50], [70, 200, 220], [80, 200, 90], [150, 90, 200], [235, 235, 225]]),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_load() {
        let dir = std::env::temp_dir().join(format!("texed_palette_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("textures")).unwrap();
        let (fresh, err) = Palettes::load(&dir);
        assert!(err.is_none());
        assert_eq!(fresh, Palettes::defaults());
        let mut p = fresh;
        p.palettes[0].colors.push([1, 2, 3, 4]);
        p.save(&dir).unwrap();
        assert_eq!(Palettes::load(&dir).0, p);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
