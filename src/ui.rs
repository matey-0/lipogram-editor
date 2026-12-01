use adw::prelude::*;
use gtk::gio;
use gtk::glib;
use gtk::glib::variant::ToVariant;
use gtk::{gdk, pango};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use crate::config::Config;
use crate::document;
use crate::lipogram::{self, ForbiddenSet};

pub const APP_NAME: &str = "Lipogram Editor";
const APP_ICON: &str = "io.github.matey0.LipogramEditor";
const DEFAULT_FILE_NAME: &str = "lipogram.txt";

const CSS: &str = r#"
textview.editor,
textview.editor text {
    background-color: transparent;
}

.editor-scroll {
    background-color: transparent;
}

.forbidden-bar {
    padding: 6px 12px;
}

.footer {
    padding: 4px 12px;
}
"#;

pub fn install_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

pub struct State {
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub forbidden_raw: String,
    pub forbidden: ForbiddenSet,
    pub block_mode: bool,
    pub autosave: bool,
    pub font_size: i32,
    pub backup_retention: usize,
    pub recent: Vec<PathBuf>,
    pub window_width: i32,
    pub window_height: i32,
    pub maximized: bool,
    pub last_file: Option<PathBuf>,
    pub last_action_label: Option<String>,
    pub last_draft_at: Option<String>,
    pub last_saved_mtime: Option<SystemTime>,
}

impl State {
    fn from_config(config: Config) -> Self {
        let forbidden = ForbiddenSet::parse(&config.forbidden);
        Self {
            path: None,
            dirty: false,
            forbidden_raw: config.forbidden,
            forbidden,
            block_mode: config.block_mode,
            autosave: config.autosave,
            font_size: config.font_size.clamp(10, 36),
            backup_retention: config.backup_retention.clamp(1, 100),
            recent: config.recent,
            window_width: config.window_width.max(400),
            window_height: config.window_height.max(300),
            maximized: config.maximized,
            last_file: config.last_file,
            last_action_label: None,
            last_draft_at: None,
            last_saved_mtime: None,
        }
    }

    fn to_config(&self) -> Config {
        Config {
            window_width: self.window_width,
            window_height: self.window_height,
            maximized: self.maximized,
            last_file: self.last_file.clone(),
            recent: self.recent.clone(),
            forbidden: self.forbidden_raw.clone(),
            block_mode: self.block_mode,
            autosave: self.autosave,
            font_size: self.font_size,
            backup_retention: self.backup_retention,
        }
    }

    fn persist(&self) {
        self.to_config().save();
    }

    fn remember_recent(&mut self, path: &Path) {
        self.recent.retain(|recent| recent != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(8);
    }
}

pub struct AppUi {
    pub window: adw::ApplicationWindow,
    pub buffer: gtk::TextBuffer,
    pub text_view: gtk::TextView,
    pub empty_hint: gtk::Label,
    pub toast_overlay: adw::ToastOverlay,
    pub title_label: gtk::Label,
    pub subtitle_label: gtk::Label,
    pub forbidden_entry: gtk::Entry,
    pub clear_button: gtk::Button,
    pub block_switch: gtk::Switch,
    pub status_label: gtk::Label,
    pub stats_label: gtk::Label,
    pub search_bar: gtk::SearchBar,
    pub search_entry: gtk::SearchEntry,
    pub search_count: gtk::Label,
    pub search_prev: gtk::Button,
    pub search_next: gtk::Button,
    pub match_case: gtk::ToggleButton,
    pub freq_button: gtk::Button,
    pub freq_popover: gtk::Popover,
    pub freq_grid: gtk::Grid,
    pub recent_menu: gio::Menu,
    pub forbidden_tag: gtk::TextTag,
    pub search_tag: gtk::TextTag,
    pub css_provider: gtk::CssProvider,
    pub state: RefCell<State>,
    pub search_ranges: RefCell<Vec<(i32, i32)>>,
    pub search_index: Cell<usize>,
    pub scan_source: RefCell<Option<glib::SourceId>>,
    pub stats_source: RefCell<Option<glib::SourceId>>,
    pub autosave_source: RefCell<Option<glib::SourceId>>,
    pub config_source: RefCell<Option<glib::SourceId>>,
    pub search_source: RefCell<Option<glib::SourceId>>,
    pub status_source: RefCell<Option<glib::SourceId>>,
    pub pending_action: RefCell<Option<Box<dyn FnOnce()>>>,
    pub prefs_window: RefCell<Option<adw::PreferencesWindow>>,
    pub suppress_changed: Cell<bool>,
    pub suppress_switch: Cell<bool>,
    pub enforcing: Cell<bool>,
    pub allow_close: Cell<bool>,
}

impl AppUi {
    fn on_buffer_changed(self: &Rc<Self>) {
        if self.suppress_changed.get() || self.enforcing.get() {
            return;
        }

        {
            let mut state = self.state.borrow_mut();
            state.dirty = true;
        }

        if self.state.borrow().block_mode {
            self.enforce_forbidden();
        }

        self.update_title();
        self.update_empty_hint();
        self.schedule_scan();
        self.schedule_stats();
        self.schedule_autosave();
        self.schedule_config_save();

        if self.search_bar.is_search_mode() {
            self.schedule_search();
        }
    }

    fn schedule_scan(self: &Rc<Self>) {
        if let Some(source) = self.scan_source.borrow_mut().take() {
            source.remove();
        }

        let ui = self.clone();
        let source = glib::timeout_add_local_once(Duration::from_millis(120), move || {
            ui.scan_source.replace(None);
            ui.refresh_forbidden_highlight();
            ui.refresh_frequency_if_open();
        });
        self.scan_source.replace(Some(source));
    }

    fn schedule_stats(self: &Rc<Self>) {
        if let Some(source) = self.stats_source.borrow_mut().take() {
            source.remove();
        }

        let ui = self.clone();
        let source = glib::timeout_add_local_once(Duration::from_millis(80), move || {
            ui.stats_source.replace(None);
            ui.refresh_stats();
        });
        self.stats_source.replace(Some(source));
    }

    fn schedule_autosave(self: &Rc<Self>) {
        if !self.state.borrow().autosave {
            return;
        }

        if let Some(source) = self.autosave_source.borrow_mut().take() {
            source.remove();
        }

        let ui = self.clone();
        let source = glib::timeout_add_seconds_local(2, move || {
            ui.autosave_source.replace(None);
            ui.autosave_now();
            glib::ControlFlow::Break
        });
        self.autosave_source.replace(Some(source));
    }

    fn schedule_config_save(self: &Rc<Self>) {
        if let Some(source) = self.config_source.borrow_mut().take() {
            source.remove();
        }

        let ui = self.clone();
        let source = glib::timeout_add_local_once(Duration::from_millis(800), move || {
            ui.config_source.replace(None);
            ui.persist();
        });
        self.config_source.replace(Some(source));
    }

