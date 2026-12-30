//! # Universal On-Screen Virtual Keyboard
//!
//! Provides a touch-friendly on-screen keyboard widget for touchscreens and tablets.
//! Injects native `egui::Event::Text` and `egui::Event::Key` events directly into
//! whichever widget currently has focus (Terminal, Connection dialog, Universe search, etc.).

use eframe::egui::{self, Id, Order, Rounding, Vec2};
use crate::icons;

/// The kind of input expected by a focused text field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardProfile {
    Standard,
    Numeric,
    Console,
}

impl KeyboardProfile {
    fn label(self) -> &'static str {
        match self {
            Self::Standard => "Text",
            Self::Numeric => "Numeric",
            Self::Console => "Console",
        }
    }
}

#[derive(Clone, Copy)]
struct KeyboardInputInfo {
    profile: KeyboardProfile,
    rect: egui::Rect,
}

/// Associates a text widget's egui ID with the keyboard profile it should use.
///
/// Call this after adding the text widget. The keyboard looks up the profile for
/// the currently focused widget, so panels do not need access to `VirtualKeyboard`.
pub fn register_keyboard_profile(
    ctx: &egui::Context,
    response: &egui::Response,
    profile: KeyboardProfile,
) {
    let was_clicked = response.clicked();
    if was_clicked {
        response.request_focus();
    }

    ctx.data_mut(|data| {
        data.insert_temp(
            response.id.with("virtual_keyboard_info"),
            KeyboardInputInfo {
                profile,
                rect: response.rect,
            },
        );
        if was_clicked {
            data.insert_temp(Id::new("virtual_keyboard_tapped_input"), Some(response.id));
        }
    });
}

fn keyboard_input_info(ctx: &egui::Context, widget_id: egui::Id) -> Option<KeyboardInputInfo> {
    ctx.data(|data| data.get_temp(widget_id.with("virtual_keyboard_info")))
}

/// The alphabetic or symbol sub-layout of the standard keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StandardLayout {
    Alphabet,
    Symbols,
}

/// State and renderer for the universal in-app virtual keyboard.
pub struct VirtualKeyboard {
    /// Whether the keyboard is currently open and visible.
    pub is_open: bool,
    /// The Id of the focused widget so clicks on the keyboard can maintain its focus.
    pub target_widget: Option<egui::Id>,
    /// The widget Id for which the user explicitly dismissed the keyboard.
    pub dismissed_widget: Option<egui::Id>,
    /// Profile selected by the currently focused text field.
    pub profile: KeyboardProfile,
    /// Whether the user manually changed the profile for the current target.
    manual_profile_override: bool,
    /// Active sub-layout for the standard profile.
    standard_layout: StandardLayout,
    /// Whether Shift (uppercase) is active in Alphabet mode.
    pub shift: bool,
    /// Initial floating-window position, then last position reported by egui.
    window_position: Option<egui::Pos2>,
    /// Pending events to inject at the start of the next frame before widgets render.
    pub pending_events: Vec<egui::Event>,
}

impl Default for VirtualKeyboard {
    fn default() -> Self {
        Self {
            is_open: false,
            target_widget: None,
            dismissed_widget: None,
            profile: KeyboardProfile::Standard,
            manual_profile_override: false,
            standard_layout: StandardLayout::Alphabet,
            shift: false,
            window_position: None,
            pending_events: Vec::new(),
        }
    }
}

impl VirtualKeyboard {
    /// Checks if the virtual keyboard is currently open.
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// Called at the START of each frame before widgets are drawn.
    /// Injects pending virtual keyboard events and ensures the target widget retains focus.
    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        ctx.data_mut(|data| {
            data.insert_temp(Id::new("virtual_keyboard_tapped_input"), None::<egui::Id>);
        });

        if self.is_open {
            if let Some(target_id) = self.target_widget {
                ctx.memory_mut(|mem| mem.request_focus(target_id));
            }
        }

