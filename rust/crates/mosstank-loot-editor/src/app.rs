//! The editor window: the rule list on the left, the selected rule's
//! requirements as cards in the middle, the salvage-combine settings on a
//! tab of their own.

use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui::{
    self, Align, Color32, Key, KeyboardShortcut, Modifiers, PopupCloseBehavior, RichText, TextEdit,
    Ui, ViewportCommand,
};
use mosstank_formats::utl::{LootAction, LootRule, VtankLootRequirement};

use crate::document::{self, Document};
use crate::keys::{self, KeyKind, Named};
use crate::mode::{self, MODES, Mode};
use crate::schema::{self, Field, Group, KINDS};
use crate::tools;

const ROW_HEIGHT: f32 = 22.0;

/// A rule whose action the mode's tool does not act on.
const IGNORED: Color32 = Color32::from_rgb(200, 120, 110);

fn action_color(action: LootAction, ignored: bool) -> Color32 {
    if ignored {
        return IGNORED;
    }
    match action {
        LootAction::Keep | LootAction::KeepUpTo => Color32::from_rgb(90, 190, 110),
        LootAction::Salvage => Color32::from_rgb(230, 150, 60),
        LootAction::Sell => Color32::from_rgb(220, 200, 70),
        LootAction::Read => Color32::from_rgb(100, 160, 240),
        LootAction::NoLoot => Color32::GRAY,
        _ => Color32::from_rgb(180, 130, 220),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Rules,
    Salvage,
}

/// Something that would throw away unsaved changes, waiting on the user.
#[derive(Debug, Clone)]
enum Pending {
    New,
    Open(Option<PathBuf>),
    Quit,
}

/// The editor.
#[derive(Debug)]
pub struct EditorApp {
    doc: Document,
    selected: Option<usize>,
    filter: String,
    tab: Tab,
    status: Option<(String, bool)>,
    pending: Option<Pending>,
    quitting: bool,
    /// Rules whose requirements the plugin could not read, by index.
    problems: BTreeSet<usize>,
    window_title: String,
    scroll_to_selected: bool,
    /// A bulk-edit dialog that is open.
    dialog: Option<Dialog>,
    /// What the profile is for: guessed when a file opens, changed by hand.
    mode: Mode,
}

/// The Tools menu's dialogs, with what is typed in them.
#[derive(Debug, Clone)]
enum Dialog {
    PackSlots { action: LootAction, slots: String },
    SalvageRules { group: usize, workmanship: String },
    Workmanship { action: LootAction, by: String },
}

impl EditorApp {
    /// The editor, with `path` open when given.
    #[must_use]
    pub fn new(path: Option<PathBuf>) -> Self {
        let mut app = Self {
            doc: Document::default(),
            selected: None,
            filter: String::new(),
            tab: Tab::Rules,
            status: None,
            pending: None,
            quitting: false,
            problems: BTreeSet::new(),
            window_title: String::new(),
            scroll_to_selected: false,
            dialog: None,
            mode: Mode::Loot,
        };
        if let Some(path) = path {
            app.open_path(path);
        }
        app
    }

    fn info(&mut self, text: impl Into<String>) {
        self.status = Some((text.into(), false));
    }

    fn error(&mut self, text: impl Into<String>) {
        self.status = Some((text.into(), true));
    }

    fn refresh_problems(&mut self) {
        self.problems = self
            .doc
            .profile
            .rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| {
                rule.vtank_requirements
                    .iter()
                    .any(|r| schema::problem(r).is_some())
            })
            .map(|(index, _)| index)
            .collect();
    }

    fn replace_document(&mut self, doc: Document) {
        self.doc = doc;
        self.selected = (!self.doc.profile.rules.is_empty()).then_some(0);
        self.filter.clear();
        self.refresh_problems();
    }

    fn open_path(&mut self, path: PathBuf) {
        match Document::open(&path) {
            Ok(doc) => {
                let count = doc.profile.rules.len();
                self.replace_document(doc);
                self.mode = Mode::detect(&path);
                let purpose = match self.mode {
                    Mode::Loot => String::new(),
                    mode => format!(" as a {} profile", mode.label()),
                };
                self.info(format!(
                    "Opened {} ({count} rules){purpose}.",
                    path.display()
                ));
            }
            Err(error) => match Document::recover(&path) {
                Some((doc, why)) => {
                    let count = doc.profile.rules.len();
                    self.replace_document(doc);
                    self.mode = Mode::detect(&path);
                    self.error(format!(
                        "{} is damaged ({why}). Recovered the first {count} rules as a new \
                         profile: Save writes a new file, the original is left alone.",
                        path.display()
                    ));
                }
                None => self.error(format!("Could not open: {error}")),
            },
        }
    }

    fn pick_and_open(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter("Loot profile", &["utl"]);
        if let Some(dir) = self.doc.path.as_deref().and_then(std::path::Path::parent) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.open_path(path);
        }
    }

    /// Runs `action`, first asking when it would lose unsaved changes.
    fn guarded(&mut self, action: Pending) {
        let _ = self.doc.checkpoint();
        if self.doc.is_dirty() {
            self.pending = Some(action);
        } else {
            self.run(action);
        }
    }

    fn run(&mut self, action: Pending) {
        match action {
            Pending::New => {
                self.replace_document(Document::default());
                self.info("New profile.");
            }
            Pending::Open(Some(path)) => self.open_path(path),
            Pending::Open(None) => self.pick_and_open(),
            Pending::Quit => self.quitting = true,
        }
    }

    /// Saves, asking where when the profile has no file yet (or `ask`).
    /// Whether it was saved.
    fn save(&mut self, ask: bool) -> bool {
        let _ = self.doc.checkpoint();
        let path = match (&self.doc.path, ask) {
            (Some(path), false) => Some(path.clone()),
            _ => {
                let mut dialog = rfd::FileDialog::new()
                    .add_filter("Loot profile", &["utl"])
                    .set_file_name(self.doc.title());
                if let Some(dir) = self.doc.path.as_deref().and_then(std::path::Path::parent) {
                    dialog = dialog.set_directory(dir);
                }
                dialog.save_file().map(|path| {
                    if path.extension().is_none() {
                        path.with_extension("utl")
                    } else {
                        path
                    }
                })
            }
        };
        let Some(path) = path else {
            return false;
        };
        match self.doc.save_to(&path) {
            Ok(()) => {
                self.info(format!("Saved {}.", path.display()));
                true
            }
            Err(error) => {
                self.error(format!("Could not save: {error}"));
                false
            }
        }
    }

    // ----- rule operations -------------------------------------------------

    fn rules(&self) -> &[LootRule] {
        &self.doc.profile.rules
    }

    fn add_rule(&mut self) {
        let index = self.selected.map_or(self.rules().len(), |i| i + 1);
        let name = format!("New rule {}", self.rules().len() + 1);
        self.doc
            .profile
            .rules
            .insert(index, document::new_rule(&name));
        self.select(index);
        self.filter.clear();
    }

    fn duplicate_rule(&mut self) {
        let Some(index) = self.selected else { return };
        let mut copy = self.doc.profile.rules[index].clone();
        copy.name = format!("{} (copy)", copy.name);
        self.doc.profile.rules.insert(index + 1, copy);
        self.select(index + 1);
    }

    fn delete_rule(&mut self) {
        let Some(index) = self.selected else { return };
        let rule = self.doc.profile.rules.remove(index);
        let len = self.rules().len();
        self.selected = (len > 0).then(|| index.min(len - 1));
        self.info(format!(
            "Deleted \"{}\" (Ctrl+Z brings it back).",
            rule.name
        ));
    }

    fn move_rule(&mut self, up: bool) {
        let Some(index) = self.selected else { return };
        let target = if up {
            index.checked_sub(1)
        } else {
            (index + 1 < self.rules().len()).then_some(index + 1)
        };
        if let Some(target) = target {
            self.doc.profile.rules.swap(index, target);
            self.select(target);
        }
    }

    fn select(&mut self, index: usize) {
        self.selected = Some(index);
        self.scroll_to_selected = true;
    }

    fn copy_rule(&mut self, ctx: &egui::Context) {
        let Some(index) = self.selected else { return };
        let rule = self.doc.profile.rules[index].clone();
        ctx.copy_text(document::rule_to_clipboard(&rule));
        self.info(format!(
            "Copied \"{}\": paste it here, in another profile, or in VTClassic's editor.",
            rule.name
        ));
    }

    fn paste_rules(&mut self, text: &str) {
        let Some(rules) = document::rules_from_clipboard(text) else {
            self.error("The clipboard does not hold loot rules.");
            return;
        };
        let at = self.selected.map_or(self.rules().len(), |i| i + 1);
        let count = rules.len();
        for (offset, rule) in rules.into_iter().enumerate() {
            self.doc.profile.rules.insert(at + offset, rule);
        }
        self.select(at);
        self.info(format!("Pasted {count} rule(s)."));
    }

    // ----- frame -------------------------------------------------------------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let pressed = |modifiers, key| {
            ctx.input_mut(|input| input.consume_shortcut(&KeyboardShortcut::new(modifiers, key)))
        };
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
            self.save(true);
        }
        if pressed(Modifiers::COMMAND, Key::S) {
            self.save(false);
        }
        if pressed(Modifiers::COMMAND, Key::O) {
            self.guarded(Pending::Open(None));
        }
        if pressed(Modifiers::COMMAND, Key::N) {
            self.guarded(Pending::New);
        }
        if pressed(Modifiers::COMMAND, Key::F) {
            ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("rule-filter")));
        }
        if typing {
            return;
        }
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
            || pressed(Modifiers::COMMAND, Key::Y)
        {
            self.redo();
        }
        if pressed(Modifiers::COMMAND, Key::Z) {
            self.undo();
        }
        if self.tab != Tab::Rules {
            return;
        }
        if pressed(Modifiers::COMMAND, Key::D) {
            self.duplicate_rule();
        }
        if pressed(Modifiers::NONE, Key::Delete) {
            self.delete_rule();
        }
        if pressed(Modifiers::ALT, Key::ArrowUp) {
            self.move_rule(true);
        }
        if pressed(Modifiers::ALT, Key::ArrowDown) {
            self.move_rule(false);
        }
        if pressed(Modifiers::COMMAND, Key::C) {
            self.copy_rule(ctx);
        }
        let visible = self.visible_rules();
        let position = self
            .selected
            .and_then(|selected| visible.iter().position(|&index| index == selected));
        if pressed(Modifiers::NONE, Key::ArrowDown) {
            let next = position.map_or(0, |p| (p + 1).min(visible.len().saturating_sub(1)));
            if let Some(&index) = visible.get(next) {
                self.select(index);
            }
        }
        if pressed(Modifiers::NONE, Key::ArrowUp) {
            let next = position.map_or(0, |p| p.saturating_sub(1));
            if let Some(&index) = visible.get(next) {
                self.select(index);
            }
        }
        // Paste arrives as an event, not a key.
        let pasted = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Paste(text) => Some(text.clone()),
                _ => None,
            })
        });
        if let Some(text) = pasted {
            self.paste_rules(&text);
        }
    }

    fn undo(&mut self) {
        if self.doc.undo() {
            self.clamp_selection();
            self.refresh_problems();
            self.info("Undone.");
        }
    }

    fn redo(&mut self) {
        if self.doc.redo() {
            self.clamp_selection();
            self.refresh_problems();
            self.info("Redone.");
        }
    }

    fn clamp_selection(&mut self) {
        let len = self.rules().len();
        self.selected = match self.selected {
            _ if len == 0 => None,
            Some(index) => Some(index.min(len - 1)),
            None => Some(0),
        };
    }

    /// The indexes of the rules the filter lets through.
    fn visible_rules(&self) -> Vec<usize> {
        let needle = self.filter.trim().to_lowercase();
        self.rules()
            .iter()
            .enumerate()
            .filter(|(_, rule)| needle.is_empty() || rule_matches(rule, &needle, self.mode))
            .map(|(index, _)| index)
            .collect()
    }

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui
                    .add(egui::Button::new("New").shortcut_text("Ctrl+N"))
                    .clicked()
                {
                    self.guarded(Pending::New);
                }
                if ui
                    .add(egui::Button::new("Open…").shortcut_text("Ctrl+O"))
                    .clicked()
                {
                    self.guarded(Pending::Open(None));
                }
                ui.separator();
                if ui
                    .add(egui::Button::new("Save").shortcut_text("Ctrl+S"))
                    .clicked()
                {
                    self.save(false);
                }
                if ui
                    .add(egui::Button::new("Save as…").shortcut_text("Ctrl+Shift+S"))
                    .clicked()
                {
                    self.save(true);
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    self.guarded(Pending::Quit);
                }
            });
            ui.menu_button("Edit", |ui| {
                let can_undo = self.doc.can_undo();
                if ui
                    .add_enabled(can_undo, egui::Button::new("Undo").shortcut_text("Ctrl+Z"))
                    .clicked()
                {
                    self.undo();
                }
                let can_redo = self.doc.can_redo();
                if ui
                    .add_enabled(can_redo, egui::Button::new("Redo").shortcut_text("Ctrl+Y"))
                    .clicked()
                {
                    self.redo();
                }
                ui.separator();
                let has = self.selected.is_some();
                if ui.button("New rule").clicked() {
                    self.add_rule();
                }
                if ui
                    .add_enabled(
                        has,
                        egui::Button::new("Duplicate rule").shortcut_text("Ctrl+D"),
                    )
                    .clicked()
                {
                    self.duplicate_rule();
                }
                if ui
                    .add_enabled(has, egui::Button::new("Copy rule").shortcut_text("Ctrl+C"))
                    .clicked()
                {
                    self.copy_rule(ui.ctx());
                }
                if ui
                    .add_enabled(has, egui::Button::new("Delete rule").shortcut_text("Del"))
                    .clicked()
                {
                    self.delete_rule();
                }
                ui.label(RichText::new("Paste rules with Ctrl+V").weak().small());
            });
            ui.menu_button("Tools", |ui| {
                if ui
                    .button("Auto-sort rules")
                    .on_hover_text(
                        "As VTClassic sorts them: by action, then rules decided without an \
                         appraisal first, then by name.",
                    )
                    .clicked()
                {
                    if tools::auto_sort(&mut self.doc.profile.rules) {
                        self.selected = None;
                        self.info("Rules sorted (Ctrl+Z undoes it).");
                    } else {
                        self.info("The rules are already in order.");
                    }
                }
                let loot = self.mode == Mode::Loot;
                let loot_only = "For loot profiles: switch the mode to Loot to use it.";
                if ui
                    .add_enabled(loot, egui::Button::new("Add pack-slot requirements…"))
                    .on_disabled_hover_text(loot_only)
                    .clicked()
                {
                    self.dialog = Some(Dialog::PackSlots {
                        action: LootAction::Keep,
                        slots: "1".to_owned(),
                    });
                }
                if ui
                    .add_enabled(loot, egui::Button::new("Add/update salvage rules…"))
                    .on_disabled_hover_text(loot_only)
                    .clicked()
                {
                    self.dialog = Some(Dialog::SalvageRules {
                        group: 0,
                        workmanship: "10".to_owned(),
                    });
                }
                if ui
                    .add_enabled(loot, egui::Button::new("Update workmanship requirements…"))
                    .on_disabled_hover_text(loot_only)
                    .clicked()
                {
                    self.dialog = Some(Dialog::Workmanship {
                        action: LootAction::Salvage,
                        by: "0".to_owned(),
                    });
                }
            });
            ui.separator();
            let rules = format!("Rules ({})", self.rules().len());
            ui.selectable_value(&mut self.tab, Tab::Rules, rules);
            if self.mode.has_salvage() {
                ui.selectable_value(&mut self.tab, Tab::Salvage, "Salvage combining");
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let before = self.mode;
                egui::ComboBox::from_id_salt("mode")
                    .selected_text(self.mode.label())
                    .show_ui(ui, |ui| {
                        for mode in MODES {
                            ui.selectable_value(&mut self.mode, mode, mode.label())
                                .on_hover_text(mode.description());
                        }
                    })
                    .response
                    .on_hover_text(format!(
                        "{}\n\nGuessed from the file's folder and name. The file does not \
                         keep it: changing it changes what the editor shows, never a rule.",
                        self.mode.description()
                    ));
                ui.label("Profile for");
                if self.mode != before {
                    self.info(format!(
                        "Showing the profile as a {} profile.",
                        self.mode.label()
                    ));
                }
            });
        });
    }

    fn status_bar(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let path = self
                .doc
                .path
                .as_ref()
                .map_or_else(|| "Not saved yet".to_owned(), |p| p.display().to_string());
            ui.label(RichText::new(path).weak());
            if self.doc.is_dirty() {
                ui.label(RichText::new("Unsaved changes").color(Color32::from_rgb(230, 170, 60)));
            }
            if !self.problems.is_empty() {
                ui.label(
                    RichText::new(format!("{} rule(s) with problems", self.problems.len()))
                        .color(Color32::from_rgb(230, 90, 80)),
                );
            }
            let ignored = self
                .rules()
                .iter()
                .filter(|rule| self.mode.ignored(rule.action).is_some())
                .count();
            if ignored > 0 {
                ui.label(
                    RichText::new(format!(
                        "{ignored} rule(s) with an action {} ignores",
                        self.mode.label()
                    ))
                    .color(IGNORED),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if let Some((text, is_error)) = &self.status {
                    let color = if *is_error {
                        Color32::from_rgb(230, 90, 80)
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.label(RichText::new(text).color(color));
                }
            });
        });
    }

    fn rule_list(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.add(
            TextEdit::singleline(&mut self.filter)
                .id(egui::Id::unique("rule-filter"))
                .hint_text("Filter by name or requirement (Ctrl+F)")
                .desired_width(f32::INFINITY),
        );
        ui.horizontal(|ui| {
            if ui.button("+ New").on_hover_text("Add a rule after the selected one").clicked() {
                self.add_rule();
            }
            let has = self.selected.is_some();
            if ui.add_enabled(has, egui::Button::new("Duplicate")).clicked() {
                self.duplicate_rule();
            }
            if ui.add_enabled(has, egui::Button::new("Delete")).clicked() {
                self.delete_rule();
            }
            if ui
                .add_enabled(has, egui::Button::new("Up"))
                .on_hover_text("Move up (Alt+↑). Rules are checked top to bottom; the first that matches decides.")
                .clicked()
            {
                self.move_rule(true);
            }
            if ui
                .add_enabled(has, egui::Button::new("Down"))
                .on_hover_text("Move down (Alt+↓)")
                .clicked()
            {
                self.move_rule(false);
            }
        });
        ui.separator();

        let visible = self.visible_rules();
        if visible.is_empty() {
            ui.label(
                RichText::new(if self.rules().is_empty() {
                    "No rules yet. Add one with + New."
                } else {
                    "No rule matches the filter."
                })
                .weak(),
            );
            return;
        }
        let scroll_to = self.scroll_to_selected.then_some(self.selected).flatten();
        self.scroll_to_selected = false;
        let mut clicked = None;
        let mut toggled = None;
        let mode = self.mode;
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(selected) = scroll_to
            && let Some(position) = visible.iter().position(|&i| i == selected)
        {
            let spacing = ui.spacing().item_spacing.y;
            let offset = (position as f32) * (ROW_HEIGHT + spacing) - 3.0 * ROW_HEIGHT;
            let current = ui
                .ctx()
                .data(|d| d.get_temp::<f32>(egui::Id::unique("rule-list-offset")))
                .unwrap_or(0.0);
            let height = ui.available_height();
            let top = (position as f32) * (ROW_HEIGHT + spacing);
            if top < current || top + ROW_HEIGHT > current + height {
                area = area.vertical_scroll_offset(offset.max(0.0));
            }
        }
        let output = area.show_rows(ui, ROW_HEIGHT, visible.len(), |ui, range| {
            for &index in &visible[range] {
                let rule = &self.doc.profile.rules[index];
                let selected = self.selected == Some(index);
                ui.horizontal(|ui| {
                    ui.set_height(ROW_HEIGHT);
                    let mut enabled = !mosstank_loot::requirements::is_disabled(rule);
                    if ui
                        .add_enabled(
                            !document::uses_expression(rule),
                            egui::Checkbox::without_text(&mut enabled),
                        )
                        .on_hover_text("Enabled")
                        .changed()
                    {
                        toggled = Some((index, enabled));
                    }
                    let badge = mode.badge(rule);
                    let ignored = mode.ignored(rule.action);
                    ui.allocate_ui_with_layout(
                        egui::vec2(64.0, ROW_HEIGHT),
                        egui::Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_min_width(64.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(badge)
                                        .color(action_color(rule.action, ignored.is_some()))
                                        .small(),
                                )
                                .truncate(),
                            );
                        },
                    );
                    let warn = if self.problems.contains(&index) {
                        "(!) "
                    } else {
                        ""
                    };
                    let label = format!("{warn}{}", rule.name);
                    let mut text_label = RichText::new(label);
                    if tools::all_need_id(rule) {
                        // VTClassic draws these dark red: nothing decides
                        // them before the item is appraised.
                        text_label = text_label.color(Color32::from_rgb(215, 110, 100));
                    }
                    if !enabled {
                        text_label = text_label.weak().strikethrough();
                    }
                    let response = ui.add(
                        egui::Button::selectable(selected, (text_label, egui::Atom::grow()))
                            .truncate()
                            .min_size(egui::vec2(ui.available_width(), ROW_HEIGHT)),
                    );
                    let response = response.on_hover_ui(|ui| {
                        ui.label(RichText::new(&rule.name).strong());
                        if let Some(why) = &ignored {
                            ui.label(RichText::new(why).color(IGNORED));
                        }
                        if tools::all_need_id(rule) {
                            ui.label("Every requirement waits on an appraisal (ID).");
                        }
                        if rule.vtank_requirements.is_empty() {
                            ui.label("Matches every item.");
                        }
                        for requirement in &rule.vtank_requirements {
                            ui.label(format!("• {}", schema::describe(requirement)));
                        }
                    });
                    if response.clicked() {
                        clicked = Some(index);
                    }
                });
            }
        });
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::unique("rule-list-offset"),
                output.state.clamped_offset().y,
            );
        });
        if let Some(index) = clicked {
            self.selected = Some(index);
        }
        if let Some((index, enabled)) = toggled {
            set_enabled(&mut self.doc.profile.rules[index], enabled);
        }
    }

    fn rule_editor(&mut self, ui: &mut Ui) {
        let Some(index) = self.selected.filter(|&i| i < self.rules().len()) else {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("Select a rule on the left, or add one.").weak());
            });
            return;
        };
        let mode = self.mode;
        let rule = &mut self.doc.profile.rules[index];
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                rule_header(ui, mode, rule, index);
                ui.add_space(8.0);
                requirements_editor(ui, rule);
                ui.add_space(12.0);
                advanced(ui, rule);
            });
    }

    fn salvage_editor(&mut self, ui: &mut Ui) {
        let mut ranges_action = None;
        self.salvage_settings(ui, &mut ranges_action);
        match ranges_action {
            Some(true) => self.import_ranges(),
            Some(false) => self.export_ranges(),
            None => {}
        }
    }

    fn import_ranges(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("VTClassic combine ranges", &["ucr"])
            .pick_file()
        else {
            return;
        };
        let read = std::fs::read(&path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| document::salvage_from_ucr(&String::from_utf8_lossy(&bytes)));
        match read {
            Ok(settings) => {
                self.doc.profile.salvage_combine = settings;
                self.info(format!("Imported the ranges in {}.", path.display()));
            }
            Err(error) => self.error(format!("Could not import {}: {error}", path.display())),
        }
    }

    fn export_ranges(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("VTClassic combine ranges", &["ucr"])
            .set_file_name("ranges.ucr")
            .save_file()
        else {
            return;
        };
        let text = document::salvage_to_ucr(&self.doc.profile.salvage_combine);
        match std::fs::write(&path, text) {
            Ok(()) => self.info(format!("Exported the ranges to {}.", path.display())),
            Err(error) => self.error(format!("Could not export {}: {error}", path.display())),
        }
    }

    fn salvage_settings(&mut self, ui: &mut Ui, ranges_action: &mut Option<bool>) {
        let salvage = &mut self.doc.profile.salvage_combine;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Salvage combining");
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button("Export ranges…")
                            .on_hover_text("Save these settings as a VTClassic .ucr file")
                            .clicked()
                        {
                            *ranges_action = Some(false);
                        }
                        if ui
                            .button("Import ranges…")
                            .on_hover_text("Replace these settings with a VTClassic .ucr file's")
                            .clicked()
                        {
                            *ranges_action = Some(true);
                        }
                    });
                });
                ui.label(
                    "Which bags of salvage are combined: workmanship ranges, separated by commas \
                     or semicolons. \
                     \"1-6, 7-8, 9, 10\" combines bags of workmanship 1 to 6 together, 7 and 8 \
                     together, and keeps 9 and 10 apart.",
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Default for every material:");
                    range_field(ui, &mut salvage.default_combine_string);
                });
                ui.add_space(10.0);
                ui.label(RichText::new("Materials with their own ranges").strong());
                let mut remove = None;
                egui::Grid::new("salvage-grid")
                    .striped(true)
                    .num_columns(4)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Material").weak());
                        ui.label(RichText::new("Combine ranges").weak());
                        ui.label(RichText::new("Combine for value up to").weak())
                            .on_hover_text(
                                "When set, bags of the material are combined by value instead: \
                                 up to a bag worth this many pyreals.",
                            );
                        ui.label("");
                        ui.end_row();
                        for (material, combine) in &mut salvage.material_combine_strings {
                            ui.label(material_label(*material));
                            range_field(ui, combine);
                            let mut value = salvage
                                .material_value_mode_values
                                .get(material)
                                .map(ToString::to_string)
                                .unwrap_or_default();
                            if ui
                                .add(
                                    TextEdit::singleline(&mut value)
                                        .desired_width(60.0)
                                        .hint_text("—"),
                                )
                                .changed()
                            {
                                match value.trim().parse::<i32>() {
                                    Ok(number) => {
                                        salvage
                                            .material_value_mode_values
                                            .insert(*material, number);
                                    }
                                    Err(_) if value.trim().is_empty() => {
                                        salvage.material_value_mode_values.remove(material);
                                    }
                                    Err(_) => {}
                                }
                            }
                            if ui
                                .small_button("Remove")
                                .on_hover_text("Use the default ranges")
                                .clicked()
                            {
                                remove = Some(*material);
                            }
                            ui.end_row();
                        }
                    });
                if let Some(material) = remove {
                    salvage.material_combine_strings.remove(&material);
                    salvage.material_value_mode_values.remove(&material);
                }
                ui.add_space(6.0);
                let unlisted: Vec<Named> = keys::materials()
                    .iter()
                    .filter(|entry| {
                        i32::try_from(entry.id)
                            .is_ok_and(|id| !salvage.material_combine_strings.contains_key(&id))
                    })
                    .cloned()
                    .collect();
                let mut added = String::new();
                ui.horizontal(|ui| {
                    ui.label("Add a material:");
                    if picker(
                        ui,
                        egui::Id::unique("salvage-add"),
                        &unlisted,
                        &mut added,
                        "Choose…",
                        None,
                    ) && let Ok(id) = added.parse::<i32>()
                    {
                        let combine = salvage.default_combine_string.clone();
                        salvage.material_combine_strings.insert(id, combine);
                    }
                });
            });
    }

    fn tools_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut close = false;
        let mut apply: Option<bool> = None;
        egui::Modal::new(egui::Id::unique("tools-dialog")).show(ctx, |ui| {
            ui.set_width(420.0);
            match &mut dialog {
                Dialog::PackSlots { action, slots } => {
                    ui.heading("Add pack-slot requirements");
                    ui.label(
                        "Gives every rule with the chosen action a \"free main pack slots ≥\" \
                         requirement, so the looter stops picking those items up before the \
                         pack is full.",
                    );
                    ui.horizontal(|ui| {
                        ui.label("For rules that");
                        action_combo(ui, "pack-action", Mode::Loot, action);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Free main pack slots at least");
                        number_field(ui, slots, true);
                    });
                }
                Dialog::SalvageRules { group, workmanship } => {
                    ui.heading("Add/update salvage rules");
                    ui.label(
                        "Adds a salvage rule (\"S: Iron\") for each material of a group, \
                         matching that material at the workmanship given or better.",
                    );
                    ui.horizontal(|ui| {
                        ui.label("Material group");
                        egui::ComboBox::from_id_salt("salvage-group")
                            .selected_text(tools::material_groups()[*group].0.as_str())
                            .show_ui(ui, |ui| {
                                for (index, (name, _)) in
                                    tools::material_groups().iter().enumerate()
                                {
                                    ui.selectable_value(group, index, name.as_str());
                                }
                            });
                    });
                    let names: Vec<String> = tools::material_groups()[*group]
                        .1
                        .iter()
                        .map(|&id| {
                            keys::name_in(keys::materials(), i64::from(id))
                                .unwrap_or("?")
                                .to_owned()
                        })
                        .collect();
                    ui.label(RichText::new(names.join(", ")).weak());
                    ui.horizontal(|ui| {
                        ui.label("Salvage workmanship at least");
                        number_field(ui, workmanship, true);
                    });
                }
                Dialog::Workmanship { action, by } => {
                    ui.heading("Update workmanship requirements");
                    ui.label(
                        "Moves the salvage workmanship requirements of every rule with the \
                         chosen action: \"≥\" ones up by the amount, \"≤\" ones down, kept \
                         within 1 to 10. For Keep rules it goes the other way, as in \
                         VTClassic. A negative amount reverses it.",
                    );
                    ui.horizontal(|ui| {
                        ui.label("For rules that");
                        action_combo(ui, "work-action", Mode::Loot, action);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Change by");
                        let valid = tools::workmanship_shift(by).is_some();
                        let mut edit = TextEdit::singleline(by).desired_width(110.0);
                        if !valid {
                            edit = edit.text_color(Color32::from_rgb(230, 90, 80));
                        }
                        ui.add(edit).on_hover_text("A number from -9 to 9");
                    });
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                match dialog {
                    Dialog::Workmanship { .. } => {
                        if ui.button("Update").clicked() {
                            apply = Some(true);
                        }
                    }
                    _ => {
                        if ui
                            .button("Add missing")
                            .on_hover_text("Leave the rules that already have one as they are")
                            .clicked()
                        {
                            apply = Some(false);
                        }
                        if ui
                            .button("Add and update")
                            .on_hover_text("Also set the rules that already have one")
                            .clicked()
                        {
                            apply = Some(true);
                        }
                    }
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    close = true;
                }
            });
        });
        if let Some(update) = apply {
            close = true;
            let rules = &mut self.doc.profile.rules;
            match &dialog {
                Dialog::PackSlots { action, slots } => match slots.trim().parse::<i32>() {
                    Ok(slots) => {
                        let (changed, skipped) =
                            tools::add_pack_slot_requirements(rules, *action, slots, update);
                        self.info(format!(
                            "{changed} rule(s) changed.{}",
                            expression_rules_skipped(skipped)
                        ));
                    }
                    Err(_) => {
                        self.error("The number of slots is not a whole number.");
                        close = false;
                    }
                },
                Dialog::SalvageRules { group, workmanship } => {
                    match workmanship.trim().parse::<i32>() {
                        Ok(work) => {
                            let materials = &tools::material_groups()[*group].1;
                            let (added, updated, skipped) =
                                tools::add_salvage_rules(rules, materials, work, update);
                            self.info(format!(
                                "{added} salvage rule(s) added at the end, {updated} \
                                 updated.{}",
                                expression_rules_skipped(skipped)
                            ));
                        }
                        Err(_) => {
                            self.error("The workmanship is not a whole number.");
                            close = false;
                        }
                    }
                }
                Dialog::Workmanship { action, by } => match tools::workmanship_shift(by) {
                    Some(by) => {
                        let changed = tools::shift_workmanship(rules, *action, by);
                        self.info(format!("{changed} requirement(s) changed."));
                    }
                    None => {
                        self.error("The amount is not a number from -9 to 9.");
                        close = false;
                    }
                },
            }
        }
        if !close {
            self.dialog = Some(dialog);
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending.clone() else {
            return;
        };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading("Unsaved changes");
            ui.label(format!("Save the changes to {} first?", self.doc.title()));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    choice = Some(0);
                }
                if ui.button("Don't save").clicked() {
                    choice = Some(1);
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    choice = Some(2);
                }
            });
        });
        match choice {
            Some(0) => {
                self.pending = None;
                if self.save(false) {
                    self.run(action);
                }
            }
            Some(1) => {
                self.pending = None;
                self.run(action);
            }
            Some(_) => self.pending = None,
            None => {}
        }
    }
}

