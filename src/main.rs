use gtk::prelude::*;
use gtk::{
    gdk, gio, Application, ApplicationWindow, Box, Button, CssProvider, Entry, HeaderBar, Label,
    MenuButton, Orientation, ScrolledWindow, Settings, TextBuffer, TextView, Window,
};
use std::cell::Cell;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

const APP_ID: &str = "org.gnome.LipogramEditor";
const DEFAULT_FILE_NAME: &str = "lipogram.txt";

const CSS: &str = r#"
window.lipogram-window {
    background-color: #17171b;
}

headerbar.lipogram-header {
    background-image: none;
    background-color: #1f1f25;
    border: none;
    box-shadow: none;
    min-height: 46px;
    padding: 4px 10px;
}

.lipogram-title {
    font-size: 15px;
    font-weight: 800;
    color: #f2f2f5;
}

/* Deliberately quiet menu button */
menubutton.subtle-menu-button > button {
    min-width: 34px;
    min-height: 34px;
    padding: 0;
    border-radius: 12px;
    background-image: none;
    background-color: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.06);
    color: rgba(255, 255, 255, 0.55);
    box-shadow: none;
    transition: all 140ms ease-in-out;
}

menubutton.subtle-menu-button > button:hover {
    background-color: rgba(255, 255, 255, 0.11);
    color: #f2f2f5;
}

menubutton.subtle-menu-button > button:active {
    background-color: rgba(255, 255, 255, 0.04);
}

popover.menu > contents {
    background-color: #232329;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 14px;
    padding: 6px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.45);
}

popover.menu > arrow {
    background-color: #232329;
}

popover.menu modelbutton {
    border-radius: 9px;
    padding: 6px 10px;
}

popover.menu modelbutton:hover {
    background-color: rgba(255, 255, 255, 0.10);
}

.card-surface {
    background-color: rgba(255, 255, 255, 0.045);
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 16px;
    padding: 8px 14px;
}

.card-surface label {
    color: rgba(255, 255, 255, 0.78);
    font-weight: 600;
}

entry.pill-entry {
    min-height: 34px;
    padding: 0 14px;
    border-radius: 17px;
    background-image: none;
    background-color: rgba(255, 255, 255, 0.07);
    border: 1px solid rgba(255, 255, 255, 0.10);
    box-shadow: none;
    color: #f2f2f5;
    transition: all 140ms ease-in-out;
}

entry.pill-entry > text {
    background-image: none;
    background-color: transparent;
}

entry.pill-entry:focus-within {
    background-color: rgba(255, 255, 255, 0.10);
    border-color: rgba(122, 176, 255, 0.90);
}

.editor-card {
    background-color: rgba(255, 255, 255, 0.045);
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 18px;
}

.editor-card:focus-within {
    border-color: rgba(122, 176, 255, 0.55);
}

textview.editor,
textview.editor > text {
    background-color: transparent;
    color: #e8e8ee;
    font-size: 15px;
}

button.rounded-button {
    min-height: 34px;
    padding: 0 20px;
    border-radius: 17px;
    background-image: none;
    box-shadow: none;
    border: 1px solid rgba(255, 255, 255, 0.12);
    background-color: rgba(255, 255, 255, 0.08);
    color: #f2f2f5;
    font-weight: 600;
    transition: all 140ms ease-in-out;
}

button.rounded-button:hover {
    background-color: rgba(255, 255, 255, 0.14);
}

button.rounded-button:active {
    background-color: rgba(255, 255, 255, 0.05);
}

.caption-label {
    font-size: 12px;
    color: rgba(255, 255, 255, 0.55);
}
"#;

fn main() {
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run();
}

fn install_css() {
    let provider = CssProvider::new();
    provider.load_from_data(CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}


fn default_file_path() -> String {
    // Absolute path you asked for
    let mut path = PathBuf::from("/home/mateogrgic/Downloads");
    path.push(DEFAULT_FILE_NAME); // "lipogram.txt"

    // Make sure the directory exists – write_file_with_backup will error out
    // if it can’t create the parent, so we do it here just in case.
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)
                .expect("failed to create ~/Downloads directory");
        }
    }

    path.display().to_string()
}