    fn schedule_search(self: &Rc<Self>) {
        if !self.search_bar.is_search_mode() {
            return;
        }

        if let Some(source) = self.search_source.borrow_mut().take() {
            source.remove();
        }

        let ui = self.clone();
        let source = glib::timeout_add_local_once(Duration::from_millis(150), move || {
            ui.search_source.replace(None);
            ui.run_search();
        });
        self.search_source.replace(Some(source));
    }

    fn flash_status(self: &Rc<Self>, message: &str) {
        self.status_label.set_text(message);

        if let Some(source) = self.status_source.borrow_mut().take() {
            source.remove();
        }

        let label = self.status_label.clone();
        let source = glib::timeout_add_seconds_local(3, move || {
            label.set_text("");
            glib::ControlFlow::Break
        });
        self.status_source.replace(Some(source));
    }

    fn toast(self: &Rc<Self>, message: &str) {
        let toast = adw::Toast::new(message);
        toast.set_timeout(3);
        self.toast_overlay.add_toast(toast);
    }

    fn alert(self: &Rc<Self>, heading: &str, body: &str) {
        let dialog = adw::AlertDialog::new(Some(heading), Some(body));
        dialog.add_response("close", "Close");
        dialog.set_close_response("close");
        dialog.set_default_response(Some("close"));
        dialog.choose(&self.window, None::<&gio::Cancellable>, |_| {});
    }