impl eframe::App for EditorApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Files dropped on the window.
        let dropped = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .find(|path| !path.as_os_str().is_empty())
        });
        if let Some(path) = dropped {
            self.guarded(Pending::Open(Some(path)));
        }

        // Closing the window with unsaved changes asks first.
        if ctx.input(|input| input.viewport().close_requested()) && !self.quitting {
            let _ = self.doc.checkpoint();
            if self.doc.is_dirty() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.pending = Some(Pending::Quit);
            }
        }
        if self.quitting {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }

        if self.pending.is_none() && self.dialog.is_none() {
            self.shortcuts(&ctx);
        }

        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        if !self.mode.has_salvage() {
            self.tab = Tab::Rules;
        }
        match self.tab {
            Tab::Rules => {
                egui::Panel::left("rules")
                    .default_size(380.0)
                    .size_range(240.0..=900.0)
                    .show(ui, |ui| self.rule_list(ui));
                egui::CentralPanel::default_margins().show(ui, |ui| self.rule_editor(ui));
            }
            Tab::Salvage => {
                egui::CentralPanel::default_margins().show(ui, |ui| self.salvage_editor(ui));
            }
        }
        self.tools_dialog(&ctx);
        self.confirm_dialog(&ctx);

        // A change becomes an undo step once no text field is being typed in.
        if !ctx.egui_wants_keyboard_input() && self.doc.checkpoint() {
            self.refresh_problems();
        }

        let title = format!(
            "{}{} — MossTank Loot Editor {}",
            if self.doc.is_dirty() { "● " } else { "" },
            self.doc.title(),
            env!("CARGO_PKG_VERSION")
        );
        if title != self.window_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }
}

