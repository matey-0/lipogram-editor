use gtk::prelude::*;
use gtk::{
    Application, ApplicationWindow, Box, Entry, Label, Orientation, ScrolledWindow, Settings,
    TextView,
};
use std::cell::Cell;
use std::rc::Rc;

const APP_ID: &str = "org.gnome.LipogramEditor";

fn main() {
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run();
}

fn build_ui(app: &Application) {
    // Force GTK to use the dark theme variant regardless of system settings
    if let Some(settings) = Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(true);
    }

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Lipogram Editor")
        .default_width(650)
        .default_height(500)
        .build();

    let vbox = Box::new(Orientation::Vertical, 12);
    vbox.set_margin_start(16);
    vbox.set_margin_end(16);
    vbox.set_margin_top(16);
    vbox.set_margin_bottom(16);

    // Forbidden letters input field
    let top_box = Box::new(Orientation::Horizontal, 10);
    let label = Label::new(Some("Forbidden letters:"));

    let entry = Entry::new();
    entry.set_placeholder_text(Some("e.g., e, t, a")); // Fixed: wrapped in Some()
    entry.set_hexpand(true);

    top_box.append(&label);
    top_box.append(&entry);
    vbox.append(&top_box);

    // Real-time status notice
    let status_label = Label::new(Some(""));
    status_label.add_css_class("dim-label");
    vbox.append(&status_label);

    // Text editor box
    let scrolled = ScrolledWindow::builder()
        .vexpand(true)
        .hexpand(true)
        .build();

    let text_view = TextView::new();
    text_view.set_wrap_mode(gtk::WrapMode::Word);
    text_view.set_left_margin(12);
    text_view.set_right_margin(12);
    text_view.set_top_margin(12);
    text_view.set_bottom_margin(12);

    scrolled.set_child(Some(&text_view));
    vbox.append(&scrolled);

    let buffer = text_view.buffer();

    // Loop prevention guard flag
    let modifying = Rc::new(Cell::new(false));
    let modifying_clone = modifying.clone();

    // Strip out forbidden letters on typed input or paste
    buffer.connect_changed(move |buf| {
        if modifying_clone.get() {
            return;
        }

        let forbidden_text = entry.text();
        let forbidden_chars: Vec<char> = forbidden_text
            .chars()
            .filter(|c| !c.is_whitespace() && *c != ',')
            .collect();

        if forbidden_chars.is_empty() {
            status_label.set_text("");
            return;
        }

        let text = buf.text(&buf.start_iter(), &buf.end_iter(), false);
        let mut cleaned = String::new();
        let mut removed_count = 0;

        for c in text.chars() {
            if forbidden_chars.contains(&c.to_ascii_lowercase())
                || forbidden_chars.contains(&c.to_ascii_uppercase())
            {
                removed_count += 1;
            } else {
                cleaned.push(c);
            }
        }

        if removed_count > 0 {
            modifying_clone.set(true);
            buf.set_text(&cleaned);
            modifying_clone.set(false);
            status_label.set_text(&format!("Blocked {} forbidden character(s)!", removed_count));
        } else {
            status_label.set_text("");
        }
    });

    window.set_child(Some(&vbox));
    window.present();
}