    fn buffer_text(&self) -> String {
        self.buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), true)
            .to_string()
    }

    fn current_forbidden_count(&self) -> usize {
        let text = self.buffer_text();
        lipogram::count_forbidden(&text, &self.state.borrow().forbidden)
    }

    fn set_text(self: &Rc<Self>, text: &str) {
        self.suppress_changed.set(true);
        self.buffer.set_enable_undo(false);
        self.buffer.set_text(text);
        self.buffer.set_enable_undo(true);
        self.buffer.set_modified(false);
        self.suppress_changed.set(false);
        self.buffer.place_cursor(&self.buffer.start_iter());
    }

    fn refresh_all(self: &Rc<Self>) {
        self.refresh_forbidden_highlight();
        self.refresh_stats();
        self.update_title();
        self.update_empty_hint();
        if self.search_bar.is_search_mode() {
            self.schedule_search();
        }
    }

    fn update_empty_hint(self: &Rc<Self>) {
        self.empty_hint.set_visible(self.buffer.char_count() == 0);
    }

    fn refresh_forbidden_highlight(self: &Rc<Self>) {
        let start = self.buffer.start_iter();
        let end = self.buffer.end_iter();
        self.buffer.remove_tag(&self.forbidden_tag, &start, &end);

        let text = self.buffer_text();
        let forbidden = self.state.borrow().forbidden.clone();
        for (range_start, range_end) in lipogram::find_ranges(&text, &forbidden) {
            let start = self.buffer.iter_at_offset(range_start);
            let end = self.buffer.iter_at_offset(range_end);
            self.buffer.apply_tag(&self.forbidden_tag, &start, &end);
        }
    }

    fn refresh_stats(self: &Rc<Self>) {
        let text = self.buffer_text();
        let forbidden = self.state.borrow().forbidden.clone();
        let stats = lipogram::stats(&text, &forbidden);
        let cursor = self.buffer.cursor_position();
        let iter = self.buffer.iter_at_offset(cursor);

        self.stats_label.set_text(&format!(
            "Ln {}/{}, Col {} · {} words · {} chars · {} forbidden",
            iter.line() + 1,
            stats.lines,
            iter.line_offset() + 1,
            stats.words,
            stats.chars,
            stats.forbidden
        ));
    }

    fn update_title(self: &Rc<Self>) {
        let state = self.state.borrow();
        let name = state
            .path
            .as_ref()
            .map(|path| document::file_name(path))
            .unwrap_or_else(|| "Untitled".to_string());

        let subtitle = if state.dirty {
            if state.path.is_none() {
                match &state.last_draft_at {
                    Some(time) => format!("Draft saved {time}"),
                    None => "Unsaved draft".to_string(),
                }
            } else {
                "Edited".to_string()
            }
        } else {
            state
                .last_action_label
                .clone()
                .unwrap_or_else(|| "New document".to_string())
        };

        self.title_label.set_text(&name);
        self.subtitle_label.set_text(&subtitle);
        self.window.set_title(Some(&format!("{name} — {APP_NAME}")));
    }

    fn apply_font_size(self: &Rc<Self>) {
        let size = self.state.borrow().font_size;
        let css = format!(
            "textview.editor {{ font-size: {size}px; }}\ntextview.editor text {{ font-size: {size}px; }}"
        );
        self.css_provider.load_from_data(&css);
    }

    fn zoom(self: &Rc<Self>, delta: i32) {
        {
            let mut state = self.state.borrow_mut();
            state.font_size = (state.font_size + delta).clamp(10, 36);
        }
        self.apply_font_size();
        self.schedule_config_save();
    }

    fn reset_zoom(self: &Rc<Self>) {
        self.state.borrow_mut().font_size = 16;
        self.apply_font_size();
        self.schedule_config_save();
    }

    fn persist(self: &Rc<Self>) {
        self.state.borrow().persist();
    }

    fn persist_window_state(self: &Rc<Self>) {
        let width = self.window.width();
        let height = self.window.height();
        let maximized = self.window.is_maximized();
        let mut state = self.state.borrow_mut();
        if width > 0 {
            state.window_width = width;
        }
        if height > 0 {
            state.window_height = height;
        }
        state.maximized = maximized;
    }

    fn enforce_forbidden(self: &Rc<Self>) {
        let text = self.buffer_text();
        let forbidden = self.state.borrow().forbidden.clone();
        let ranges = lipogram::find_ranges(&text, &forbidden);
        if ranges.is_empty() {
            return;
        }

        let blocked: i32 = ranges.iter().map(|(start, end)| end - start).sum();
        self.enforcing.set(true);
        self.buffer.begin_user_action();
        for (start, end) in ranges.into_iter().rev() {
            let mut start = self.buffer.iter_at_offset(start);
            let mut end = self.buffer.iter_at_offset(end);
            self.buffer.delete(&mut start, &mut end);
        }
        self.buffer.end_user_action();
        self.enforcing.set(false);

        self.flash_status(&format!(
            "Blocked {blocked} forbidden character{}",
            if blocked == 1 { "" } else { "s" }
        ));
    }

    fn remove_all_forbidden(self: &Rc<Self>) {
        let text = self.buffer_text();
        let forbidden = self.state.borrow().forbidden.clone();
        let ranges = lipogram::find_ranges(&text, &forbidden);
        if ranges.is_empty() {
            self.flash_status("No forbidden characters");
            return;
        }

        let removed: i32 = ranges.iter().map(|(start, end)| end - start).sum();
        self.enforcing.set(true);
        self.buffer.begin_user_action();
        for (start, end) in ranges.into_iter().rev() {
            let mut start = self.buffer.iter_at_offset(start);
            let mut end = self.buffer.iter_at_offset(end);
            self.buffer.delete(&mut start, &mut end);
        }
        self.buffer.end_user_action();
        self.enforcing.set(false);

        self.state.borrow_mut().dirty = true;
        self.update_title();
        self.schedule_scan();
        self.schedule_stats();
        self.schedule_autosave();
        self.flash_status(&format!(
            "Removed {removed} forbidden character{}",
            if removed == 1 { "" } else { "s" }
        ));
    }

    fn set_block_switch(self: &Rc<Self>, active: bool) {
        self.suppress_switch.set(true);
        self.block_switch.set_active(active);
        self.suppress_switch.set(false);
    }

    fn pause_block_for_violations(self: &Rc<Self>) {
        if !self.state.borrow().block_mode {
            return;
        }

        let count = self.current_forbidden_count();
        if count == 0 {
            return;
        }

        self.set_block_mode(false);
        self.flash_status(&format!(
            "Block typing paused: the text contains {count} forbidden character{}",
            if count == 1 { "" } else { "s" }
        ));
    }

    fn set_block_mode(self: &Rc<Self>, active: bool) {
        self.state.borrow_mut().block_mode = active;
        self.set_block_switch(active);
        self.schedule_config_save();
    }

    fn on_forbidden_changed(self: &Rc<Self>, raw: &str) {
        let forbidden = ForbiddenSet::parse(raw);
        let tooltip = forbidden_tooltip(&forbidden);
        {
            let mut state = self.state.borrow_mut();
            state.forbidden_raw = raw.to_string();
            state.forbidden = forbidden;
        }
        self.forbidden_entry.set_tooltip_text(Some(&tooltip));

        self.schedule_scan();
        self.schedule_stats();
        self.schedule_config_save();

        if self.state.borrow().block_mode {
            let count = self.current_forbidden_count();
            if count > 0 {
                self.set_block_mode(false);
                self.flash_status(&format!(
                    "Block typing paused: {count} existing character{} are forbidden",
                    if count == 1 { "" } else { "s" }
                ));
            }
        }
    }

    fn on_block_switch(self: &Rc<Self>) {
        if self.suppress_switch.get() {
            return;
        }

        if self.block_switch.is_active() {
            let count = self.current_forbidden_count();
            if count == 0 {
                self.state.borrow_mut().block_mode = true;
                self.schedule_config_save();
                self.flash_status("Block typing enabled");
            } else {
                self.prompt_enable_block(count);
            }
        } else {
            self.state.borrow_mut().block_mode = false;
            self.schedule_config_save();
            self.flash_status("Block typing disabled");
        }
    }

    fn prompt_enable_block(self: &Rc<Self>, count: usize) {
        let dialog = adw::AlertDialog::new(
            Some("Remove forbidden characters?"),
            Some(&format!(
                "Block typing is on. {count} existing character{} are forbidden.\n\nRemove them to continue?",
                if count == 1 { " is" } else { "s are" }
            )),
        );
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("remove", "Remove");
        dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        dialog.set_default_response(Some("remove"));

        let ui = self.clone();
        dialog.choose(&self.window, None::<&gio::Cancellable>, move |response| {
            if response.as_str() == "remove" {
                ui.remove_all_forbidden();
                ui.state.borrow_mut().block_mode = true;
                ui.schedule_config_save();
                ui.flash_status("Block typing enabled");
            } else {
                ui.set_block_switch(false);
                ui.state.borrow_mut().block_mode = false;
            }
        });
    }

    fn run_search(self: &Rc<Self>) {
        let query = self.search_entry.text().to_string();
        let text = self.buffer_text();
        let ranges = lipogram::find_matches(&text, &query, self.match_case.is_active());

        self.search_ranges.replace(ranges.clone());
        self.search_index.set(0);

        self.buffer.remove_tag(
            &self.search_tag,
            &self.buffer.start_iter(),
            &self.buffer.end_iter(),
        );
        for (start, end) in &ranges {
            let start = self.buffer.iter_at_offset(*start);
            let end = self.buffer.iter_at_offset(*end);
            self.buffer.apply_tag(&self.search_tag, &start, &end);
        }

        self.update_search_count();
        if !ranges.is_empty() {
            self.select_match(0);
        }
    }

    fn update_search_count(self: &Rc<Self>) {
        let query = self.search_entry.text();
        let ranges = self.search_ranges.borrow();
        if query.is_empty() {
            self.search_count.set_text("");
        } else if ranges.is_empty() {
            self.search_count.set_text("No results");
        } else {
            self.search_count.set_text(&format!(
                "{}/{}",
                self.search_index.get() + 1,
                ranges.len()
            ));
        }
    }

    fn select_match(self: &Rc<Self>, index: usize) {
        let range = self.search_ranges.borrow().get(index).copied();
        if let Some((start, end)) = range {
            let mut start = self.buffer.iter_at_offset(start);
            let end = self.buffer.iter_at_offset(end);
            self.buffer.select_range(&start, &end);
            self.text_view
                .scroll_to_iter(&mut start, 0.0, true, 0.5, 0.5);
        }
    }

    fn next_match(self: &Rc<Self>) {
        let len = self.search_ranges.borrow().len();
        if len == 0 {
            return;
        }
        let index = (self.search_index.get() + 1) % len;
        self.search_index.set(index);
        self.select_match(index);
        self.update_search_count();
    }

    fn prev_match(self: &Rc<Self>) {
        let len = self.search_ranges.borrow().len();
        if len == 0 {
            return;
        }
        let index = (self.search_index.get() + len - 1) % len;
        self.search_index.set(index);
        self.select_match(index);
        self.update_search_count();
    }

    fn clear_search(self: &Rc<Self>) {
        self.buffer.remove_tag(
            &self.search_tag,
            &self.buffer.start_iter(),
            &self.buffer.end_iter(),
        );
        self.search_ranges.borrow_mut().clear();
        self.search_index.set(0);
        self.search_count.set_text("");
    }

    fn show_find(self: &Rc<Self>) {
        self.search_bar.set_search_mode(true);
        self.search_entry.grab_focus();
        self.search_entry.select_region(0, -1);
    }

    fn refresh_frequency_if_open(self: &Rc<Self>) {
        if self.freq_popover.is_visible() {
            self.rebuild_frequency();
        }
    }

    fn rebuild_frequency(self: &Rc<Self>) {
        while let Some(child) = self.freq_grid.first_child() {
            self.freq_grid.remove(&child);
        }

        let text = self.buffer_text();
        let forbidden = self.state.borrow().forbidden.clone();
        let stats = lipogram::stats(&text, &forbidden);

        for (index, letter) in ('a'..='z').enumerate() {
            let count = stats.letters[index];
            let label = gtk::Label::new(Some(&format!("{letter}  {count}")));
            label.set_xalign(0.0);
            label.add_css_class("caption");
            if forbidden.contains(letter) {
                label.add_css_class("error");
            } else if count == 0 {
                label.add_css_class("dim-label");
            }
            self.freq_grid
                .attach(&label, (index % 4) as i32, (index / 4) as i32, 1, 1);
        }

        let used = stats.letters.iter().filter(|count| **count > 0).count();
        let summary = gtk::Label::new(Some(&format!("{used} of 26 letters used")));
        summary.add_css_class("caption");
        summary.add_css_class("dim-label");
        self.freq_grid.attach(&summary, 0, 7, 4, 1);
    }

    fn rebuild_recent_menu(self: &Rc<Self>) {
        self.recent_menu.remove_all();
        let recent = self.state.borrow().recent.clone();
        if recent.is_empty() {
            self.recent_menu.append(Some("No Recent Files"), None);
            return;
        }

        for path in recent {
            let item = gio::MenuItem::new(Some(&document::file_name(&path)), None);
            let target = path.to_string_lossy().to_string().to_variant();
            item.set_action_and_target_value(Some("win.open-recent"), Some(&target));
            self.recent_menu.append_item(&item);
        }
    }

    fn confirm_discard(self: &Rc<Self>, then: Box<dyn FnOnce()>) {
        if !self.state.borrow().dirty {
            then();
            return;
        }

        let dialog = adw::AlertDialog::new(
            Some("Save changes?"),
            Some("Your changes will be lost if you don’t save them."),
        );
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("discard", "Discard");
        dialog.add_response("save", "Save");
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        dialog.set_default_response(Some("save"));

        let ui = self.clone();
        let mut then = Some(then);
        dialog.choose(
            &self.window,
            None::<&gio::Cancellable>,
            move |response| match response.as_str() {
                "discard" => {
                    if let Some(action) = then.take() {
                        action();
                    }
                }
                "save" => {
                    ui.save(false, then.take());
                }
                _ => {}
            },
        );
    }

    fn confirm_close(self: &Rc<Self>) {
        if !self.state.borrow().dirty {
            self.close_now();
            return;
        }

        let dialog = adw::AlertDialog::new(
            Some("Save changes?"),
            Some("Your changes will be lost if you don’t save them."),
        );
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("discard", "Discard");
        dialog.add_response("save", "Save");
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        dialog.set_default_response(Some("save"));

        let ui = self.clone();
        dialog.choose(
            &self.window,
            None::<&gio::Cancellable>,
            move |response| match response.as_str() {
                "discard" => {
                    let _ = fs::remove_file(Config::recovery_path());
                    ui.close_now();
                }
                "save" => {
                    let ui_after = ui.clone();
                    ui.save(
                        false,
                        Some(Box::new(move || {
                            ui_after.close_now();
                        })),
                    );
                }
                _ => {}
            },
        );
    }

    fn close_now(self: &Rc<Self>) {
        self.allow_close.set(true);
        self.persist_window_state();
        self.persist();
        self.window.close();
    }

    fn run_pending(self: &Rc<Self>) {
        if let Some(action) = self.pending_action.borrow_mut().take() {
            action();
        }
    }

    fn write_to_path(self: &Rc<Self>, path: PathBuf, explicit: bool) {
        let path = document::absolute(&path);
        let contents = self.buffer_text();
        let retention = self.state.borrow().backup_retention;

        let backup_warning = if explicit {
            document::backup_file(&path, &Config::backup_dir(), retention).err()
        } else {
            None
        };

        match document::atomic_write(&path, &contents) {
            Ok(()) => {
                let time = document::time_label();
                let mtime = document::mtime(&path);
                {
                    let mut state = self.state.borrow_mut();
                    state.path = Some(path.clone());
                    state.dirty = false;
                    state.last_action_label = Some(format!("Saved {time}"));
                    state.last_draft_at = None;
                    state.last_saved_mtime = mtime;
                    state.last_file = Some(path.clone());
                    state.remember_recent(&path);
                }

                let _ = fs::remove_file(Config::recovery_path());
                self.update_title();
                self.refresh_stats();
                self.refresh_frequency_if_open();

                if explicit {
                    self.persist();
                    self.rebuild_recent_menu();
                    let name = document::file_name(&path);
                    match backup_warning {
                        Some(error) => {
                            self.toast(&format!("Saved {name} · backup failed: {error}"))
                        }
                        None => self.toast(&format!("Saved {name}")),
                    }
                    self.run_pending();
                }
            }
            Err(error) => {
                self.pending_action.take();
                self.alert("Could not save", &error);
            }
        }
    }

    fn choose_save_path(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::new();
        dialog.set_title("Save Lipogram");
        dialog.set_accept_label(Some("Save"));

        let initial_name = self
            .state
            .borrow()
            .path
            .as_ref()
            .map(|path| document::file_name(path))
            .unwrap_or_else(|| DEFAULT_FILE_NAME.to_string());
        dialog.set_initial_name(Some(&initial_name));

        if let Some(path) = self.state.borrow().path.clone() {
            if let Some(parent) = path.parent() {
                dialog.set_initial_folder(Some(&gio::File::for_path(parent)));
            }
        }

        let ui = self.clone();
        dialog.save(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |result| match result {
                Ok(file) => {
                    if let Some(path) = file.path() {
                        ui.write_to_path(path, true);
                    } else {
                        ui.pending_action.take();
                        ui.alert(
                            "Could not save",
                            "The selected location is not a local file.",
                        );
                    }
                }
                Err(error) => {
                    ui.pending_action.take();
                    if !error.matches(gio::IOErrorEnum::Cancelled) {
                        ui.alert("Could not save", &error.to_string());
                    }
                }
            },
        );
    }

    fn save(self: &Rc<Self>, save_as: bool, then: Option<Box<dyn FnOnce()>>) {
        self.pending_action.replace(then);
        let path = if save_as {
            None
        } else {
            self.state.borrow().path.clone()
        };

        match path {
            Some(path) if self.file_changed_on_disk() => self.prompt_overwrite(path),
            Some(path) => self.write_to_path(path, true),
            None => self.choose_save_path(),
        }
    }

    fn file_changed_on_disk(&self) -> bool {
        let state = self.state.borrow();
        match (&state.path, state.last_saved_mtime) {
            (Some(path), Some(saved)) => document::mtime(path) != Some(saved),
            _ => false,
        }
    }

    fn prompt_overwrite(self: &Rc<Self>, path: PathBuf) {
        let name = document::file_name(&path);
        let dialog = adw::AlertDialog::new(
            Some("File changed on disk"),
            Some(&format!(
                "{name} was changed by another program since you opened it.\n\nOverwrite those changes?"
            )),
        );
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("overwrite", "Overwrite");
        dialog.set_response_appearance("overwrite", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        dialog.set_default_response(Some("cancel"));

        let ui = self.clone();
        dialog.choose(&self.window, None::<&gio::Cancellable>, move |response| {
            if response.as_str() == "overwrite" {
                ui.write_to_path(path.clone(), true);
            } else {
                ui.pending_action.take();
            }
        });
    }

    fn autosave_now(self: &Rc<Self>) {
        if !self.state.borrow().autosave || !self.state.borrow().dirty {
            return;
        }

        let path = self.state.borrow().path.clone();
        if let Some(path) = path {
            if self.file_changed_on_disk() {
                self.flash_status("Autosave paused: file changed on disk");
                return;
            }

            let contents = self.buffer_text();
            match document::atomic_write(&path, &contents) {
                Ok(()) => {
                    let time = document::time_label();
                    let mtime = document::mtime(&path);
                    {
                        let mut state = self.state.borrow_mut();
                        state.dirty = false;
                        state.last_action_label = Some(format!("Saved {time}"));
                        state.last_draft_at = None;
                        state.last_saved_mtime = mtime;
                        state.last_file = Some(path.clone());
                    }
                    self.update_title();
                }
                Err(_) => {
                    self.flash_status("Autosave failed");
                }
            }
        } else {
            let contents = self.buffer_text();
            if document::atomic_write(&Config::recovery_path(), &contents).is_ok() {
                let time = document::time_label();
                self.state.borrow_mut().last_draft_at = Some(time);
                self.update_title();
            }
        }
    }

    fn load_path(self: &Rc<Self>, path: PathBuf) {
        let path = document::absolute(&path);
        match document::read_file(&path) {
            Ok(text) => {
                self.set_text(&text);
                let time = document::time_label();
                let mtime = document::mtime(&path);
                {
                    let mut state = self.state.borrow_mut();
                    state.path = Some(path.clone());
                    state.dirty = false;
                    state.last_action_label = Some(format!("Opened {time}"));
                    state.last_draft_at = None;
                    state.last_saved_mtime = mtime;
                    state.last_file = Some(path.clone());
                    state.remember_recent(&path);
                }

                let _ = fs::remove_file(Config::recovery_path());
                self.refresh_all();
                self.pause_block_for_violations();
                self.persist();
                self.rebuild_recent_menu();
                self.toast(&format!("Opened {}", document::file_name(&path)));
            }
            Err(error) => self.alert("Could not open file", &error),
        }
    }

    pub fn request_open(self: &Rc<Self>, path: PathBuf) {
        let ui = self.clone();
        self.confirm_discard(Box::new(move || ui.load_path(path)));
    }

    fn open_dialog(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::new();
        dialog.set_title("Open Lipogram");
        dialog.set_accept_label(Some("Open"));

        if let Some(path) = self.state.borrow().path.as_ref() {
            if let Some(parent) = path.parent() {
                dialog.set_initial_folder(Some(&gio::File::for_path(parent)));
            }
        }

        let ui = self.clone();
        dialog.open(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |result| match result {
                Ok(file) => {
                    if let Some(path) = file.path() {
                        ui.request_open(path);
                    } else {
                        ui.alert("Could not open file", "Only local files are supported.");
                    }
                }
                Err(error) => {
                    if !error.matches(gio::IOErrorEnum::Cancelled) {
                        ui.alert("Could not open file", &error.to_string());
                    }
                }
            },
        );
    }

    fn new_empty(self: &Rc<Self>) {
        self.set_text("");
        {
            let mut state = self.state.borrow_mut();
            state.path = None;
            state.dirty = false;
            state.last_action_label = None;
            state.last_draft_at = None;
            state.last_saved_mtime = None;
        }
        let _ = fs::remove_file(Config::recovery_path());
        self.refresh_all();
    }

    fn new_document(self: &Rc<Self>) {
        let ui = self.clone();
        self.confirm_discard(Box::new(move || ui.new_empty()));
    }

    fn open_initial(self: &Rc<Self>) {
        if let Some(last) = self.state.borrow().last_file.clone() {
            if last.is_file() {
                self.load_path(last);
                return;
            }
        }
        self.new_empty();
    }

    fn offer_recovery(self: &Rc<Self>) {
        let draft = match fs::read_to_string(Config::recovery_path()) {
            Ok(draft) if !draft.is_empty() => draft,
            _ => {
                let _ = fs::remove_file(Config::recovery_path());
                self.open_initial();
                return;
            }
        };

        let dialog = adw::AlertDialog::new(
            Some("Recover unsaved draft?"),
            Some("A draft from a previous session was found."),
        );
        dialog.add_response("discard", "Discard");
        dialog.add_response("restore", "Restore");
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("discard");
        dialog.set_default_response(Some("restore"));

        let ui = self.clone();
        dialog.choose(&self.window, None::<&gio::Cancellable>, move |response| {
            if response.as_str() == "restore" {
                ui.set_text(&draft);
                {
                    let mut state = ui.state.borrow_mut();
                    state.path = None;
                    state.dirty = true;
                    state.last_action_label = None;
                    state.last_draft_at = Some(document::time_label());
                }
                ui.refresh_all();
                ui.pause_block_for_violations();
                ui.toast("Recovered unsaved draft");
            } else {
                let _ = fs::remove_file(Config::recovery_path());
                ui.open_initial();
            }
        });
    }

    fn startup(self: &Rc<Self>, initial: Option<PathBuf>) {
        self.rebuild_recent_menu();
        self.refresh_all();

        if let Some(path) = initial {
            self.load_path(path);
        } else if Config::recovery_path().exists() {
            self.offer_recovery();
        } else {
            self.open_initial();
        }
    }

    fn show_find_action(self: &Rc<Self>) {
        self.show_find();
    }

    fn show_shortcuts(self: &Rc<Self>) {
        let dialog = adw::AlertDialog::new(
            Some("Keyboard Shortcuts"),
            Some(
                "Ctrl+N    New document\n\
                 Ctrl+O    Open file\n\
                 Ctrl+S    Save\n\
                 Ctrl+Shift+S    Save as\n\
                 Ctrl+F    Find\n\
                 Ctrl+Z    Undo\n\
                 Ctrl+Shift+Z    Redo\n\
                 Ctrl++ / Ctrl+-    Zoom\n\
                 Ctrl+0    Reset zoom\n\
                 Ctrl+Q    Quit",
            ),
        );
        dialog.add_response("close", "Close");
        dialog.set_close_response("close");
        dialog.set_default_response(Some("close"));
        dialog.choose(&self.window, None::<&gio::Cancellable>, |_| {});
    }

    fn show_about(self: &Rc<Self>) {
        let about = adw::AboutDialog::new();
        about.set_application_name(APP_NAME);
        about.set_application_icon(APP_ICON);
        about.set_developer_name("Mateo Grgic");
        about.set_developers(&["Mateo Grgic"]);
        about.set_version(env!("CARGO_PKG_VERSION"));
        about.present(Some(&self.window));
    }

    fn show_preferences(self: &Rc<Self>) {
        if let Some(window) = self.prefs_window.borrow().as_ref() {
            window.present();
            return;
        }

        let window = adw::PreferencesWindow::builder()
            .transient_for(&self.window)
            .modal(true)
            .hide_on_close(true)
            .search_enabled(false)
            .build();
        window.set_title(Some("Preferences"));

        let behavior = adw::PreferencesPage::new();
        behavior.set_title("Behavior");
        behavior.set_icon_name(Some("preferences-system-symbolic"));

        let editing = adw::PreferencesGroup::new();
        editing.set_title("Editing");

        let autosave = adw::SwitchRow::builder()
            .title("Autosave")
            .subtitle("Save automatically two seconds after you stop typing")
            .active(self.state.borrow().autosave)
            .build();
        autosave.connect_active_notify({
            let ui = self.clone();
            move |row| {
                let active = row.is_active();
                ui.state.borrow_mut().autosave = active;
                ui.schedule_config_save();
                if active {
                    ui.schedule_autosave();
                }
            }
        });
        editing.add(&autosave);

        let retention = adw::SpinRow::new(
            Some(&gtk::Adjustment::new(
                self.state.borrow().backup_retention as f64,
                1.0,
                100.0,
                1.0,
                5.0,
                0.0,
            )),
            1.0,
            0,
        );
        retention.set_title("Keep backups");
        retention.set_subtitle("Timestamped copies kept per file");
        retention.connect_value_notify({
            let ui = self.clone();
            move |row| {
                ui.state.borrow_mut().backup_retention =
                    row.value().round().clamp(1.0, 100.0) as usize;
                ui.schedule_config_save();
            }
        });
        editing.add(&retention);

        let backups = adw::ActionRow::builder()
            .title("Backups folder")
            .subtitle(Config::backup_dir().display().to_string())
            .build();
        backups.set_subtitle_selectable(true);
        editing.add(&backups);

        behavior.add(&editing);

        let appearance = adw::PreferencesPage::new();
        appearance.set_title("Appearance");
        appearance.set_icon_name(Some("applications-graphics-symbolic"));

        let font = adw::PreferencesGroup::new();
        font.set_title("Editor");

        let font_size = adw::SpinRow::new(
            Some(&gtk::Adjustment::new(
                self.state.borrow().font_size as f64,
                10.0,
                36.0,
                1.0,
                2.0,
                0.0,
            )),
            1.0,
            0,
        );
        font_size.set_title("Font size");
        font_size.set_subtitle("In pixels");
        font_size.connect_value_notify({
            let ui = self.clone();
            move |row| {
                ui.state.borrow_mut().font_size = row.value().round().clamp(10.0, 36.0) as i32;
                ui.apply_font_size();
                ui.schedule_config_save();
            }
        });
        font.add(&font_size);

        appearance.add(&font);

        let about = adw::PreferencesPage::new();
        about.set_title("About");
        about.set_icon_name(Some("help-about-symbolic"));

        let about_group = adw::PreferencesGroup::new();
        let shortcuts = adw::ActionRow::builder()
            .title("Keyboard Shortcuts")
            .build();
        shortcuts.set_activatable(true);
        shortcuts.connect_activated({
            let ui = self.clone();
            move |_| ui.show_shortcuts()
        });
        about_group.add(&shortcuts);

        let about_row = adw::ActionRow::builder()
            .title("About Lipogram Editor")
            .build();
        about_row.set_activatable(true);
        about_row.connect_activated({
            let ui = self.clone();
            move |_| ui.show_about()
        });
        about_group.add(&about_row);

        about.add(&about_group);

        window.add(&behavior);
        window.add(&appearance);
        window.add(&about);
        window.present();
        self.prefs_window.borrow_mut().replace(window);
    }

    fn wire(self: &Rc<Self>, app: &adw::Application) {
        let window = self.window.clone();

        add_action(&window, "new", None, {
            let ui = self.clone();
            move |_, _| ui.new_document()
        });

        add_action(&window, "open", None, {
            let ui = self.clone();
            move |_, _| ui.open_dialog()
        });

        add_action(&window, "open-recent", Some(glib::VariantTy::STRING), {
            let ui = self.clone();
            move |_, parameter| {
                if let Some(path) = parameter.and_then(|value| value.get::<String>()) {
                    ui.request_open(PathBuf::from(path));
                }
            }
        });

        add_action(&window, "save", None, {
            let ui = self.clone();
            move |_, _| ui.save(false, None)
        });

        add_action(&window, "save-as", None, {
            let ui = self.clone();
            move |_, _| ui.save(true, None)
        });

        let undo = gio::SimpleAction::new("undo", None);
        undo.set_enabled(self.buffer.can_undo());
        undo.connect_activate({
            let buffer = self.buffer.clone();
            move |_, _| buffer.undo()
        });
        self.buffer.connect_can_undo_notify({
            let action = undo.clone();
            move |buffer| action.set_enabled(buffer.can_undo())
        });
        window.add_action(&undo);

        let redo = gio::SimpleAction::new("redo", None);
        redo.set_enabled(self.buffer.can_redo());
        redo.connect_activate({
            let buffer = self.buffer.clone();
            move |_, _| buffer.redo()
        });
        self.buffer.connect_can_redo_notify({
            let action = redo.clone();
            move |buffer| action.set_enabled(buffer.can_redo())
        });
        window.add_action(&redo);

        add_action(&window, "find", None, {
            let ui = self.clone();
            move |_, _| ui.show_find_action()
        });

        add_action(&window, "zoom-in", None, {
            let ui = self.clone();
            move |_, _| ui.zoom(1)
        });

        add_action(&window, "zoom-out", None, {
            let ui = self.clone();
            move |_, _| ui.zoom(-1)
        });

        add_action(&window, "zoom-reset", None, {
            let ui = self.clone();
            move |_, _| ui.reset_zoom()
        });

        add_action(&window, "preferences", None, {
            let ui = self.clone();
            move |_, _| ui.show_preferences()
        });

        add_action(&window, "shortcuts", None, {
            let ui = self.clone();
            move |_, _| ui.show_shortcuts()
        });

        add_action(&window, "about", None, {
            let ui = self.clone();
            move |_, _| ui.show_about()
        });

        add_action(&window, "quit", None, {
            let ui = self.clone();
            move |_, _| ui.window.close()
        });

        app.set_accels_for_action("win.new", &["<Control>n"]);
        app.set_accels_for_action("win.open", &["<Control>o"]);
        app.set_accels_for_action("win.save", &["<Control>s"]);
        app.set_accels_for_action("win.save-as", &["<Control><Shift>s"]);
        app.set_accels_for_action("win.quit", &["<Control>q"]);
        app.set_accels_for_action("win.find", &["<Control>f"]);
        app.set_accels_for_action("win.undo", &["<Control>z"]);
        app.set_accels_for_action("win.redo", &["<Control><Shift>z", "<Control>y"]);
        app.set_accels_for_action("win.zoom-in", &["<Control>plus", "<Control>equal"]);
        app.set_accels_for_action("win.zoom-out", &["<Control>minus"]);
        app.set_accels_for_action("win.zoom-reset", &["<Control>0"]);

        self.clear_button.connect_clicked({
            let ui = self.clone();
            move |_| ui.forbidden_entry.set_text("")
        });

        self.search_prev.connect_clicked({
            let ui = self.clone();
            move |_| ui.prev_match()
        });

        self.search_next.connect_clicked({
            let ui = self.clone();
            move |_| ui.next_match()
        });

        self.freq_button.connect_clicked({
            let ui = self.clone();
            move |_| {
                ui.rebuild_frequency();
                ui.freq_popover.popup();
            }
        });

        self.freq_popover.connect_show({
            let ui = self.clone();
            move |_| ui.rebuild_frequency()
        });

        self.forbidden_entry.connect_changed({
            let ui = self.clone();
            move |entry| {
                let raw = entry.text().to_string();
                ui.on_forbidden_changed(&raw);
            }
        });

        self.forbidden_entry.connect_activate({
            let ui = self.clone();
            move |entry| {
                let normalized = ui.state.borrow().forbidden.display_string();
                if entry.text() != normalized {
                    entry.set_text(&normalized);
                }
            }
        });

        self.block_switch.connect_active_notify({
            let ui = self.clone();
            move |_| ui.on_block_switch()
        });

        self.buffer.connect_changed({
            let ui = self.clone();
            move |_| ui.on_buffer_changed()
        });

        self.buffer.connect_cursor_position_notify({
            let ui = self.clone();
            move |_| ui.schedule_stats()
        });

        self.search_entry.connect_search_changed({
            let ui = self.clone();
            move |_| ui.schedule_search()
        });

        self.search_entry.connect_activate({
            let ui = self.clone();
            move |_| ui.next_match()
        });

        self.match_case.connect_toggled({
            let ui = self.clone();
            move |_| ui.schedule_search()
        });

        self.search_bar.connect_search_mode_enabled_notify({
            let ui = self.clone();
            move |bar| {
                if !bar.is_search_mode() {
                    ui.clear_search();
                }
            }
        });

        let key_controller = gtk::EventControllerKey::new();
        key_controller.set_propagation_phase(gtk::PropagationPhase::Capture);
        key_controller.connect_key_pressed({
            let ui = self.clone();
            move |_, keyval, _, modifiers| {
                if modifiers.intersects(
                    gdk::ModifierType::CONTROL_MASK
                        | gdk::ModifierType::ALT_MASK
                        | gdk::ModifierType::SUPER_MASK,
                ) {
                    return glib::Propagation::Proceed;
                }

                if !ui.state.borrow().block_mode {
                    return glib::Propagation::Proceed;
                }

                if let Some(character) = keyval.to_unicode() {
                    let forbidden = ui.state.borrow().forbidden.clone();
                    if forbidden.contains(character) {
                        ui.flash_status(&format!("“{character}” is forbidden"));
                        return glib::Propagation::Stop;
                    }
                }

                glib::Propagation::Proceed
            }
        });
        self.text_view.add_controller(key_controller);

        let drop_target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        drop_target.connect_drop({
            let ui = self.clone();
            move |_, value, _, _| {
                let Some(files) = value.get::<gdk::FileList>().ok() else {
                    return false;
                };
                let Some(path) = files.files().first().and_then(|file| file.path()) else {
                    return false;
                };
                ui.request_open(path);
                true
            }
        });
        self.text_view.add_controller(drop_target);

        self.window.connect_close_request({
            let ui = self.clone();
            move |_| {
                ui.persist_window_state();
                ui.persist();

                if ui.allow_close.get() || !ui.state.borrow().dirty {
                    glib::Propagation::Proceed
                } else {
                    ui.confirm_close();
                    glib::Propagation::Stop
                }
            }
        });
    }
}