/// The note on a bulk tool's result about the MossTank expression rules it
/// left alone, since a requirement would replace their expression.
fn expression_rules_skipped(skipped: usize) -> String {
    if skipped == 0 {
        return String::new();
    }
    format!(
        " {skipped} MossTank expression rule(s) left alone: a requirement would replace \
         the expression."
    )
}

fn rule_matches(rule: &LootRule, needle: &str, mode: Mode) -> bool {
    rule.name.to_lowercase().contains(needle)
        || rule.vtank_requirements.iter().any(|requirement| {
            schema::describe(requirement)
                .to_lowercase()
                .contains(needle)
        })
        || mode
            .action_label(rule.action)
            .to_lowercase()
            .contains(needle)
}

/// The actions `mode` offers. One the mode's tool ignores is shown as it
/// is, marked, but not offered.
fn action_combo(ui: &mut Ui, id: &str, mode: Mode, action: &mut LootAction) {
    let ignored = mode.ignored(*action).is_some();
    let current = if ignored {
        format!("{} (ignored)", mode::loot_label(*action))
    } else {
        mode.action_label(*action).to_owned()
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(RichText::new(current).color(action_color(*action, ignored)))
        .show_ui(ui, |ui| {
            for &choice in mode.actions() {
                let response = ui.selectable_value(
                    action,
                    choice,
                    RichText::new(mode.action_label(choice)).color(action_color(choice, false)),
                );
                if let Some(hint) = mode.action_hint(choice) {
                    response.on_hover_text(hint);
                }
            }
        });
}

fn set_enabled(rule: &mut LootRule, enabled: bool) {
    rule.vtank_requirements
        .retain(|requirement| requirement.kind != 9999);
    if !enabled {
        rule.vtank_requirements.push(VtankLootRequirement {
            kind: 9999,
            payload: "true\r\n".to_owned(),
        });
    }
}

fn rule_header(ui: &mut Ui, mode: Mode, rule: &mut LootRule, index: usize) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("#{}", index + 1)).weak().monospace());
        ui.add(
            TextEdit::singleline(&mut rule.name)
                .font(egui::TextStyle::Heading)
                .desired_width(f32::INFINITY)
                .hint_text("Rule name"),
        );
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("When an item matches:");
        action_combo(ui, "action", mode, &mut rule.action);
        // Autopack lists packs in the count, below; the Match tools ignore it.
        if rule.action == LootAction::KeepUpTo && matches!(mode, Mode::Loot | Mode::Vendor) {
            ui.add(
                egui::DragValue::new(&mut rule.keep_count)
                    .range(0..=i32::MAX)
                    .speed(0.2),
            );
            ui.label(if mode == Mode::Vendor {
                "in inventory"
            } else {
                "of them"
            });
        }
        ui.add_space(16.0);
        let mut enabled = !mosstank_loot::requirements::is_disabled(rule);
        if ui
            .add_enabled(
                !document::uses_expression(rule),
                egui::Checkbox::new(&mut enabled, "Enabled"),
            )
            .on_disabled_hover_text(
                "A MossTank expression rule cannot carry VTank's disabled marker.",
            )
            .changed()
        {
            set_enabled(rule, enabled);
        }
    });
    if let Some(why) = mode.ignored(rule.action) {
        ui.label(RichText::new(why).color(IGNORED));
    }
    if mode == Mode::Pack && rule.action == LootAction::KeepUpTo {
        ui.add_space(4.0);
        pack_editor(ui, rule);
    }
}