        if !self.pending_events.is_empty() {
            let events = std::mem::take(&mut self.pending_events);
            ctx.input_mut(|i| {
                i.events.extend(events);
            });
            if let Some(target_id) = self.target_widget {
                ctx.memory_mut(|mem| mem.request_focus(target_id));
            }
        }
    }

    /// Opens the keyboard. Optionally targets a specific widget ID.
    pub fn open(&mut self, target_id: Option<egui::Id>) {
        self.is_open = true;
        self.dismissed_widget = None;
        if target_id.is_some() {
            self.target_widget = target_id;
        }
    }

    /// Closes the keyboard and remembers the dismissed widget to prevent immediate re-opening.
    pub fn close(&mut self) {
        self.is_open = false;
        self.dismissed_widget = self.target_widget;
        self.target_widget = None;
        self.manual_profile_override = false;
    }

    /// Renders the universal virtual keyboard.
    ///
    /// Automatically detects focused text fields across the entire UI (Terminal,
    /// Connection, Settings, etc.) and presents touch-friendly input layouts.
    pub fn draw(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "android")]
        {
            let current_focus = ctx.memory(|mem| mem.focused());
            let tapped_input = ctx.data(|data| {
                data.get_temp::<Option<egui::Id>>(Id::new("virtual_keyboard_tapped_input"))
                    .flatten()
            });

            if let Some(target_id) = tapped_input {
                if let Some(info) = keyboard_input_info(ctx, target_id) {
                    self.manual_profile_override = false;
                    self.open(Some(target_id));
                    self.profile = info.profile;
                    if self.window_position.is_none() {
                        self.window_position =
                            Some(position_near_field(ctx, info.rect, info.profile));
                    }
                    ctx.memory_mut(|mem| mem.request_focus(target_id));
                }
            } else if let Some(target_id) = current_focus {
                if let Some(info) = keyboard_input_info(ctx, target_id) {
                    if self.target_widget != Some(target_id) {
                        self.manual_profile_override = false;
                    }
                    if Some(target_id) != self.dismissed_widget
                        && (!self.is_open || self.target_widget != Some(target_id))
                    {
                        self.open(Some(target_id));
                        if self.window_position.is_none() {
                            self.window_position =
                                Some(position_near_field(ctx, info.rect, info.profile));
                        }
                    }
                    if !self.manual_profile_override {
                        self.profile = info.profile;
                    }
                }
            }
        }

        #[cfg(not(target_os = "android"))]
        if self.is_open {
            if let Some(target_id) = self.target_widget {
                if let Some(info) = keyboard_input_info(ctx, target_id) {
                    if !self.manual_profile_override {
                        self.profile = info.profile;
                    }
                    if self.window_position.is_none() {
                        self.window_position =
                            Some(position_near_field(ctx, info.rect, info.profile));
                    }
                }
            }
        }

        if !self.is_open {
            return;
        }

        let mut events_to_push = Vec::new();
        let mut close_requested = false;
        let max_size = match self.profile {
            KeyboardProfile::Standard => egui::vec2(420.0, 300.0),
            KeyboardProfile::Numeric => egui::vec2(190.0, 250.0),
            KeyboardProfile::Console => egui::vec2(420.0, 220.0),
        };

        let window_response = egui::Window::new("")
            .id(Id::new("virtual_keyboard_window"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .movable(true)
            .default_pos(
                self.window_position
                    .unwrap_or_else(|| ctx.screen_rect().center() - egui::vec2(240.0, 160.0)),
            )
            .max_size(max_size)
            .order(Order::Foreground)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(ctx.style().visuals.window_fill())
                    .stroke(ctx.style().visuals.window_stroke())
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(4.0)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                ui.spacing_mut().interact_size = egui::vec2(32.0, 30.0);
                ui.spacing_mut().button_padding = egui::vec2(5.0, 3.0);
                ui.style_mut()
                    .text_styles
                    .insert(egui::TextStyle::Button, egui::FontId::proportional(16.0));
                let (header_width, combo_width) = match self.profile {
                    KeyboardProfile::Numeric => (164.0, 132.0),
                    KeyboardProfile::Standard | KeyboardProfile::Console => (420.0, 132.0),
                };
                ui.horizontal(|ui| {
                    ui.add_space((header_width - combo_width) * 0.5);
                    let profile_before_selection = self.profile;
                    egui::ComboBox::from_id_source("virtual_keyboard_profile")
                        .width(combo_width)
                        .selected_text(format!("{} {}", icons::regular::KEYBOARD, self.profile.label()))
                        .show_ui(ui, |ui| {
                            for profile in [
                                KeyboardProfile::Standard,
                                KeyboardProfile::Numeric,
                                KeyboardProfile::Console,
                            ] {
                                ui.selectable_value(&mut self.profile, profile, profile.label());
                            }
                        });
                    if self.profile != profile_before_selection {
                        self.manual_profile_override = true;
                    }
                });

                match self.profile {
                    KeyboardProfile::Standard => match self.standard_layout {
                        StandardLayout::Alphabet => {
                            self.draw_alphabet(ui, &mut events_to_push, &mut close_requested);
                        }
                        StandardLayout::Symbols => {
                            self.draw_symbols(ui, &mut events_to_push, &mut close_requested);
                        }
                    },
                    KeyboardProfile::Numeric => {
                        Self::draw_numeric(ui, &mut events_to_push);
                    }
                    KeyboardProfile::Console => {
                        self.draw_console(ui, &mut events_to_push, &mut close_requested);
                    }
                }
            });

        if let Some(response) = &window_response {
            self.window_position = Some(response.response.rect.min);
        }

        // Process generated events
        if !events_to_push.is_empty() {
            self.pending_events.extend(events_to_push);
            ctx.request_repaint();
            if let Some(id) = self.target_widget {
                ctx.memory_mut(|mem| mem.request_focus(id));
            }
        } else if let Some(id) = self.target_widget {
            // Keep focus alive while user touches inside the keyboard window
            if let Some(resp) = &window_response {
                if resp.response.hovered() && ctx.input(|i| i.pointer.any_down()) {
                    ctx.memory_mut(|mem| mem.request_focus(id));
                }
            }
        }

        if close_requested {
            self.close();
            ctx.memory_mut(|mem| mem.stop_text_input());
        }
    }

    /// Full QWERTZ alphabet keyboard layout with navigation arrows and common symbols.
    fn draw_alphabet(
        &mut self,
        ui: &mut egui::Ui,
        events: &mut Vec<egui::Event>,
        close_requested: &mut bool,
    ) {
        let key_size = Vec2::new(34.0, 34.0);

        // Row 1: Numbers
        ui.horizontal(|ui| {
            for num in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"] {
                if ui.add_sized(key_size, egui::Button::new(num)).clicked() {
                    push_text(events, num);
                }
            }
        });

        // Row 2: Top letter row
        let row2 = ["q", "w", "e", "r", "t", "z", "u", "i", "o", "p"];
        ui.horizontal(|ui| {
            for ch in row2 {
                let text = if self.shift {
                    ch.to_uppercase()
                } else {
                    ch.to_string()
                };
                if ui.add_sized(key_size, egui::Button::new(&text)).clicked() {
                    push_text(events, &text);
                }
            }
        });

        // Row 3: Middle letter row
        let row3 = ["a", "s", "d", "f", "g", "h", "j", "k", "l", "/"];
        ui.horizontal(|ui| {
            for ch in row3 {
                let text = if self.shift {
                    ch.to_uppercase()
                } else {
                    ch.to_string()
                };
                if ui.add_sized(key_size, egui::Button::new(&text)).clicked() {
                    push_text(events, &text);
                }
            }
        });

        // Row 4: Bottom letter row with Shift, common symbols, Backspace
        let row4 = ["y", "x", "c", "v", "b", "n", "m", "@", "-", "_"];
        ui.horizontal(|ui| {
            let shift_btn = egui::Button::new(icons::regular::ARROW_FAT_UP).selected(self.shift);
            if ui.add_sized(Vec2::new(38.0, 34.0), shift_btn).clicked() {
                self.shift = !self.shift;
            }

            for ch in row4 {
                let text = if self.shift {
                    ch.to_uppercase()
                } else {
                    ch.to_string()
                };
                if ui.add_sized(key_size, egui::Button::new(&text)).clicked() {
                    push_text(events, &text);
                }
            }

            if ui
                .add_sized(Vec2::new(42.0, 34.0), egui::Button::new(icons::regular::BACKSPACE))
                .clicked()
            {
                push_key(events, egui::Key::Backspace);
            }
        });

        // Row 5: ?123 switch, Arrow keys, Spacebar, Enter, Close
        ui.horizontal(|ui| {
            if ui
                .add_sized(Vec2::new(46.0, 34.0), egui::Button::new("?123"))
                .clicked()
            {
                self.standard_layout = StandardLayout::Symbols;
            }

            // Arrow Keys
            if ui
                .add_sized(Vec2::new(30.0, 34.0), egui::Button::new(icons::regular::ARROW_LEFT))
                .clicked()
            {
                push_key(events, egui::Key::ArrowLeft);
            }
            if ui
                .add_sized(Vec2::new(30.0, 34.0), egui::Button::new(icons::regular::ARROW_RIGHT))
                .clicked()
            {
                push_key(events, egui::Key::ArrowRight);
            }
            if ui
                .add_sized(Vec2::new(30.0, 34.0), egui::Button::new(icons::regular::ARROW_UP))
                .clicked()
            {
                push_key(events, egui::Key::ArrowUp);
            }
            if ui
                .add_sized(Vec2::new(30.0, 34.0), egui::Button::new(icons::regular::ARROW_DOWN))
                .clicked()
            {
                push_key(events, egui::Key::ArrowDown);
            }

            // Spacebar
            if ui
                .add_sized(Vec2::new(100.0, 34.0), egui::Button::new("Space"))
                .clicked()
            {
                push_text(events, " ");
            }

            // Enter
            if ui
                .add_sized(Vec2::new(54.0, 34.0), egui::Button::new(format!("{} Enter", icons::regular::ARROW_ELBOW_DOWN_LEFT)))
                .clicked()
            {
                push_key(events, egui::Key::Enter);
            }

            // Done
            if ui
                .add_sized(Vec2::new(38.0, 34.0), egui::Button::new(icons::regular::CHECK))
                .clicked()
            {
                *close_requested = true;
            }
        });
    }

    /// Special characters and symbols layout with navigation arrows.
    fn draw_symbols(
        &mut self,
        ui: &mut egui::Ui,
        events: &mut Vec<egui::Event>,
        close_requested: &mut bool,
    ) {
        let key_size = Vec2::new(34.0, 34.0);

        // Row 1: Numbers
        ui.horizontal(|ui| {
            for num in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"] {
                if ui.add_sized(key_size, egui::Button::new(num)).clicked() {
                    push_text(events, num);
                }
            }
        });

        // Row 2: Common symbols
        let row2 = ["@", "/", "\\", "%", "#", "$", "&", "*", "-", "+"];
        ui.horizontal(|ui| {
            for sym in row2 {
                if ui.add_sized(key_size, egui::Button::new(sym)).clicked() {
                    push_text(events, sym);
                }
            }
        });

        // Row 3: Punctuation and comparison
        let row3 = ["_", "=", ":", ";", "?", "!", "~", "|", "<", ">"];
        ui.horizontal(|ui| {
            for sym in row3 {
                if ui.add_sized(key_size, egui::Button::new(sym)).clicked() {
                    push_text(events, sym);
                }
            }
        });

        // Row 4: Brackets, quotes, and Backspace
        let row4 = ["(", ")", "[", "]", "{", "}", "\"", "'", "^", "."];
        ui.horizontal(|ui| {
            for sym in row4 {
                if ui.add_sized(key_size, egui::Button::new(sym)).clicked() {
                    push_text(events, sym);
                }
            }

            if ui
                .add_sized(Vec2::new(42.0, 34.0), egui::Button::new(icons::regular::BACKSPACE))
                .clicked()
            {
                push_key(events, egui::Key::Backspace);
            }
        });

        // Row 5: ABC switch, Arrow keys, Spacebar, Enter, Close
        ui.horizontal(|ui| {
            if ui
                .add_sized(Vec2::new(46.0, 34.0), egui::Button::new("ABC"))
                .clicked()
            {
                self.standard_layout = StandardLayout::Alphabet;
            }

            // Arrow Keys
            if ui
                .add_sized(Vec2::new(30.0, 34.0), egui::Button::new(icons::regular::ARROW_LEFT))
                .clicked()
            {
                push_key(events, egui::Key::ArrowLeft);
            }
            if ui
                .add_sized(Vec2::new(30.0, 34.0), egui::Button::new(icons::regular::ARROW_RIGHT))
                .clicked()
            {
                push_key(events, egui::Key::ArrowRight);
            }
            if ui
                .add_sized(Vec2::new(30.0, 34.0), egui::Button::new(icons::regular::ARROW_UP))
                .clicked()
            {
                push_key(events, egui::Key::ArrowUp);
            }
            if ui
                .add_sized(Vec2::new(30.0, 34.0), egui::Button::new(icons::regular::ARROW_DOWN))
                .clicked()
            {
                push_key(events, egui::Key::ArrowDown);
            }

            // Spacebar
            if ui
                .add_sized(Vec2::new(100.0, 34.0), egui::Button::new("Space"))
                .clicked()
            {
                push_text(events, " ");
            }

            // Enter
            if ui
                .add_sized(Vec2::new(54.0, 34.0), egui::Button::new(format!("{} Enter", icons::regular::ARROW_ELBOW_DOWN_LEFT)))
                .clicked()
            {
                push_key(events, egui::Key::Enter);
            }

            // Done
            if ui
                .add_sized(Vec2::new(38.0, 34.0), egui::Button::new(icons::regular::CHECK))
                .clicked()
            {
                *close_requested = true;
            }
        });
    }

    /// Numeric keypad laid out like a conventional desktop numpad.
    fn draw_numeric(ui: &mut egui::Ui, events: &mut Vec<egui::Event>) {
        let key_size = Vec2::new(38.0, 30.0);
        let spacing = ui.spacing().item_spacing;
        let wide_key_size = Vec2::new(key_size.x * 2.0 + spacing.x, key_size.y);
        let tall_key_size = Vec2::new(key_size.x, key_size.y * 2.0 + spacing.y);

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add_sized(key_size, egui::Button::new("Clr"))
                        .on_hover_text("Clear input")
                        .clicked()
                    {
                        push_clear(events);
                    }
                    add_text_key(ui, events, "/", key_size);
                });
                ui.horizontal(|ui| {
                    add_text_key(ui, events, "7", key_size);
                    add_text_key(ui, events, "8", key_size);
                });
                ui.horizontal(|ui| {
                    add_text_key(ui, events, "4", key_size);
                    add_text_key(ui, events, "5", key_size);
                });
                ui.horizontal(|ui| {
                    add_text_key(ui, events, "1", key_size);
                    add_text_key(ui, events, "2", key_size);
                });
                if ui
                    .add_sized(wide_key_size, egui::Button::new("0"))
                    .clicked()
                {
                    push_text(events, "0");
                }
            });

            ui.vertical(|ui| {
                add_text_key(ui, events, "*", key_size);
                add_text_key(ui, events, "9", key_size);
                add_text_key(ui, events, "6", key_size);
                add_text_key(ui, events, "3", key_size);
                add_text_key(ui, events, ".", key_size);
            });

            ui.vertical(|ui| {
                add_text_key(ui, events, "-", key_size);
                add_text_key(ui, events, "+", tall_key_size);
                if ui
                    .add_sized(
                        tall_key_size,
                        egui::Button::new(egui::RichText::new(format!("{} Enter", icons::regular::ARROW_ELBOW_DOWN_LEFT)).size(12.0)),
                    )
                    .on_hover_text("Enter")
                    .clicked()
                {
                    push_key(events, egui::Key::Enter);
                }
            });
        });
    }

    /// Draft command palette: buttons insert command prefixes, never submit them.
    fn draw_console(
        &mut self,
        ui: &mut egui::Ui,
        events: &mut Vec<egui::Event>,
        close_requested: &mut bool,
    ) {
        const PRESETS: [(&str, &str); 6] = [
            ("help", "help"),
            ("new …", "new "),
            ("add …", "add "),
            ("set …", "set "),
            ("type …", "type "),
            ("logout", "logout"),
        ];

        ui.horizontal_wrapped(|ui| {
            for (label, command) in PRESETS {
                if ui.button(label).clicked() {
                    push_text(events, command);
                }
            }
        });

        ui.horizontal(|ui| {
            if ui.button(format!("{} del", icons::regular::BACKSPACE)).clicked() {
                push_key(events, egui::Key::Backspace);
            }
            if ui.button("Space").clicked() {
                push_text(events, " ");
            }
            if ui.button(icons::regular::ARROW_LEFT).clicked() {
                push_key(events, egui::Key::ArrowLeft);
            }
            if ui.button(icons::regular::ARROW_RIGHT).clicked() {
                push_key(events, egui::Key::ArrowRight);
            }
            if ui.button(format!("{} history", icons::regular::ARROW_UP)).clicked() {
                push_key(events, egui::Key::ArrowUp);
            }
            if ui.button(format!("{} history", icons::regular::ARROW_DOWN)).clicked() {
                push_key(events, egui::Key::ArrowDown);
            }
            if ui.button(format!("{} Enter", icons::regular::ARROW_ELBOW_DOWN_LEFT)).clicked() {
                push_key(events, egui::Key::Enter);
            }
            if ui.button(icons::regular::CHECK).clicked() {
                *close_requested = true;
            }
        });
    }
}

