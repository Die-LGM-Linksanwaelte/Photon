//! # Photon GUI Library
//!
//! Core library implementing application state, docking panels, and network communication.

use crate::controller::{send_ui_event, UiEvent};
use crate::network::connection_state::ConnectionState::Connected;
use crate::network::udp_client;
use crate::network::udp_client::MAX_CHANNEL;
use crate::windows::layout_manager::LayoutManagerWindow;
use canvas::CanvasLayout;
use common::fixture::FixtureType;
use common::logging::LogLevel::*;
use common::networking::messages::UserRole;
use common::networking::messages::{TcpClientMessage, TcpServerMessage};
use common::networking::subscription_objects::SubscribeTopic::DMXConfiguration;
use common::{networking, r_log};
use eframe::egui;
use eframe::emath::Align;
use egui::{vec2, Align2, Id, Layout, Order};
use egui_dock::{DockArea, DockState, TabViewer};
use network::connection_state::{ConnectionState, SessionState};
use network::tcp_client::TcpClient;
use panels::Tab;
use std::net::ToSocketAddrs;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{mpsc, LazyLock, OnceLock, RwLock};
use common::networking::subscription_objects::UpdateMode;
use virtual_keyboard::{register_keyboard_profile, KeyboardProfile, VirtualKeyboard};

pub mod canvas;
pub mod configuration;
pub mod controller;
pub mod network;
pub mod panels;
pub mod virtual_keyboard;
pub mod icons;
/// Submodule containing modal and standalone GUI windows (e.g. Layout Manager).
pub mod windows;

/// Global thread-safe channel sender for dispatching [`UiEvent`]s across the application.
pub static UI_EVENT_SENDER: LazyLock<RwLock<Option<Sender<UiEvent>>>> =
    LazyLock::new(|| RwLock::new(None));

#[cfg(any(target_os = "android", test))]
fn android_key_to_char(key: egui::Key, shift: bool) -> Option<char> {
    match key {
        egui::Key::A => Some(if shift { 'A' } else { 'a' }),
        egui::Key::B => Some(if shift { 'B' } else { 'b' }),
        egui::Key::C => Some(if shift { 'C' } else { 'c' }),
        egui::Key::D => Some(if shift { 'D' } else { 'd' }),
        egui::Key::E => Some(if shift { 'E' } else { 'e' }),
        egui::Key::F => Some(if shift { 'F' } else { 'f' }),
        egui::Key::G => Some(if shift { 'G' } else { 'g' }),
        egui::Key::H => Some(if shift { 'H' } else { 'h' }),
        egui::Key::I => Some(if shift { 'I' } else { 'i' }),
        egui::Key::J => Some(if shift { 'J' } else { 'j' }),
        egui::Key::K => Some(if shift { 'K' } else { 'k' }),
        egui::Key::L => Some(if shift { 'L' } else { 'l' }),
        egui::Key::M => Some(if shift { 'M' } else { 'm' }),
        egui::Key::N => Some(if shift { 'N' } else { 'n' }),
        egui::Key::O => Some(if shift { 'O' } else { 'o' }),
        egui::Key::P => Some(if shift { 'P' } else { 'p' }),
        egui::Key::Q => Some(if shift { 'Q' } else { 'q' }),
        egui::Key::R => Some(if shift { 'R' } else { 'r' }),
        egui::Key::S => Some(if shift { 'S' } else { 's' }),
        egui::Key::T => Some(if shift { 'T' } else { 't' }),
        egui::Key::U => Some(if shift { 'U' } else { 'u' }),
        egui::Key::V => Some(if shift { 'V' } else { 'v' }),
        egui::Key::W => Some(if shift { 'W' } else { 'w' }),
        egui::Key::X => Some(if shift { 'X' } else { 'x' }),
        egui::Key::Y => Some(if shift { 'Y' } else { 'y' }),
        egui::Key::Z => Some(if shift { 'Z' } else { 'z' }),
        egui::Key::Num0 => Some(if shift { '=' } else { '0' }),
        egui::Key::Num1 => Some(if shift { '!' } else { '1' }),
        egui::Key::Num2 => Some(if shift { '"' } else { '2' }),
        egui::Key::Num3 => Some(if shift { '§' } else { '3' }),
        egui::Key::Num4 => Some(if shift { '$' } else { '4' }),
        egui::Key::Num5 => Some(if shift { '%' } else { '5' }),
        egui::Key::Num6 => Some(if shift { '&' } else { '6' }),
        egui::Key::Num7 => Some(if shift { '/' } else { '7' }),
        egui::Key::Num8 => Some(if shift { '(' } else { '8' }),
        egui::Key::Num9 => Some(if shift { ')' } else { '9' }),
        egui::Key::Space => Some(' '),
        egui::Key::Period => Some(if shift { ':' } else { '.' }),
        egui::Key::Colon => Some(':'),
        egui::Key::Comma => Some(if shift { ';' } else { ',' }),
        egui::Key::Semicolon => Some(';'),
        egui::Key::Minus => Some(if shift { '_' } else { '-' }),
        egui::Key::Plus => Some(if shift { '*' } else { '+' }),
        egui::Key::Equals => Some('='),
        egui::Key::Slash => Some(if shift { '?' } else { '/' }),
        egui::Key::Backslash => Some(if shift { '`' } else { '\\' }),
        egui::Key::Pipe => Some('|'),
        egui::Key::Questionmark => Some('?'),
        egui::Key::OpenBracket => Some('['),
        egui::Key::CloseBracket => Some(']'),
        egui::Key::Backtick => Some('`'),
        egui::Key::Quote => Some('\''),
        _ => None,
    }
}

