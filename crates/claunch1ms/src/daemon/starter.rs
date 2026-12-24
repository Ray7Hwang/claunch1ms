//! The config of a new user: CLaunch's, if that is there.

use claunch1ms_core::claunch;
use claunch1ms_core::i18n::Language;
use claunch1ms_core::model::{Config, Item, Kind, Page};
use claunch1ms_win::{journal, process};

/// With the number of items taken over, if any were.
pub fn config() -> (Config, Option<usize>) {
    if let Some(dir) = claunch::find_data_dir() {
        match claunch::import_dir(&dir) {
            Ok(import) if import.imported > 0 => {
                let skipped = import.skipped.join(", ");
                journal::note(&format!(
                    "took over {} items from CLaunch; left out: {skipped}",
                    import.imported
                ));
                return (import.config, Some(import.imported));
            }
            Ok(_) => {}
            Err(e) => journal::note(&format!("CLaunch's settings could not be read: {e}")),
        }
    }
    (starter(Language::from_locale(&process::locale())), None)
}

/// A few things everybody has, to try it with.
fn starter(language: Language) -> Config {
    let t = language.texts();
    let mut config = Config::default();
    let mut page = Page::new(t.main_page);
    for (name, kind, target) in [
        (t.this_pc, Kind::Shell, "shell:MyComputerFolder"),
        (t.downloads, Kind::Shell, "shell:Downloads"),
        (t.recycle_bin, Kind::Shell, "shell:RecycleBinFolder"),
        (t.notepad, Kind::Program, "notepad.exe"),
        (t.calculator, Kind::Program, "calc.exe"),
        (
            t.windows_settings,
            Kind::App,
            "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
        ),
    ] {
        page.place(Item::new(name, kind, target), config.layout.columns);
    }
    config.pages.push(page);
    config.normalize();
    config
}