fn position_near_field(
    ctx: &egui::Context,
    field_rect: egui::Rect,
    profile: KeyboardProfile,
) -> egui::Pos2 {
    let screen = ctx.screen_rect();
    let size = match profile {
        KeyboardProfile::Standard => egui::vec2(400.0, 260.0),
        KeyboardProfile::Numeric => egui::vec2(190.0, 250.0),
        KeyboardProfile::Console => egui::vec2(400.0, 180.0),
    };
    let margin = 8.0;
    let max_x = (screen.right() - size.x - margin).max(screen.left() + margin);
    let max_y = (screen.bottom() - size.y - margin).max(screen.top() + margin);
    let left = field_rect.left() - size.x - margin;
    let right = field_rect.right() + margin;
    let x = if left >= screen.left() + margin {
        left
    } else if right + size.x <= screen.right() - margin {
        right
    } else {
        field_rect.center().x - size.x * 0.5
    }
    .clamp(screen.left() + margin, max_x);
    let y = (field_rect.center().y - size.y * 0.5).clamp(screen.top() + margin, max_y);

    egui::pos2(x, y)
}

#[inline]
fn push_text(events: &mut Vec<egui::Event>, text: &str) {
    events.push(egui::Event::Text(text.to_string()));
}

fn add_text_key(ui: &mut egui::Ui, events: &mut Vec<egui::Event>, key: &str, size: Vec2) {
    if ui.add_sized(size, egui::Button::new(key)).clicked() {
        push_text(events, key);
    }
}