#[cfg(any(target_os = "android", test))]
fn add_android_keyboard_text_events(events: &mut Vec<egui::Event>) {
    let mut translated = Vec::with_capacity(events.len() * 2);
    for event in events.drain(..) {
        let text = match &event {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !modifiers.ctrl && !modifiers.command && !modifiers.alt => {
                android_key_to_char(*key, modifiers.shift)
            }
            _ => None,
        };
        translated.push(event);
        if let Some(ch) = text {
            translated.push(egui::Event::Text(ch.to_string()));
        }
    }
    *events = translated;
}

/// Global thread-safe path pointing to the OS-specific application configuration directory
/// (e.g., `~/.config/photon` on Linux, `%APPDATA%\photon` on Windows).
///
/// Automatically creates the directory tree and writes the initial `default.json` layout preset on first access.
static ANDROID_CONFIG_DIR: OnceLock<PathBuf> = OnceLock::new();

pub static APP_CONFIG_DIR: LazyLock<PathBuf> = LazyLock::new(|| {
    let mut path = ANDROID_CONFIG_DIR
        .get()
        .cloned()
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from("config"));
    path.push("photon");

    let _ = std::fs::create_dir_all(&path);

    let layouts_dir = path.join("window_layouts");
    let _ = std::fs::create_dir_all(&layouts_dir);

    let default_layout = layouts_dir.join("default.json");
    if !default_layout.exists() {
        if let Ok(file) = std::fs::File::create(&default_layout) {
            let default_config = configuration::GuiLayout::default();
            let _ = serde_json::to_writer_pretty(file, &default_config);
        }
    }

    path
});

/// Describes the active Gui-mode
#[derive(Clone, PartialEq)]
pub enum GuiMode {
    /// Classic Dockign and tab system (egui_dock).
    Classic,
    /// Free Canvas Mode.
    Canvas,
}

/// The main GUI application state structure.
///
/// Holds the docking state tree, user session parameters, network connection states,
/// and active communication channels between threads.
pub struct Gui {
    /// The docking state tree holding all open tabs (Terminals, Universes, etc.).foo: u32,
    pub tree: DockState<Tab>,
    /// Whether the session settings modal window is currently open.
    pub show_session_settings: bool,
    /// Whether the connection settings modal window is currently open.
    pub show_connection_settings: bool,
    pub layout_manager: LayoutManagerWindow,
    pub show_layout_browser: bool,
    /// The IP address and port of the target kernel server.
    pub server_address: String,
    /// The currently authenticated username.
    pub username: String,
    /// Counter assigned as the unique ID for the next newly created tab.
    pub next_tab_id: u32,
    /// Receiver channel for incoming DMX Universe packet data.
    pub dmx_receiver: Receiver<(u8, [u8; MAX_CHANNEL])>,
    /// Receiver channel for incoming TCP server messages.
    pub tcp_listen_receiver: Option<Receiver<TcpServerMessage>>,
    /// Sender channel for emitting UI events to the controller handler.
    pub ui_event_sender: Sender<UiEvent>,
    /// Receiver channel for consuming UI events in the main event loop.
    pub ui_event_receiver: Receiver<UiEvent>,
    /// Sender channel for transmitting TCP messages to the server.
    pub tcp_write_sender: Option<Sender<TcpClientMessage>>,
    /// The current state of the TCP network connection.
    pub connection_state: ConnectionState,
    /// Persistent application preferences and previous session information.
    pub gui_config: configuration::GuiConfig,
    /// The active user role (e.g. Programmer, Showrunner).
    pub role: UserRole,
    /// Password input buffer for authentication (cleared after login attempts).
    pub password: String,
    /// Temporary draft username used in the session settings window.
    pub draft_username: String,
    /// Temporary draft role selection used in the session settings window.
    pub draft_role: UserRole,
    /// THe active window-layout path
    pub window_layout: PathBuf,
    /// Device config for Universe Panel
    pub device_configuration: Option<Vec<FixtureType>>,
    /// Active layout-mode
    pub gui_mode: GuiMode,
    /// Canvas-Layout (mehrere Seiten) für den Canvas-Modus.
    pub canvas_layout: CanvasLayout,
    /// Touch-friendly in-app keyboard for Android text fields.
    pub virtual_keyboard: VirtualKeyboard,
}

