mod config;
mod document;
mod lipogram;
mod ui;

use adw::prelude::*;
use gtk::gio;
use gtk::glib;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

const APP_ID: &str = "io.github.matey0.LipogramEditor";

thread_local! {
    static CURRENT_UI: RefCell<Option<Rc<ui::AppUi>>> = const { RefCell::new(None) };
}

fn initial_path() -> Option<PathBuf> {
    std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .filter(|path| !path.to_string_lossy().starts_with('-'))
}

fn main() -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    app.connect_startup(|_| ui::install_css());

    app.connect_activate(|app| {
        if let Some(ui) = CURRENT_UI.with(|current| current.borrow().clone()) {
            ui.window.present();
            return;
        }

        let ui = ui::build(app, initial_path());
        CURRENT_UI.with(|current| current.borrow_mut().replace(ui));
    });

    app.connect_open(|app, files, _hint| {
        let path = files.first().and_then(|file| file.path());

        if let Some(ui) = CURRENT_UI.with(|current| current.borrow().clone()) {
            if let Some(path) = path {
                ui.request_open(path);
            }
            ui.window.present();
            return;
        }

        let ui = ui::build(app, path);
        CURRENT_UI.with(|current| current.borrow_mut().replace(ui));
    });

    app.run()
}