/// An autopack rule's packs, first choice first, kept in its count's
/// digits. Only a change the count can hold is offered.
fn pack_editor(ui: &mut Ui, rule: &mut LootRule) {
    let packs = mode::pack_order(rule.keep_count).unwrap_or_default();
    let mut next: Option<Vec<u8>> = None;
    ui.horizontal_wrapped(|ui| {
        ui.label("Packs:");
        if packs.is_empty() {
            ui.label(RichText::new("none, so the item stays where it is").color(IGNORED));
        }
        for (position, &pack) in packs.iter().enumerate() {
            if position > 0 {
                ui.label(RichText::new("else").weak());
            }
            egui::Frame::group(ui.style())
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.push_id(position, |ui| {
                            if position > 0 {
                                let mut earlier = packs.clone();
                                earlier.swap(position - 1, position);
                                pack_button(ui, "◀", "Try it earlier", earlier, &mut next);
                            }
                            ui.menu_button(mode::pack_label(pack), |ui| {
                                ui.label(RichText::new("Change to").weak());
                                for other in 0..=9 {
                                    let changed = mode::pack_replaced(&packs, position, other);
                                    if ui
                                        .add_enabled(
                                            changed.is_some(),
                                            egui::Button::new(mode::pack_label(other)),
                                        )
                                        .clicked()
                                    {
                                        next = changed;
                                        ui.close();
                                    }
                                }
                            })
                            .response
                            .on_hover_text("Change this pack");
                            if position + 1 < packs.len() {
                                let mut later = packs.clone();
                                later.swap(position, position + 1);
                                pack_button(ui, "▶", "Try it later", later, &mut next);
                            }
                            if packs.len() > 1 {
                                let mut fewer = packs.clone();
                                fewer.remove(position);
                                pack_button(ui, "✕", "Remove", fewer, &mut next);
                            }
                        });
                    });
                });
        }
        ui.menu_button("+ Add pack", |ui| {
            for pack in 0..=9 {
                let more = mode::pack_added(&packs, pack);
                // Added to a lone main pack, a pack goes in front of it.
                let label = match &more {
                    Some(more) if more.first() == Some(&pack) && !packs.is_empty() => {
                        format!("{} (first)", mode::pack_label(pack))
                    }
                    _ => mode::pack_label(pack),
                };
                if ui
                    .add_enabled(more.is_some(), egui::Button::new(label))
                    .clicked()
                {
                    next = more;
                    ui.close();
                }
            }
        });
    });
    ui.label(
        RichText::new(
            "The item goes to the first of these with room. 0 is the main pack; side packs \
             are numbered by their slot from the top, starting at 1, and a focus in a slot \
             counts. The main pack can only come first when it is the only one: the file \
             keeps the list as a number.",
        )
        .weak()
        .small(),
    );
    if let Some(count) = next.as_deref().and_then(mode::pack_count) {
        rule.keep_count = count;
    }
}

