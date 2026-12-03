//! texed: vektoros blokk-textúra szerkesztő. Alakzatokból rajzolsz, a szerkesztő pixelpontosan
//! (élsimítás nélkül) raszterizálja a játék felbontására, és kiírja a szín- és anyag-atlaszt
//! (normál + POM mélység), valamint a `blocks.txt`-t.
//!
//! ```text
//! cargo run -p texed                         # szerkesztő az ./assets mappán
//! cargo run -p texed -- --assets DIR --code DIR
//! cargo run -p texed -- --export             # csak export, ablak nélkül
//! cargo run -p texed -- --fullscreen         # teljes képernyőn indul
//! ```
//!
//! `--code`: ahol a játék forrása van (a `blocks!` enum keresése), alapból `src`.

mod doc;
mod pom;
mod preview;
mod ui;

use doc::project::Project;
use std::path::PathBuf;

fn main() -> eframe::Result {
    let mut assets = PathBuf::from("assets");
    let mut code = PathBuf::from("src");
    let mut export_only = false;
    let mut fullscreen = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--assets" => assets = args.next().map(PathBuf::from).unwrap_or(assets),
            "--code" => code = args.next().map(PathBuf::from).unwrap_or(code),
            "--export" => export_only = true,
            "--fullscreen" => fullscreen = true,
            _ => {
                eprintln!("ismeretlen argumentum: {arg}\nhasználat: texed [--assets DIR] [--code DIR] [--export] [--fullscreen]");
                std::process::exit(2);
            }
        }
    }

    let (mut project, warnings) = Project::load(&assets, &code);
    for w in &warnings {
        eprintln!("figyelem: {w}");
    }
    if export_only {
        match project.save() {
            Ok(report) => println!("{report}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("texed").with_inner_size([1500.0, 920.0]).with_fullscreen(fullscreen),
        ..Default::default()
    };
    eframe::run_native("texed", options, Box::new(|_| Ok(Box::new(ui::App::new(project, warnings)))))
}