fn forbidden_tooltip(forbidden: &ForbiddenSet) -> String {
    if forbidden.is_empty() {
        "No forbidden letters".to_string()
    } else {
        format!(
            "{} forbidden letter{}: {}",
            forbidden.len(),
            if forbidden.len() == 1 { "" } else { "s" },
            forbidden.display_string()
        )
    }
}

fn add_action<F>(
    window: &adw::ApplicationWindow,
    name: &str,
    parameter_type: Option<&glib::VariantTy>,
    callback: F,
) where
    F: Fn(&gio::SimpleAction, Option<&glib::Variant>) + 'static,
{
    let action = gio::SimpleAction::new(name, parameter_type);
    action.connect_activate(callback);
    window.add_action(&action);
}

pub fn build(app: &adw::Application, initial: Option<PathBuf>) -> Rc<AppUi> {
    let config = Config::load();
    let state = State::from_config(config);

    let buffer = gtk::TextBuffer::new(None::<&gtk::TextTagTable>);
    buffer.set_enable_undo(true);

    let forbidden_tag = gtk::TextTag::new(Some("forbidden"));
    forbidden_tag.set_underline(pango::Underline::Error);
    if let Ok(color) = gdk::RGBA::parse("#e01b24") {
        forbidden_tag.set_underline_rgba(Some(&color));
    }
    buffer.tag_table().add(&forbidden_tag);

    let search_tag = gtk::TextTag::new(Some("search"));
    search_tag.set_background_rgba(Some(&gdk::RGBA::new(1.0, 0.78, 0.0, 0.35)));
    buffer.tag_table().add(&search_tag);

    let text_view = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::Word)
        .left_margin(24)
        .right_margin(24)
        .top_margin(18)
        .bottom_margin(18)
        .build();
    text_view.set_buffer(Some(&buffer));
    text_view.add_css_class("editor");

    let scrolled = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .build();
    scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scrolled.add_css_class("editor-scroll");
    scrolled.set_child(Some(&text_view));

    let search_entry = gtk::SearchEntry::builder()
        .hexpand(true)
        .placeholder_text("Find in text")
        .build();

    let search_count = gtk::Label::new(None);
    search_count.add_css_class("caption");
    search_count.add_css_class("dim-label");

    let search_prev = gtk::Button::builder()
        .icon_name("go-up-symbolic")
        .tooltip_text("Previous match")
        .build();
    let search_next = gtk::Button::builder()
        .icon_name("go-down-symbolic")
        .tooltip_text("Next match")
        .build();

    let match_case = gtk::ToggleButton::builder()
        .label("Aa")
        .tooltip_text("Match case")
        .build();

    let search_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    search_box.append(&search_entry);
    search_box.append(&search_count);
    search_box.append(&search_prev);
    search_box.append(&search_next);
    search_box.append(&match_case);

    let search_bar = gtk::SearchBar::new();
    search_bar.set_show_close_button(true);
    search_bar.connect_entry(&search_entry);
    search_bar.set_child(Some(&search_box));

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let empty_hint = gtk::Label::new(Some("Start typing…"));
    empty_hint.add_css_class("title-3");
    empty_hint.add_css_class("dim-label");
    empty_hint.set_halign(gtk::Align::Center);
    empty_hint.set_valign(gtk::Align::Center);
    empty_hint.set_can_target(false);

    let editor_overlay = gtk::Overlay::new();
    editor_overlay.set_vexpand(true);
    editor_overlay.set_child(Some(&scrolled));
    editor_overlay.add_overlay(&empty_hint);

    content.append(&search_bar);
    content.append(&editor_overlay);

    let title_label = gtk::Label::builder()
        .xalign(0.0)
        .ellipsize(pango::EllipsizeMode::Middle)
        .max_width_chars(42)
        .build();
    title_label.add_css_class("heading");

    let subtitle_label = gtk::Label::builder().xalign(0.0).build();
    subtitle_label.add_css_class("caption");
    subtitle_label.add_css_class("dim-label");

    let title_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    title_box.append(&title_label);
    title_box.append(&subtitle_label);

    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&title_box));

    let new_button = gtk::Button::builder()
        .icon_name("document-new-symbolic")
        .tooltip_text("New (Ctrl+N)")
        .build();
    new_button.set_action_name(Some("win.new"));

    let open_button = gtk::Button::builder()
        .icon_name("document-open-symbolic")
        .tooltip_text("Open (Ctrl+O)")
        .build();
    open_button.set_action_name(Some("win.open"));

    let find_button = gtk::Button::builder()
        .icon_name("edit-find-symbolic")
        .tooltip_text("Find (Ctrl+F)")
        .build();
    find_button.set_action_name(Some("win.find"));

    let save_button = gtk::Button::builder()
        .icon_name("document-save-symbolic")
        .tooltip_text("Save (Ctrl+S)")
        .build();
    save_button.set_action_name(Some("win.save"));

    let recent_menu = gio::Menu::new();
    let file_menu = gio::Menu::new();
    file_menu.append(Some("New"), Some("win.new"));
    file_menu.append(Some("Open…"), Some("win.open"));
    file_menu.append_submenu(Some("Open Recent"), &recent_menu);
    file_menu.append(Some("Save"), Some("win.save"));
    file_menu.append(Some("Save As…"), Some("win.save-as"));
    file_menu.append(Some("Quit"), Some("win.quit"));

    let edit_menu = gio::Menu::new();
    edit_menu.append(Some("Undo"), Some("win.undo"));
    edit_menu.append(Some("Redo"), Some("win.redo"));
    edit_menu.append(Some("Find…"), Some("win.find"));
    edit_menu.append(Some("Zoom In"), Some("win.zoom-in"));
    edit_menu.append(Some("Zoom Out"), Some("win.zoom-out"));
    edit_menu.append(Some("Reset Zoom"), Some("win.zoom-reset"));
    edit_menu.append(Some("Preferences…"), Some("win.preferences"));

    let help_menu = gio::Menu::new();
    help_menu.append(Some("Keyboard Shortcuts"), Some("win.shortcuts"));
    help_menu.append(Some("About Lipogram Editor"), Some("win.about"));

    let menu = gio::Menu::new();
    menu.append_section(None, &file_menu);
    menu.append_section(None, &edit_menu);
    menu.append_section(None, &help_menu);

    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("Menu")
        .build();
    menu_button.set_menu_model(Some(&menu));

    header.pack_start(&new_button);
    header.pack_start(&open_button);
    header.pack_start(&find_button);
    header.pack_end(&menu_button);
    header.pack_end(&save_button);

    let forbidden_label = gtk::Label::new(Some("Forbidden"));
    forbidden_label.add_css_class("dim-label");

    let forbidden_entry = gtk::Entry::builder()
        .hexpand(true)
        .placeholder_text("e, t, a")
        .tooltip_text("Comma- or space-separated letters to forbid")
        .build();
    forbidden_entry.set_text(&state.forbidden.display_string());
    forbidden_entry.set_tooltip_text(Some(&forbidden_tooltip(&state.forbidden)));

    let clear_button = gtk::Button::builder()
        .icon_name("edit-clear-symbolic")
        .tooltip_text("Clear forbidden letters")
        .build();

    let block_label = gtk::Label::new(Some("Block typing"));
    block_label.add_css_class("caption");

    let block_switch = gtk::Switch::builder()
        .valign(gtk::Align::Center)
        .active(state.block_mode)
        .build();

    let forbidden_bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    forbidden_bar.add_css_class("forbidden-bar");
    forbidden_bar.append(&forbidden_label);
    forbidden_bar.append(&forbidden_entry);
    forbidden_bar.append(&clear_button);
    forbidden_bar.append(&block_label);
    forbidden_bar.append(&block_switch);

    let status_label = gtk::Label::new(None);
    status_label.add_css_class("caption");
    status_label.set_width_chars(28);
    status_label.set_ellipsize(pango::EllipsizeMode::End);
    status_label.set_xalign(0.0);

    let stats_label = gtk::Label::new(None);
    stats_label.add_css_class("caption");
    stats_label.add_css_class("dim-label");
    stats_label.set_xalign(0.0);

    let freq_button = gtk::Button::builder()
        .label("Aa")
        .tooltip_text("Letter frequency")
        .build();
    freq_button.add_css_class("flat");

    let freq_grid = gtk::Grid::builder()
        .row_spacing(2)
        .column_spacing(12)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(12)
        .margin_end(12)
        .build();
    let freq_popover = gtk::Popover::new();
    freq_popover.set_child(Some(&freq_grid));
    freq_popover.set_parent(&freq_button);

    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    footer.add_css_class("footer");
    footer.append(&stats_label);
    footer.append(&status_label);

    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    footer.append(&spacer);
    footer.append(&freq_button);

    let toolbar_view = adw::ToolbarView::new();
    toolbar_view.add_top_bar(&header);
    toolbar_view.add_top_bar(&forbidden_bar);
    toolbar_view.add_bottom_bar(&footer);
    toolbar_view.set_content(Some(&content));

    let toast_overlay = adw::ToastOverlay::new();
    toast_overlay.set_child(Some(&toolbar_view));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(APP_NAME)
        .default_width(state.window_width)
        .default_height(state.window_height)
        .content(&toast_overlay)
        .build();
    window.set_icon_name(Some(APP_ICON));

    search_bar.set_key_capture_widget(Some(&window));

    let css_provider = gtk::CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css_provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }

    let maximized = state.maximized;
    let ui = Rc::new(AppUi {
        window,
        buffer,
        text_view,
        empty_hint,
        toast_overlay,
        title_label,
        subtitle_label,
        forbidden_entry,
        clear_button,
        block_switch,
        status_label,
        stats_label,
        search_bar,
        search_entry,
        search_count,
        search_prev,
        search_next,
        match_case,
        freq_button,
        freq_popover,
        freq_grid,
        recent_menu,
        forbidden_tag,
        search_tag,
        css_provider,
        state: RefCell::new(state),
        search_ranges: RefCell::new(Vec::new()),
        search_index: Cell::new(0),
        scan_source: RefCell::new(None),
        stats_source: RefCell::new(None),
        autosave_source: RefCell::new(None),
        config_source: RefCell::new(None),
        search_source: RefCell::new(None),
        status_source: RefCell::new(None),
        pending_action: RefCell::new(None),
        prefs_window: RefCell::new(None),
        suppress_changed: Cell::new(false),
        suppress_switch: Cell::new(false),
        enforcing: Cell::new(false),
        allow_close: Cell::new(false),
    });

    ui.apply_font_size();
    ui.wire(app);
    ui.update_title();
    ui.refresh_all();
    ui.window.present();
    if maximized {
        ui.window.maximize();
    }
    ui.startup(initial);

    ui
}