/// A button offering `candidate` as the rule's packs, greyed out when the
/// count cannot hold it.
fn pack_button(
    ui: &mut Ui,
    text: &str,
    hover: &str,
    candidate: Vec<u8>,
    next: &mut Option<Vec<u8>>,
) {
    let valid = mode::pack_count(&candidate).is_some();
    if ui
        .add_enabled(valid, egui::Button::new(text).small())
        .on_hover_text(hover)
        .on_disabled_hover_text(mode::pack_count_refusal(&candidate))
        .clicked()
    {
        *next = Some(candidate);
    }
}

fn requirements_editor(ui: &mut Ui, rule: &mut LootRule) {
    if document::uses_expression(rule) {
        ui.label(RichText::new("MossTank expression").strong());
        ui.label(
            RichText::new(
                "This rule was written in MossTank and is decided by its expression. \
                 Adding a requirement below turns it into a VTank rule.",
            )
            .weak(),
        );
        let mut expression = rule.expression().to_owned();
        if ui
            .add(
                TextEdit::multiline(&mut expression)
                    .code_editor()
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            )
            .changed()
        {
            rule.set_expression(&expression);
        }
        ui.add_space(8.0);
    }

    let shown: Vec<usize> = rule
        .vtank_requirements
        .iter()
        .enumerate()
        .filter(|(_, requirement)| requirement.kind != 9999)
        .map(|(index, _)| index)
        .collect();
    ui.label(RichText::new("Matches when all of these are true").strong());
    if shown.is_empty() && !document::uses_expression(rule) {
        ui.label(
            RichText::new("No requirements: this rule matches every item.")
                .color(Color32::from_rgb(230, 170, 60)),
        );
    }
    let mut action: Option<(usize, CardAction)> = None;
    for (position, &index) in shown.iter().enumerate() {
        let requirement = &mut rule.vtank_requirements[index];
        let first = position == 0;
        let last = position + 1 == shown.len();
        if let Some(card_action) = requirement_card(ui, requirement, index, first, last) {
            action = Some((index, card_action));
        }
    }
    if let Some((index, card_action)) = action {
        let requirements = &mut rule.vtank_requirements;
        match card_action {
            CardAction::Remove => {
                requirements.remove(index);
            }
            CardAction::Up => {
                if let Some(other) = shown.iter().rev().find(|&&i| i < index) {
                    requirements.swap(index, *other);
                }
            }
            CardAction::Down => {
                if let Some(other) = shown.iter().find(|&&i| i > index) {
                    requirements.swap(index, *other);
                }
            }
            CardAction::Duplicate => {
                let copy = requirements[index].clone();
                requirements.insert(index + 1, copy);
            }
        }
        rule.has_imported_requirements = true;
    }
    ui.add_space(6.0);
    ui.menu_button("+ Add requirement", |ui| {
        if let Some(kind) = kind_menu(ui) {
            // Ahead of a "disabled" marker, so it stays last.
            let at = rule
                .vtank_requirements
                .iter()
                .position(|r| r.kind == 9999)
                .unwrap_or(rule.vtank_requirements.len());
            rule.vtank_requirements
                .insert(at, schema::new_requirement(kind));
            rule.has_imported_requirements = true;
            ui.close();
        }
    });
}