impl Gui {
    /// Creates a new instance of [`Gui`] initialized with default panels, channels, and listeners.
    ///
    /// # Arguments
    /// * `ctx` - The `egui::Context` reference for UI repaint signals.
    pub fn new(ctx: egui::Context) -> Self {
        icons::setup(&ctx);
        let gui_config = configuration::GuiConfig::load(
            &APP_CONFIG_DIR.join("gui_config.json"),
            &APP_CONFIG_DIR.join("session.json"),
        );
        ctx.set_visuals(gui_config.theme.egui_visuals());

        let (dmx_sender, dmx_receiver) = mpsc::channel();

        let (ui_event_sender, ui_event_receiver) = mpsc::channel();

        *UI_EVENT_SENDER.write().unwrap() = Some(ui_event_sender.clone());

        if let Err(e) = udp_client::start_udp_listener(None, dmx_sender, ctx.clone()) {
            r_log!(Error, "Failed to start UDP listener: {}", e);
        }

        let initial_terminal_panel = panels::terminal::TerminalPanel::new(0, false);

        let mut app = Self {
            tree: DockState::new(vec![Tab::Terminal(initial_terminal_panel)]),
            show_session_settings: false,
            show_connection_settings: false,
            show_layout_browser: false,
            layout_manager: LayoutManagerWindow::new(),
            server_address: gui_config.last_ip_address.clone(),
            username: gui_config.session.username.clone(),
            next_tab_id: 1,
            dmx_receiver,
            tcp_listen_receiver: None,
            ui_event_sender,
            ui_event_receiver,
            tcp_write_sender: None,
            connection_state: ConnectionState::Disconnected,
            role: gui_config.session.role,
            password: String::new(),
            draft_username: gui_config.session.username.clone(),
            draft_role: gui_config.session.role,
            window_layout: APP_CONFIG_DIR.join("window_layouts/default.json"),
            device_configuration: None,
            gui_mode: GuiMode::Classic,
            canvas_layout: CanvasLayout::new(),
            virtual_keyboard: VirtualKeyboard::default(),
            gui_config,
        };

        if let Some(target) = parse_args() {
            app.server_address = target;
            app.connect_to_server();
        }

        app
    }

    /// Spawns the TCP client background thread to connect to the configured `server_address`.
    pub fn connect_to_server(&mut self) {
        self.gui_config.last_ip_address = self.server_address.clone();
        self.save_gui_config();

        let (tcp_write_sender, tcp_write_receiver) = mpsc::channel();
        let (tcp_listen_sender, tcp_listen_receiver) = mpsc::channel();
        self.tcp_write_sender = Some(tcp_write_sender);
        self.tcp_listen_receiver = Some(tcp_listen_receiver);

        let server_address_clone = self.server_address.clone();
        std::thread::spawn(move || {
            let target_raw = if server_address_clone.contains(':') {
                server_address_clone
            } else {
                format!("{}:6767", server_address_clone)
            };

            if target_raw.to_socket_addrs().is_ok() {
                let mut tcp_client =
                    TcpClient::new(target_raw, tcp_write_receiver, tcp_listen_sender);
                tcp_client.start_tcp_client();
            } else {
                r_log!(Error, "Failed to resolve server address: {}", target_raw);
                send_ui_event(UiEvent::SetConnectionState {
                    state: ConnectionState::Error,
                });
            }
        });
    }

    fn save_gui_config(&self) {
        self.gui_config
            .save(&APP_CONFIG_DIR.join("gui_config.json"));
    }