fn push_clear(events: &mut Vec<egui::Event>) {
    events.push(egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            ctrl: true,
            ..Default::default()
        },
    });
    push_key(events, egui::Key::Backspace);
}

#[inline]
fn push_key(events: &mut Vec<egui::Event>, key: egui::Key) {
    events.push(egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_profile_is_registered_per_widget_id() {
        let ctx = egui::Context::default();
        let terminal_id = egui::Id::new("terminal_input");
        let address_id = egui::Id::new("server_address");

        ctx.data_mut(|data| {
            data.insert_temp(
                terminal_id.with("virtual_keyboard_info"),
                KeyboardInputInfo {
                    profile: KeyboardProfile::Console,
                    rect: egui::Rect::NOTHING,
                },
            );
            data.insert_temp(
                address_id.with("virtual_keyboard_info"),
                KeyboardInputInfo {
                    profile: KeyboardProfile::Numeric,
                    rect: egui::Rect::NOTHING,
                },
            );
        });

        assert_eq!(
            keyboard_input_info(&ctx, terminal_id).map(|info| info.profile),
            Some(KeyboardProfile::Console)
        );
        assert_eq!(
            keyboard_input_info(&ctx, address_id).map(|info| info.profile),
            Some(KeyboardProfile::Numeric)
        );
        assert_eq!(
            keyboard_input_info(&ctx, egui::Id::new("unregistered")).map(|info| info.profile),
            None
        );
    }

    #[test]
    fn profile_registration_is_safe_during_widget_rendering() {
        let ctx = egui::Context::default();
        let mut text = String::new();
        let mut input_id = None;

        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let response = ui.text_edit_singleline(&mut text);
                input_id = Some(response.id);
                register_keyboard_profile(ctx, &response, KeyboardProfile::Standard);
            });
        });

        assert_eq!(
            keyboard_input_info(&ctx, input_id.unwrap()).map(|info| info.profile),
            Some(KeyboardProfile::Standard)
        );
    }

    #[test]
    fn virtual_key_text_is_inserted_into_the_focused_widget() {
        let ctx = egui::Context::default();
        let mut text = String::new();
        let mut keyboard = VirtualKeyboard::default();
        let mut input_id = None;

        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            keyboard.begin_frame(ctx);
            egui::CentralPanel::default().show(ctx, |ui| {
                let response = ui
                    .push_id("target_input", |ui| ui.text_edit_singleline(&mut text))
                    .inner;
                input_id = Some(response.id);
            });
        });

        keyboard.open(input_id);
        keyboard
            .pending_events
            .push(egui::Event::Text("7".to_owned()));

        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            keyboard.begin_frame(ctx);
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.push_id("target_input", |ui| ui.text_edit_singleline(&mut text));
            });
        });

        assert_eq!(text, "7");
    }
}