/// The requirement types, grouped; the one picked.
fn kind_menu(ui: &mut Ui) -> Option<&'static schema::Kind> {
    let mut picked = None;
    for group in [
        Group::Item,
        Group::Spells,
        Group::Weapon,
        Group::Color,
        Group::Character,
    ] {
        ui.menu_button(group.label(), |ui| {
            for kind in KINDS.iter().filter(|k| k.group == group && !k.retired) {
                if ui
                    .button(kind.label)
                    .on_hover_text(format!("Requirement type {}", kind.id))
                    .clicked()
                {
                    picked = Some(kind);
                }
            }
        });
    }
    picked
}

#[derive(Debug, Clone, Copy)]
enum CardAction {
    Remove,
    Up,
    Down,
    Duplicate,
}

fn requirement_card(
    ui: &mut Ui,
    requirement: &mut VtankLootRequirement,
    index: usize,
    first: bool,
    last: bool,
) -> Option<CardAction> {
    let mut action = None;
    let problem = schema::problem(requirement);
    let stroke_color = if problem.is_some() {
        Color32::from_rgb(200, 80, 70)
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke.color
    };
    egui::Frame::group(ui.style())
        .stroke(egui::Stroke::new(1.0, stroke_color))
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.push_id(index, |ui| {
                ui.horizontal(|ui| {
                    let kind = schema::find(requirement.kind);
                    let title = kind.map_or_else(
                        || format!("Unknown type {}", requirement.kind),
                        |kind| kind.label.to_owned(),
                    );
                    ui.menu_button(RichText::new(title).strong(), |ui| {
                        ui.label(RichText::new("Change the type (resets the values)").weak());
                        if let Some(kind) = kind_menu(ui) {
                            *requirement = schema::new_requirement(kind);
                            ui.close();
                        }
                    })
                    .response
                    .on_hover_text(
                        kind.map_or_else(String::new, |kind| {
                            format!("Requirement type {}", kind.id)
                        }),
                    );
                    ui.label(
                        RichText::new(schema::describe(requirement))
                            .weak()
                            .italics(),
                    );
                    if schema::needs_id(requirement) {
                        ui.label(
                            RichText::new("needs ID")
                                .small()
                                .color(Color32::from_rgb(215, 110, 100)),
                        )
                        .on_hover_text(
                            "Decided only once the item is appraised: the looter has to \
                             identify the item first, which takes time.",
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Remove").on_hover_text("Remove").clicked() {
                            action = Some(CardAction::Remove);
                        }
                        if ui.small_button("Copy").on_hover_text("Duplicate").clicked() {
                            action = Some(CardAction::Duplicate);
                        }
                        if ui
                            .add_enabled(!last, egui::Button::new("Down").small())
                            .clicked()
                        {
                            action = Some(CardAction::Down);
                        }
                        if ui
                            .add_enabled(!first, egui::Button::new("Up").small())
                            .clicked()
                        {
                            action = Some(CardAction::Up);
                        }
                    });
                });
                requirement_fields(ui, requirement);
                if let Some(problem) = &problem {
                    ui.label(
                        RichText::new(format!("Problem: {problem}"))
                            .color(Color32::from_rgb(230, 90, 80)),
                    );
                }
            });
        });
    ui.add_space(4.0);
    action
}