    /// Renders the top menu bar containing connection options and window tab controls.
    ///
    /// # Arguments
    /// * `ctx` - The `egui::Context` reference.
    pub fn draw_top_bar(&mut self, ctx: &egui::Context) {
        let previous_theme = self.gui_config.theme;
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("Theme", |ui| {
                    if ui
                        .selectable_value(
                            &mut self.gui_config.theme,
                            eframe::Theme::Dark,
                            "Dark",
                        )
                        .clicked()
                    {
                        ui.close_menu();
                    }
                    if ui
                        .selectable_value(
                            &mut self.gui_config.theme,
                            eframe::Theme::Light,
                            "Light",
                        )
                        .clicked()
                    {
                        ui.close_menu();
                    }
                });

                ui.menu_button("Window", |ui| {
                    if ui.button("Terminal").clicked() {
                        let new_tab_id = self.next_tab_id;
                        self.next_tab_id += 1;

                        let new_terminal_panel = panels::terminal::TerminalPanel::new(
                            new_tab_id,
                            self.connection_state
                                == Connected {
                                    session_state: SessionState::LoggedIn,
                                },
                        );
                        let tab = Tab::Terminal(new_terminal_panel);
                        match self.gui_mode {
                            GuiMode::Classic => {
                                self.tree.main_surface_mut().push_to_focused_leaf(tab);
                            }
                            GuiMode::Canvas => {
                                self.canvas_layout.current_canvas_mut().place_widget_auto(tab, 6, 4);
                            }
                        }
                        ui.close_menu();
                    }

                    if ui.button("Patch").clicked() {
                        let new_tab_id = self.next_tab_id;
                        self.next_tab_id += 1;

                        let new_patch_panel = panels::patch::PatchPanel::new(new_tab_id);
                        let tab = Tab::Patch(new_patch_panel);
                        match self.gui_mode {
                            GuiMode::Classic => {
                                self.tree.main_surface_mut().push_to_focused_leaf(tab);
                            }
                            GuiMode::Canvas => {
                                self.canvas_layout.current_canvas_mut().place_widget_auto(tab, 6, 4);
                            }
                        }
                        ui.close_menu();
                    }

                    if ui.button("Universe").clicked() {
                        let event = UiEvent::SubscribeRequest {
                            topic: DMXConfiguration,
                            update_mode: UpdateMode::OnChange,
                        };
                        if let Err(e) = self.ui_event_sender.send(event) {
                            r_log!(Error, "Failed to send UiEvent: {}", e);
                        }

                        let new_tab_id = self.next_tab_id;
                        self.next_tab_id += 1;

                        let new_universe_panel = panels::universe::UniversePanel::new(new_tab_id);
                        let tab = Tab::Universe(new_universe_panel);
                        match self.gui_mode {
                            GuiMode::Classic => {
                                self.tree.main_surface_mut().push_to_focused_leaf(tab);
                            }
                            GuiMode::Canvas => {
                                self.canvas_layout.current_canvas_mut().place_widget_auto(tab, 6, 4);
                            }
                        }
                        ui.close_menu();
                    }

                    if self.gui_mode == GuiMode::Canvas {
                        if ui.button("Views (ViewBar)").clicked() {
                            let new_tab_id = self.next_tab_id;
                            self.next_tab_id += 1;
                            let tab = Tab::ViewBar(panels::view_bar::ViewBarPanel::new(new_tab_id, 10));
                            self.canvas_layout.current_canvas_mut().place_widget_auto(tab, 1, 10);
                            ui.close_menu();
                        }

                        ui.menu_button("Pages", |ui| {
                            for i in 0..self.canvas_layout.slots.len() {
                                let slot_name = if let Some(slot) = &self.canvas_layout.slots[i] {
                                    format!("{:02}: {}", i + 1, slot.name)
                                } else {
                                    format!("{:02}: (Leer)", i + 1)
                                };
                                let is_current = self.canvas_layout.current_slot == i;
                                if ui.selectable_label(is_current, slot_name).clicked() {
                                    self.canvas_layout.switch_to(i);
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui.button("＋  Neue Seite").clicked() {
                                let next_idx = self.canvas_layout.slots.len();
                                self.canvas_layout.switch_to(next_idx);
                                ui.close_menu();
                            }
                        });
                    }

                    ui.separator();

                    ui.menu_button(format!("{} Layout Mode", icons::regular::LAYOUT), |ui| {
                        if ui.radio(self.gui_mode == GuiMode::Classic, "Classic (Tabs & Dock)").clicked() {
                            self.gui_mode = GuiMode::Classic;
                            ui.close_menu();
                        }
                        if ui.radio(self.gui_mode == GuiMode::Canvas, "Canvas Mode").clicked() {
                            self.gui_mode = GuiMode::Canvas;
                            ui.close_menu();
                        }
                    });

                    ui.separator();

                    if ui.button(format!("{} Save window layout", icons::regular::FLOPPY_DISK)).clicked() {
                        send_ui_event(UiEvent::SaveGuiLayout {
                            path: self.window_layout.clone(),
                            user_role: self.role.clone(),
                        });
                        ui.close_menu();
                    }
                    if ui.button(format!("{} Save window layout as...", icons::regular::FILE_ARROW_DOWN)).clicked() {
                        self.layout_manager.open_save_as();
                        ui.close_menu();
                    }
                    if ui.button(format!("{} Load window layout", icons::regular::FILE_ARROW_UP)).clicked() {
                        self.layout_manager.open_load();
                        ui.close_menu();
                    }
                    if ui.button(format!("{} Reset window layout", icons::regular::ARROW_COUNTER_CLOCKWISE)).clicked() {
                        send_ui_event(UiEvent::ResetGuiLayout);
                        ui.close_menu();
                    }
                });
            })
        });
        if self.gui_config.theme != previous_theme {
            ctx.set_visuals(self.gui_config.theme.egui_visuals());
            self.save_gui_config();
        }
    }

    /// Renders the central docking area managing all active application tabs.
    ///
    /// # Arguments
    /// * `ctx` - The `egui::Context` reference.
    pub fn draw_central_panel(&mut self, ctx: &egui::Context, is_active: bool) {
        egui::CentralPanel::default().show(ctx, |ui| {
            match self.gui_mode {
                GuiMode::Classic => {
                    ui.add_enabled_ui(is_active, |ui| {
                        let mut tab_viewer = MyTabViewer {};
                        DockArea::new(&mut self.tree)
                            .style(egui_dock::Style::from_egui(ui.style().as_ref()))
                            .show_inside(ui, &mut tab_viewer);
                    });
                }
                GuiMode::Canvas => {
                    // Canvas-Modus mit Slot-Sidebar: freie Widget-Positionierung per Maus-Aufziehen
                    self.canvas_layout.ui(ui);
                }
            }

            if !is_active {
                let mut backdrop_rect = ctx.screen_rect();
                backdrop_rect.max.y = ui.max_rect().max.y;

                egui::Area::new(Id::new("modal_backdrop"))
                    .fixed_pos(backdrop_rect.min)
                    .order(Order::Middle)
                    .show(ctx, |ui| {
                        let (_response, painter) = ui
                            .allocate_painter(backdrop_rect.size(), egui::Sense::click_and_drag());
                        painter.rect_filled(
                            backdrop_rect,
                            0.0,
                            egui::Color32::from_black_alpha(160),
                        );
                    });

                egui::Window::new("Connect your Session!")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
                    .order(Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Grid::new("connection_seetings_grid")
                            .num_columns(2)
                            .show(ui, |ui| {
                                ui.label("Server adress ");
                                ui.horizontal(|ui| {
                                    let response =
                                        ui.text_edit_singleline(&mut self.server_address);
                                    register_keyboard_profile(
                                        ui.ctx(),
                                        &response,
                                        KeyboardProfile::Standard,
                                    );
                                    if ui.button("connect").clicked() {
                                        self.connect_to_server();
                                    }
                                });
                            });
                        ui.separator();

                        if matches!(self.connection_state, Connected { .. }) {
                            egui::Grid::new("session_seetings_grid")
                                .num_columns(2)
                                .show(ui, |ui| {
                                    ui.label("Username ");
                                    let response =
                                        ui.text_edit_singleline(&mut self.draft_username);
                                    register_keyboard_profile(
                                        ui.ctx(),
                                        &response,
                                        KeyboardProfile::Standard,
                                    );
                                    ui.end_row();

                                    ui.label("Role");
                                    egui::ComboBox::from_id_source("role_combo")
                                        .selected_text(match self.draft_role {
                                            UserRole::Programmer => "Programmer",
                                            UserRole::BlindProgrammer => "Programmer Blind",
                                            UserRole::Showrunner => "Showrunner",
                                        })
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(
                                                &mut self.draft_role,
                                                UserRole::Programmer,
                                                "Programmer",
                                            );
                                            ui.selectable_value(
                                                &mut self.draft_role,
                                                UserRole::BlindProgrammer,
                                                "Programmer Blind",
                                            );
                                            ui.selectable_value(
                                                &mut self.draft_role,
                                                UserRole::Showrunner,
                                                "Showrunner",
                                            );
                                        });
                                    ui.end_row();

                                    ui.label("Password");
                                    let password_edit =
                                        egui::TextEdit::singleline(&mut self.password)
                                            .password(true);
                                    let response = ui.add(password_edit);
                                    register_keyboard_profile(
                                        ui.ctx(),
                                        &response,
                                        KeyboardProfile::Standard,
                                    );
                                    ui.end_row();
                                });
                            ui.add_space(10.0);

                            if let Connected {
                                session_state: SessionState::LoginFailed(ref reason),
                            } = self.connection_state
                            {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Login fehlgeschlagen: {}",
                                        reason
                                    ))
                                    .color(egui::Color32::RED),
                                );
                                ui.add_space(10.0);
                            }

                            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                                if let Some(token) = self.gui_config.session.token {
                                    if ui.button("Reconnect").clicked() {
                                        if let Err(e) = self
                                            .ui_event_sender
                                            .send(UiEvent::ReloginRequest { token })
                                        {
                                            r_log!(Error, "Failed to send UiEvent: {}", e);
                                        }
                                    }
                                }
                                if ui.button("Login").clicked() {
                                    self.username = self.draft_username.clone();
                                    self.role = self.draft_role;
                                    self.gui_config.session.username = self.username.clone();
                                    self.gui_config.session.role = self.role;

                                    let event = UiEvent::LoginRequest {
                                        user_name: self.username.clone(),
                                        password: self.password.clone(),
                                        user_role: self.role.clone(),
                                    };
                                    if let Err(e) = self.ui_event_sender.send(event) {
                                        r_log!(Error, "Failed to send UiEvent: {}", e);
                                    }
                                    self.password.clear();
                                }
                            });
                            ui.add_space(10.0);
                        }
                    });
            }
        });
    }

    /// Renders the modal window for configuring server IP address and triggering connections.
    ///
    /// # Arguments
    /// * `ctx` - The `egui::Context` reference.
    pub fn draw_connection_settings(&mut self, ctx: &egui::Context) {
        let mut is_connection_open = self.show_connection_settings;
        let mut request_conn_close = false;

        if is_connection_open {
            egui::Window::new("Connection Settings")
                .open(&mut is_connection_open)
                .collapsible(false)
                .resizable([false, false])
                .pivot(Align2::CENTER_CENTER)
                .show(ctx, |ui| {
                    egui::Grid::new("connection_seetings_grid")
                        .num_columns(2)
                        .show(ui, |ui| {
                            ui.label("Server address ");
                            let response = ui.text_edit_singleline(&mut self.server_address);
                            register_keyboard_profile(
                                ui.ctx(),
                                &response,
                                KeyboardProfile::Standard,
                            );
                        });
                    ui.add_space(10.0);

                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        if ui.button("Connect").clicked() {
                            self.connect_to_server();
                            request_conn_close = true;
                        }
                        if ui.button("Close").clicked() {
                            request_conn_close = true;
                        }
                    });
                });
        }

        if request_conn_close {
            is_connection_open = false;
        }

        self.show_connection_settings = is_connection_open;
    }

    /// Renders the modal window for user authentication and role selection.
    ///
    /// # Arguments
    /// * `ctx` - The `egui::Context` reference.
    pub fn draw_session_settings(&mut self, ctx: &egui::Context) {
        let mut is_session_open = self.show_session_settings;
        let mut request_close = false;
        if is_session_open {
            egui::Window::new("Session Settings")
                .open(&mut is_session_open)
                .collapsible(false)
                .resizable([false, false])
                .pivot(Align2::CENTER_CENTER)
                .show(ctx, |ui| {
                    egui::Grid::new("session_seetings_grid")
                        .num_columns(2)
                        .show(ui, |ui| {
                            ui.label("Username ");
                            let response = ui.text_edit_singleline(&mut self.draft_username);
                            register_keyboard_profile(
                                ui.ctx(),
                                &response,
                                KeyboardProfile::Standard,
                            );
                            ui.end_row();

                            ui.label("Role");
                            egui::ComboBox::from_id_source("role_combo")
                                .selected_text(match self.draft_role {
                                    UserRole::Programmer => "Programmer",
                                    UserRole::BlindProgrammer => "Programmer Blind",
                                    UserRole::Showrunner => "Showrunner",
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.draft_role,
                                        UserRole::Programmer,
                                        "Programmer",
                                    );
                                    ui.selectable_value(
                                        &mut self.draft_role,
                                        UserRole::BlindProgrammer,
                                        "Programmer Blind",
                                    );
                                    ui.selectable_value(
                                        &mut self.draft_role,
                                        UserRole::Showrunner,
                                        "Showrunner",
                                    );
                                });
                            ui.end_row();

                            ui.label("Password");
                            let password_edit =
                                egui::TextEdit::singleline(&mut self.password).password(true);
                            let response = ui.add(password_edit);
                            register_keyboard_profile(
                                ui.ctx(),
                                &response,
                                KeyboardProfile::Standard,
                            );
                            ui.end_row();
                        });
                    ui.add_space(10.0);

                    if let Connected {
                        session_state: SessionState::LoginFailed(ref reason),
                    } = self.connection_state
                    {
                        ui.label(
                            egui::RichText::new(format!("Login fehlgeschlagen: {}", reason))
                                .color(egui::Color32::RED),
                        );
                        ui.add_space(10.0);
                    }

                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        if ui.button("Login").clicked() {
                            self.username = self.draft_username.clone();
                            self.role = self.draft_role;
                            self.gui_config.session.username = self.username.clone();
                            self.gui_config.session.role = self.role;

                            let event = UiEvent::LoginRequest {
                                user_name: self.username.clone(),
                                password: self.password.clone(),
                                user_role: self.role.clone(),
                            };
                            if let Err(e) = self.ui_event_sender.send(event) {
                                r_log!(Error, "Failed to send UiEvent: {}", e);
                            } else {
                                request_close = true;
                            }
                            self.password.clear();
                        }
                        if ui.button("Close").clicked() {
                            request_close = true;
                        }
                    });
                });
        }
        if request_close {
            is_session_open = false;
        }
        self.show_session_settings = is_session_open;
    }

    /// Shows the Widget-selector-popup.
    pub fn draw_canvas_placement_popup(&mut self, ctx: &egui::Context) {
        if self.canvas_layout.current_canvas_mut().pending_placement.is_none() {
            return;
        }

        let logged_in = self.connection_state == Connected { session_state: SessionState::LoggedIn };
        let mut chosen: Option<Tab> = None;
        let mut cancel = false;

        egui::Window::new("Place Widget")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Terminal").clicked() {
                        let id = self.next_tab_id;
                        self.next_tab_id += 1;
                        chosen = Some(Tab::Terminal(panels::terminal::TerminalPanel::new(id, logged_in)));
                    }
                    if ui.button("Universe").clicked() {
                        let _ = self.ui_event_sender.send(UiEvent::SubscribeRequest { topic: DMXConfiguration, update_mode: UpdateMode::OnChange });
                        let id = self.next_tab_id;
                        self.next_tab_id += 1;
                        chosen = Some(Tab::Universe(panels::universe::UniversePanel::new(id)));
                    }
                    if ui.button("Patch").clicked() {
                        let id = self.next_tab_id;
                        self.next_tab_id += 1;
                        chosen = Some(Tab::Patch(panels::patch::PatchPanel::new(id)));
                    }
                    if ui.button("Views").clicked() {
                        let id = self.next_tab_id;
                        self.next_tab_id += 1;
                        let slot_count = if let Some(region) = &self.canvas_layout.current_canvas_mut().pending_placement {
                            (region.col_span * region.row_span).saturating_sub(1).max(10)
                        } else {
                            10
                        };
                        chosen = Some(Tab::ViewBar(panels::view_bar::ViewBarPanel::new(id, slot_count)));
                    }
                    ui.add_space(10.0);
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

        if let Some(tab) = chosen {
            if let Some(region) = self.canvas_layout.current_canvas_mut().pending_placement.take() {
                self.canvas_layout.current_canvas_mut().place_widget(tab, region);
            }
        } else if cancel {
            self.canvas_layout.current_canvas_mut().pending_placement = None;
        }
    }

    /// Renders the bottom status bar displaying connection status indicator, username, role, and application version.
    ///
    /// # Arguments
    /// * `ctx` - The `egui::Context` reference.
    pub fn draw_bottom_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("bottom_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let status_color = match &self.connection_state {
                    ConnectionState::Disconnected
                    | ConnectionState::Error
                    | ConnectionState::Kicked => egui::Color32::RED,
                    ConnectionState::ConnectionPending => egui::Color32::YELLOW,
                    Connected { session_state } => match session_state {
                        SessionState::LoginFailed(_) => egui::Color32::YELLOW,
                        SessionState::LoggedIn => egui::Color32::GREEN,
                        SessionState::LoginPending | SessionState::LoggedOut => {
                            egui::Color32::YELLOW
                        }
                    },
                };

                let popup_id = ui.make_persistent_id("bottom_connection_menu_popup");

                let label_text = if let Connected {
                    session_state: SessionState::LoggedIn,
                } = self.connection_state
                {
                    format!("{} {} | {}", icons::regular::USER, self.username, self.role.to_string())
                } else {
                    "Logged out".to_string()
                };

                let font_id = egui::TextStyle::Body.resolve(ui.style());
                let galley =
                    ui.painter()
                        .layout_no_wrap(label_text, font_id, ui.visuals().text_color());

                let circle_radius = 4.0;
                let spacing = 6.0;
                let total_width = (circle_radius * 2.0) + spacing + galley.size().x;
                let total_height = (circle_radius * 2.0)
                    .max(galley.size().y)
                    .max(ui.spacing().interact_size.y);

                let (rect, status_response) =
                    ui.allocate_exact_size(vec2(total_width, total_height), egui::Sense::click());

                if ui.is_rect_visible(rect) {
                    if status_response.hovered() {
                        ui.painter().rect_filled(
                            rect.expand(2.0),
                            ui.visuals().widgets.hovered.rounding,
                            ui.visuals().widgets.hovered.bg_fill,
                        );
                    }

                    let circle_center = egui::pos2(rect.min.x + circle_radius, rect.center().y);
                    ui.painter()
                        .circle_filled(circle_center, circle_radius, status_color);

                    let text_pos = egui::pos2(
                        rect.min.x + (circle_radius * 2.0) + spacing,
                        rect.center().y - galley.size().y / 2.0,
                    );
                    let text_color = if status_response.hovered() {
                        ui.visuals().widgets.hovered.text_color()
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.painter().galley(text_pos, galley, text_color);
                }

                let status_response =
                    status_response.on_hover_cursor(egui::CursorIcon::PointingHand);

                if status_response.clicked() {
                    ui.memory_mut(|mem| mem.toggle_popup(popup_id));
                }

                egui::popup::popup_above_or_below_widget(
                    ui,
                    popup_id,
                    &status_response,
                    egui::AboveOrBelow::Above,
                    egui::PopupCloseBehavior::CloseOnClickOutside,
                    |ui| {
                        ui.set_min_width(150.0);

                        if ui.button(format!("{} Connection Settings", icons::regular::LINK)).clicked() {
                            self.show_connection_settings = true;
                            ui.memory_mut(|mem| mem.close_popup());
                        }

                        if ui
                            .add_enabled(
                                matches!(self.connection_state, Connected { .. }),
                                egui::Button::new(format!("{} Session Settings", icons::regular::GEAR)),
                            )
                            .clicked()
                        {
                            self.show_session_settings = true;
                            self.draft_username = self.username.clone();
                            self.draft_role = self.role.clone();
                            self.password.clear();
                            ui.memory_mut(|mem| mem.close_popup());
                        }

                        if ui
                            .add_enabled(
                                matches!(
                                    self.connection_state,
                                    Connected {
                                        session_state: SessionState::LoggedIn
                                    }
                                ),
                                egui::Button::new(format!("{} Logout", icons::regular::SIGN_OUT)),
                            )
                            .clicked()
                        {
                            let event = UiEvent::LogoutRequest;
                            if let Err(e) = self.ui_event_sender.send(event) {
                                r_log!(Error, "Failed to send UiEvent: {}", e);
                            }
                            ui.memory_mut(|mem| mem.close_popup());
                        }

                        if ui
                            .add_enabled(
                                !matches!(self.connection_state, ConnectionState::Disconnected),
                                egui::Button::new(format!("{} Disconnect", icons::regular::LINK_BREAK)),
                            )
                            .clicked()
                        {
                            let event = UiEvent::DisconnectRequest;
                            if let Err(e) = self.ui_event_sender.send(event) {
                                r_log!(Error, "Failed to send UiEvent: {}", e);
                            }
                            ui.memory_mut(|mem| mem.close_popup());
                        }
                    },
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(format!(
                            "Photon Version: {}",
                            networking::messages::get_protocol_version().1
                        ));
                        if self.virtual_keyboard.is_open() {
                            if ui.small_button(format!("{} Keyboard schließen", icons::regular::KEYBOARD)).clicked() {
                                self.virtual_keyboard.close();
                            }
                        } else if ui.small_button(format!("{} Keyboard", icons::regular::KEYBOARD)).clicked() {
                            self.virtual_keyboard.open(ctx.memory(|mem| mem.focused()));
                        }
                    });
                });
            });
        });
    }
}