fn build_ui(app: &Application) {
    // Force GTK to use the dark theme variant regardless of system settings
    if let Some(settings) = Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(true);
    }
    install_css();

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Lipogram Editor")
        .default_width(760)
        .default_height(600)
        .build();
    window.add_css_class("lipogram-window");

    // ------------------------------------------------------------- header bar
    let header = HeaderBar::new();
    header.add_css_class("lipogram-header");
    let title_label = Label::new(Some("Lipogram Editor"));
    title_label.add_css_class("lipogram-title");
    header.set_title_widget(Some(&title_label));
    window.set_titlebar(Some(&header));

    // ------------------------------------------------------------------ body
    let vbox = Box::new(Orientation::Vertical, 12);
    vbox.set_margin_top(18);
    vbox.set_margin_bottom(18);
    vbox.set_margin_start(18);
    vbox.set_margin_end(18);

    // Forbidden letters row
    let forbidden_card = Box::new(Orientation::Horizontal, 12);
    forbidden_card.add_css_class("card-surface");
    let forbidden_label = Label::new(Some("Forbidden letters"));

    let entry = Entry::new();
    entry.add_css_class("pill-entry");
    entry.set_placeholder_text(Some("e.g., e, t, a"));
    entry.set_hexpand(true);

    forbidden_card.append(&forbidden_label);
    forbidden_card.append(&entry);
    vbox.append(&forbidden_card);

    // Dim one-liner: blocked characters + save feedback live here
    let status_label = Label::new(Some(""));
    status_label.add_css_class("caption-label");
    status_label.set_xalign(0.0);
    status_label.set_wrap(true);
    vbox.append(&status_label);

    // Editor card
    let scrolled = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .build();
    scrolled.add_css_class("editor-card");
    scrolled.set_overflow(gtk::Overflow::Hidden);

    let text_view = TextView::new();
    text_view.add_css_class("editor");
    text_view.set_wrap_mode(gtk::WrapMode::Word);
    text_view.set_left_margin(16);
    text_view.set_right_margin(16);
    text_view.set_top_margin(14);
    text_view.set_bottom_margin(14);

    scrolled.set_child(Some(&text_view));
    vbox.append(&scrolled);

    let buffer = text_view.buffer();

    // ------------------------------------------------------- save path (hidden)
    let path_entry = Entry::new();
    path_entry.add_css_class("pill-entry");
    path_entry.set_hexpand(true);
    path_entry.set_text(&default_file_path());

    // ------------------------------------------------------- preferences window
    let prefs = Window::builder()
        .title("Preferences")
        .transient_for(&window)
        .modal(true)
        .hide_on_close(true)
        .resizable(false)
        .default_width(460)
        .build();
    prefs.add_css_class("lipogram-window");

    let prefs_header = HeaderBar::new();
    prefs_header.add_css_class("lipogram-header");
    let prefs_title = Label::new(Some("Preferences"));
    prefs_title.add_css_class("lipogram-title");
    prefs_header.set_title_widget(Some(&prefs_title));
    prefs.set_titlebar(Some(&prefs_header));

    let prefs_box = Box::new(Orientation::Vertical, 12);
    prefs_box.set_margin_top(18);
    prefs_box.set_margin_bottom(18);
    prefs_box.set_margin_start(18);
    prefs_box.set_margin_end(18);

    let prefs_card = Box::new(Orientation::Vertical, 10);
    prefs_card.add_css_class("card-surface");

    let path_row = Box::new(Orientation::Horizontal, 12);
    let path_label = Label::new(Some("Save file"));
    path_row.append(&path_label);
    path_row.append(&path_entry);
    prefs_card.append(&path_row);

    let hint = Label::new(Some(
        "Ctrl+S saves the buffer to this path. If the file already exists it is \
         copied to the same name with .bak appended before being overwritten.",
    ));
    hint.add_css_class("caption-label");
    hint.set_wrap(true);
    hint.set_xalign(0.0);
    prefs_card.append(&hint);

    prefs_box.append(&prefs_card);

    let done_button = Button::with_label("Done");
    done_button.add_css_class("rounded-button");
    done_button.set_halign(gtk::Align::End);
    done_button.connect_clicked({
        let prefs = prefs.clone();
        move |_| prefs.close()
    });
    prefs_box.append(&done_button);

    prefs.set_child(Some(&prefs_box));

    // ----------------------------------------------------------------- actions
    let save_action = gio::SimpleAction::new("save", None);
    save_action.connect_activate({
        let buffer = buffer.clone();
        let path_entry = path_entry.clone();
        let status_label = status_label.clone();
        let window = window.clone();
        move |_, _| save_current(&buffer, &path_entry, &status_label, &window)
    });
    window.add_action(&save_action);

    let prefs_action = gio::SimpleAction::new("preferences", None);
    prefs_action.connect_activate({
        let prefs = prefs.clone();
        move |_, _| prefs.present()
    });
    window.add_action(&prefs_action);

    app.set_accels_for_action("win.save", &["<Control>s"]);

    // -------------------------------------------------------------- menu button
    let menu = gio::Menu::new();
    menu.append(Some("Save"), Some("win.save"));
    menu.append(Some("Preferences…"), Some("win.preferences"));

    let menu_button = MenuButton::new();
    menu_button.add_css_class("subtle-menu-button");
    menu_button.set_icon_name("open-menu-symbolic");
    menu_button.set_menu_model(Some(&menu));
    menu_button.set_tooltip_text(Some("Menu"));
    header.pack_end(&menu_button);

    // ---------------------------------------------------------------- sanitize
    // Loop prevention guard flag
    let modifying = Rc::new(Cell::new(false));

    {
        let entry = entry.clone();
        let status_label = status_label.clone();
        let modifying = modifying.clone();
        buffer.connect_changed(move |buf| {
            sanitize_buffer(buf, &entry.text(), &status_label, &modifying);
        });
    }

    // Re-clean when the forbidden set itself changes
    {
        let buffer = buffer.clone();
        let status_label = status_label.clone();
        let modifying = modifying.clone();
        entry.connect_changed(move |e| {
            sanitize_buffer(&buffer, &e.text(), &status_label, &modifying);
        });
    }

    window.set_child(Some(&vbox));
    window.present();
}