fn requirement_fields(ui: &mut Ui, requirement: &mut VtankLootRequirement) {
    let mut lines = schema::lines(requirement);
    let before = lines.clone();
    match schema::find(requirement.kind) {
        Some(kind) => {
            egui::Grid::new("fields")
                .num_columns(2)
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    for (line, (label, field)) in kind.fields.iter().enumerate() {
                        ui.label(*label);
                        field_editor(ui, *field, line, &mut lines);
                        ui.end_row();
                    }
                    if matches!(requirement.kind, 14..=16) {
                        ui.label("Pick");
                        color_picker(ui, &mut lines);
                        ui.end_row();
                    }
                });
        }
        None => {
            ui.label(RichText::new("Payload lines, kept as they are:").weak());
            let mut text = lines.join("\n");
            if ui
                .add(
                    TextEdit::multiline(&mut text)
                        .code_editor()
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                lines = text.lines().map(str::to_owned).collect();
            }
        }
    }
    if lines != before {
        requirement.payload = schema::payload(&lines);
    }
}

fn field_editor(ui: &mut Ui, field: Field, line: usize, lines: &mut [String]) {
    let id = ui.scope_id().with(("field", line));
    match field {
        Field::Pattern => {
            let valid = schema::pattern_compiles(&lines[line]);
            let mut edit = TextEdit::singleline(&mut lines[line])
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY)
                .hint_text("regular expression, e.g. ^Pyreal|Gold");
            if !valid {
                edit = edit.text_color(Color32::from_rgb(230, 90, 80));
            }
            ui.add(edit).on_hover_text(
                "A .NET regular expression, matched anywhere in the text. \
                 ^ and $ anchor it; | separates alternatives.",
            );
        }
        Field::Int | Field::Channel => number_field(ui, &mut lines[line], true),
        Field::Number => number_field(ui, &mut lines[line], false),
        Field::Bool => {
            let mut value = lines[line].trim().eq_ignore_ascii_case("true");
            if ui.checkbox(&mut value, "").changed() {
                lines[line] = if value { "true" } else { "false" }.to_owned();
            }
        }
        Field::Key(kind) => {
            let hint = match kind {
                KeyKind::Int => "Int key",
                KeyKind::Double => "Double key",
                KeyKind::Text => "Text key",
            };
            picker(ui, id, keys::keys(kind), &mut lines[line], hint, Some(kind));
        }
        Field::KeyValue(kind, key_line) => {
            let table = lines[key_line]
                .trim()
                .parse::<i64>()
                .ok()
                .and_then(|key| keys::value_names(kind, key));
            match table {
                Some(table) => {
                    picker(ui, id, table, &mut lines[line], "Value", None);
                }
                None => number_field(ui, &mut lines[line], kind == KeyKind::Int),
            }
        }
        Field::ObjectClass => {
            picker(
                ui,
                id,
                keys::object_classes(),
                &mut lines[line],
                "Class",
                None,
            );
        }
        Field::Skill => {
            picker(ui, id, keys::skills(), &mut lines[line], "Skill", None);
        }
        Field::ArmorRegion => {
            let current = lines[line].clone();
            egui::ComboBox::from_id_salt(id)
                .width(280.0)
                .selected_text(if current.is_empty() {
                    "Choose a region…"
                } else {
                    current.as_str()
                })
                .show_ui(ui, |ui| {
                    for region in mosstank_loot::requirements::armor_color_regions() {
                        if ui.selectable_label(current == region, region).clicked() {
                            lines[line] = region.to_owned();
                        }
                    }
                });
        }
    }
}