impl eframe::App for Gui {
    /// Main frame update callback invoked on every UI render pass.
    ///
    /// Processes queued DMX packets, network server messages, and UI events,
    /// then renders all UI components and panels.
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.virtual_keyboard.begin_frame(ctx);

        #[cfg(target_os = "android")]
        if ctx.wants_keyboard_input() {
            ctx.input_mut(|input| add_android_keyboard_text_events(&mut input.events));
        }

        controller::handle_dmx_data(
            &self.dmx_receiver,
            &mut self.tree,
            &mut self.canvas_layout,
            &self.gui_mode,
        );
        controller::handle_incoming_network_data(
            &mut self.tcp_listen_receiver,
            &mut self.gui_config,
            &mut self.tree,
            &mut self.canvas_layout,
            &self.gui_mode);
        controller::handle_events(
            &self.ui_event_receiver,
            &mut self.tcp_write_sender,
            &mut self.connection_state,
            &mut self.tree,
            &mut self.canvas_layout,
        );

        let is_active = self.connection_state
            == Connected {
                session_state: SessionState::LoggedIn,
            };

        self.draw_top_bar(ctx);
        self.draw_bottom_bar(ctx);
        self.draw_central_panel(ctx, is_active);
        self.draw_connection_settings(ctx);
        self.draw_session_settings(ctx);
        self.draw_canvas_placement_popup(ctx);

