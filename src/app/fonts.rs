//! Letters for the subtitles that the user adds from a file.

use std::path::PathBuf;
use std::thread;

use nexora_ui::{Toast, Ui};

use crate::app::notice;
use crate::infra::{diagnostics, home};
use crate::video::subtitles::look;

/// Lets the window draw the ones added other days.
pub fn load(ui: &Ui) {
    let ui = ui.clone();
    thread::spawn(move || {
        let fonts = look::added(&home::fonts_dir());
        if !fonts.is_empty() {
            ui.update(move |st| st.new_fonts.extend(fonts));
        }
    });
}

/// Keeps the letter and calls `chosen` with its name.
pub fn add(path: PathBuf, ui: &Ui, chosen: impl FnOnce(String, &Ui) + Send + 'static) {
    let ui = ui.clone();
    thread::spawn(move || {
        let added = look::add_font(&home::fonts_dir(), &path)
            .and_then(|name| Ok((name, std::fs::read(&path)?)));
        match added {
            Ok((name, bytes)) => {
                let text = name.clone();
                ui.update(move |st| {
                    st.new_fonts.push(bytes);
                    st.toast(Toast::done("Tipografía agregada").text(text));
                });
                chosen(name, &ui);
            }
            Err(e) => {
                diagnostics::write(&format!("agregar tipografía: {e:#}"));
                let toast = notice::failed("No se pudo agregar esa tipografía", &e);
                ui.update(move |st| st.toast(toast));
            }
        }
    });
}