fn number_field(ui: &mut Ui, text: &mut String, whole: bool) {
    let valid = if whole {
        text.trim().parse::<i64>().is_ok()
    } else {
        text.trim().replace(',', ".").parse::<f64>().is_ok()
    };
    let mut edit = TextEdit::singleline(text).desired_width(110.0);
    if !valid {
        edit = edit.text_color(Color32::from_rgb(230, 90, 80));
    }
    ui.add(edit);
}

fn range_field(ui: &mut Ui, text: &mut String) {
    // Ranges separated by commas or semicolons, each one number or
    // "low-high", decimals allowed.
    let valid = text
        .split([',', ';'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .all(|part| {
            let mut bounds = part.splitn(2, '-').map(|b| b.trim().parse::<f64>());
            matches!(
                (bounds.next(), bounds.next()),
                (Some(Ok(_)), None | Some(Ok(_)))
            )
        });
    let mut edit = TextEdit::singleline(text)
        .desired_width(220.0)
        .hint_text("1-6, 7-8, 9, 10");
    if !valid {
        edit = edit.text_color(Color32::from_rgb(230, 90, 80));
    }
    ui.add(edit);
}

fn color_picker(ui: &mut Ui, lines: &mut [String]) {
    let channel = |text: &str| text.trim().parse::<u8>().unwrap_or(0);
    let mut rgb = [channel(&lines[0]), channel(&lines[1]), channel(&lines[2])];
    if ui.color_edit_button_srgb(&mut rgb).changed() {
        for (line, value) in lines.iter_mut().zip(rgb) {
            *line = value.to_string();
        }
    }
}

fn material_label(id: i32) -> String {
    keys::name_in(keys::materials(), i64::from(id))
        .map_or_else(|| format!("Material {id}"), |name| format!("{name} ({id})"))
}

/// A searchable dropdown over `table` writing the picked number into
/// `value` (any number can be typed in too). Whether it changed.
/// `id_kind`: the keys are of this kind, and the ones whose value waits on
/// an appraisal are marked.
fn picker(
    ui: &mut Ui,
    id: egui::Id,
    table: &[Named],
    value: &mut String,
    hint: &str,
    id_kind: Option<KeyKind>,
) -> bool {
    let current = value.trim().parse::<i64>().ok();
    let selected_text = match current.and_then(|number| keys::name_in(table, number)) {
        Some(name) => format!("{name} ({})", value.trim()),
        None if value.trim().is_empty() => hint.to_owned(),
        None => format!("#{}", value.trim()),
    };
    let filter_id = id.with("filter");
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .width(280.0)
        .height(360.0)
        .selected_text(selected_text)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            let mut filter: String = ui.data(|d| d.get_temp(filter_id)).unwrap_or_default();
            let response = ui.add(
                TextEdit::singleline(&mut filter)
                    .hint_text("Type to search, or a number. · ID: known after an appraisal")
                    .desired_width(f32::INFINITY),
            );
            if !response.has_focus() && filter.is_empty() {
                response.request_focus();
            }
            let needle = filter.trim().to_lowercase();
            let mut pick = None;
            if let Ok(number) = needle.parse::<i64>()
                && ui
                    .selectable_label(false, format!("Use number {number}"))
                    .clicked()
            {
                pick = Some(number);
            }
            let mut separated = !needle.is_empty();
            for entry in table {
                if !needle.is_empty()
                    && !entry.name.to_lowercase().contains(&needle)
                    && !entry.id.to_string().starts_with(&needle)
                {
                    continue;
                }
                if !separated && !entry.common {
                    if table.first().is_some_and(|first| first.common) {
                        ui.separator();
                        ui.label(RichText::new("Other keys").weak().small());
                    }
                    separated = true;
                }
                let needs_id = id_kind.is_some_and(|kind| keys::needs_id(kind, entry.id));
                let label = if needs_id {
                    format!("{}  ({})  · ID", entry.name, entry.id)
                } else {
                    format!("{}  ({})", entry.name, entry.id)
                };
                if ui
                    .selectable_label(current == Some(entry.id), label)
                    .clicked()
                {
                    pick = Some(entry.id);
                }
            }
            if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                pick = pick.or_else(|| {
                    needle.parse::<i64>().ok().or_else(|| {
                        table
                            .iter()
                            .find(|entry| entry.name.to_lowercase().contains(&needle))
                            .map(|entry| entry.id)
                    })
                });
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                ui.close();
            }
            if let Some(number) = pick {
                *value = number.to_string();
                changed = true;
                filter.clear();
                ui.close();
            }
            ui.data_mut(|d| d.insert_temp(filter_id, filter));
        });
    changed
}

fn advanced(ui: &mut Ui, rule: &mut LootRule) {
    egui::CollapsingHeader::new("Advanced")
        .id_salt("advanced")
        .show(ui, |ui| {
            egui::Grid::new("advanced-grid").num_columns(2).show(ui, |ui| {
                ui.label("Priority").on_hover_text("VTank's rule priority, kept as the file has it.");
                ui.add(egui::DragValue::new(&mut rule.priority));
                ui.end_row();
                ui.label("VTClassic custom expression")
                    .on_hover_text("The line VTClassic's editor keeps for its own use; written back unchanged.");
                ui.add(TextEdit::singleline(&mut rule.custom_expression).desired_width(f32::INFINITY));
                ui.end_row();
            });
            if let Some(index) = rule.vtank_requirements.iter().position(|r| r.kind == 9999) {
                ui.label(
                    RichText::new(format!(
                        "Disabled marker: requirement {} ({})",
                        index + 1,
                        schema::describe(&rule.vtank_requirements[index])
                    ))
                    .weak(),
                );
            }
        });
}