        self.layout_manager.show(ctx);
        self.virtual_keyboard.draw(ctx);
    }

    /// Application exit callback.
    ///
    /// Sends logout and disconnect requests to clean up network connections cleanly before shutdown.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        r_log!(Info, "Shutting down..");

        if let Some(sender) = self.tcp_write_sender.take() {
            let _ = sender.send(TcpClientMessage::Logout);
        }

        send_ui_event(UiEvent::DisconnectRequest);
    }
}

#[cfg(test)]
mod android_keyboard_tests {
    use super::*;

    #[test]
    fn translates_physical_key_events_in_order() {
        let mut events = vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }];

        add_android_keyboard_text_events(&mut events);

        assert_eq!(
            events,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::default(),
                },
                egui::Event::Text("a".to_owned()),
            ]
        );
    }

    #[test]
    fn maps_shifted_keys_and_leaves_control_keys_unmapped() {
        assert_eq!(android_key_to_char(egui::Key::Num1, true), Some('!'));
        assert_eq!(android_key_to_char(egui::Key::OpenBracket, false), Some('['));
        assert_eq!(android_key_to_char(egui::Key::Enter, false), None);
    }
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use common::logging::{FileSink, Logger, TerminalSink};
    use winit::platform::android::EventLoopBuilderExtAndroid;

    let internal_data_path = app.internal_data_path();
    if let Some(path) = &internal_data_path {
        let log_path = path.join("rektal_gui.log");
        if let Some(log_path) = log_path.to_str() {
            Logger::global().add_sink(Box::new(FileSink::new(log_path)));
        }
    }
    Logger::global().add_sink(Box::new(TerminalSink { cli_prompt: None }));

    match internal_data_path {
        Some(path) => {
            if ANDROID_CONFIG_DIR.set(path.join("config")).is_err() {
                r_log!(Error, "Android config directory was already initialized");
            }
        }
        None => r_log!(Error, "Android internal data directory is unavailable"),
    }

    let mut options = eframe::NativeOptions::default();
    options.event_loop_builder = Some(Box::new(move |builder| {
        builder.with_android_app(app);
    }));

    r_log!(Info, "Starting R.E.K.T.A.L. on Android");
    if let Err(error) = eframe::run_native(
        "R.E.K.T.A.L.",
        options,
        Box::new(|cc| Ok(Box::new(Gui::new(cc.egui_ctx.clone())))),
    ) {
        r_log!(Error, "Failed to start Android GUI: {}", error);
    }
}

/// Parses CLI command-line arguments to extract an auto-connect target address (`-c`, `--connect`, `-conn`).
///
/// # Returns
/// `Option<String>` containing the server target address if supplied in CLI arguments.
pub fn parse_args() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let mut iter = args.iter();

    while let Some(arg) = iter.next() {
        if arg == "-c" || arg == "--connect" || arg == "-conn" {
            if let Some(target) = iter.next() {
                return Some(target.clone());
            }
        }
    }
    None
}

/// Custom `egui_dock::TabViewer` implementation for rendering docking tabs.
pub struct MyTabViewer;

impl TabViewer for MyTabViewer {
    type Tab = Tab;

    /// Returns the header title for the given tab.
    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        tab.title().into()
    }

    /// Renders the inner content UI of the tab.
    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        tab.ui(ui);
    }

    /// Returns the unique `egui::Id` identifier for tab tracking.
    fn id(&mut self, tab: &mut Self::Tab) -> Id {
        Id::new(tab.unique_id())
    }

    /// Handles closing of a tab, invoking the tab's close lifecycle logic.
    fn on_close(&mut self, tab: &mut Self::Tab) -> bool {
        tab.on_close();
        true
    }
}