/// Removes forbidden characters *in place*, so the insertion cursor keeps its
/// position (no more caret teleporting to the end of the buffer).
fn sanitize_buffer(buf: &TextBuffer, forbidden_text: &str, status: &Label, guard: &Cell<bool>) {
    if guard.get() {
        return;
    }

    let forbidden = parse_forbidden(forbidden_text);
    if forbidden.is_empty() {
        status.set_text("");
        return;
    }

    let text = buf.text(&buf.start_iter(), &buf.end_iter(), true);

    // Character (not byte) offsets, matching GtkTextIter offsets.
    let mut bad_offsets: Vec<i32> = Vec::new();
    for (idx, c) in text.chars().enumerate() {
        if forbidden.contains(&c) {
            bad_offsets.push(idx as i32);
        }
    }

    if bad_offsets.is_empty() {
        status.set_text("");
        return;
    }

    let removed = bad_offsets.len();

    guard.set(true);
    // Delete back-to-front so the earlier offsets stay valid.
    for offset in bad_offsets.into_iter().rev() {
        let mut start = buf.iter_at_offset(offset);
        let mut end = buf.iter_at_offset(offset + 1);
        buf.delete(&mut start, &mut end);
    }
    guard.set(false);

    status.set_text(&format!(
        "Blocked {} forbidden character{}",
        removed,
        if removed == 1 { "" } else { "s" }
    ));
}

fn parse_forbidden(text: &str) -> HashSet<char> {
    let mut set = HashSet::new();
    for c in text.chars() {
        if c.is_whitespace() || c == ',' {
            continue;
        }
        set.insert(c);
        set.insert(c.to_ascii_lowercase());
        set.insert(c.to_ascii_uppercase());
    }
    set
}

struct SaveReport {
    path: PathBuf,
    backup: Option<PathBuf>,
}

fn write_file_with_backup(path_str: &str, contents: &str) -> Result<SaveReport, String> {
    let path = PathBuf::from(path_str.trim());
    if path.as_os_str().is_empty() {
        return Err("no file name given".to_string());
    }
    if path.is_dir() {
        return Err(format!("{} is a directory", path.display()));
    }

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
    }

    // Back up the version that is currently on disk, before overwriting it.
    let backup = if path.exists() {
        let mut bak_os = path.clone().into_os_string();
        bak_os.push(".bak");
        let bak = PathBuf::from(bak_os);
        fs::copy(&path, &bak)
            .map_err(|e| format!("cannot create backup {}: {}", bak.display(), e))?;
        Some(bak)
    } else {
        None
    };

    fs::write(&path, contents).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    Ok(SaveReport { path, backup })
}

fn save_current(
    buffer: &TextBuffer,
    path_entry: &Entry,
    status: &Label,
    window: &ApplicationWindow,
) {
    let mut path = path_entry.text().to_string();
    if path.trim().is_empty() {
        path = default_file_path();
        path_entry.set_text(&path);
    }

    let contents = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);

    match write_file_with_backup(&path, &contents) {
        Ok(report) => {
            let name = report
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| report.path.display().to_string());

            let title = format!("Lipogram Editor — {}", name);
            window.set_title(Some(&title));

            let message = match report.backup {
                Some(bak) => {
                    let bak_name = bak
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| bak.display().to_string());
                    format!("Saved {} · previous version backed up to {}", name, bak_name)
                }
                None => format!("Saved {}", name),
            };
            status.set_text(&message);
        }
        Err(err) => status.set_text(&format!("Could not save: {}", err)),
    }
}
