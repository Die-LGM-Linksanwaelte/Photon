//! # Controller Module
//!
//! The `controller` module acts as the central event handler and coordinator
//! for the Photon GUI application.
//!
//! It is responsible for:
//! - Draining incoming DMX universe stream data and updating universe UI panels.
//! - Dispatching global UI events ([`UiEvent`]) via channels.
//! - Processing network messages ([`TcpServerMessage`]) received from the kernel server.
//! - Handling UI action events and updating central application states (`ConnectionState`, `SessionState`).

use std::cmp::PartialEq;
use crate::canvas::CanvasLayout;
use crate::configuration::{GuiConfig, GuiLayout};
use crate::network::connection_state::SessionState::{LoggedIn, LoggedOut, LoginFailed};
use crate::network::connection_state::{ConnectionState, SessionState};
use crate::network::udp_client::MAX_CHANNEL;
use crate::{panels, GuiMode};
use crate::panels::terminal::TextFragment;
use crate::panels::{Tab, TabSaveData};
use common::logging::LogLevel;
use common::logging::LogLevel::*;
use common::networking::messages::{SessionID, TcpClientMessage, TcpServerMessage, UserRole};
use common::networking::subscription_objects::{SubscribeTopic, TopicPayload, UpdateMode};
use common::{r_debug_log, r_log};
use eframe::egui::Color32;
use egui_dock::DockState;
use std::fmt;
use std::fmt::{Display, Formatter};
use std::fs::OpenOptions;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

/// Enum describing global GUI events dispatched across the application.
///
/// These events represent user interactions or system actions that require
/// coordination between UI panels, the central state, or network threads.
pub enum UiEvent {
    /// Updates the central connection and session states of the GUI application.
    SetConnectionState {
        /// The target connection state to apply.
        state: ConnectionState,
    },
    ///Saves the Gui layout to a gui_config.json file
    SaveGuiLayout {
        path: PathBuf,
        user_role: UserRole,
    },
    LoadGuiLayout {
        path: PathBuf,
    },
    ResetGuiLayout,
    /// Sends a command entered in a terminal panel to the kernel server (or processes built-in commands).
    SendTerminalCommand {
        /// The unique ID of the terminal tab originating the command.
        id: u32,
        /// The command string entered by the user.
        command: String,
    },
    /// Initiates a login request to the kernel server with user credentials.
    LoginRequest {
        /// The plain text password entered by the user.
        password: String,
        /// The username for authentication.
        user_name: String,
        /// The requested user role (e.g., Programmer, Showrunner).
        user_role: UserRole,
    },
    /// Requests resumption of a previously authenticated session.
    ReloginRequest {
        token: SessionID,
    },
    /// Requests a user session logout from the kernel server.
    LogoutRequest,
    /// Forcefully disconnects the TCP network connection.
    DisconnectRequest,
    /// Subscribes to a data topic (e.g. DMX configuration updates) from the server.
    SubscribeRequest {
        /// The subscription topic requested.
        topic: SubscribeTopic,
        update_mode: UpdateMode,
    },
    UnsubscribeRequest {
        topic: SubscribeTopic,
    },
    CloseTab {
        tab: Tab,
    },
    /// Wechselt zu einem Canvas-Seiten-Slot (0..=9).
    SwitchCanvasSlot(usize),
    /// Benennt einen Canvas-Seiten-Slot um.
    RenameCanvasSlot { slot: usize, name: String },
    /// Leert einen Canvas-Seiten-Slot.
    ClearCanvasSlot(usize),
}

/// Implements the `Display` trait for [`UiEvent`] to provide human-readable string representations.
impl Display for UiEvent {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            UiEvent::SendTerminalCommand { id, command } => {
                write!(f, "SendTerminalCommand, id: {}, command: {}", id, command)
            }
            UiEvent::LoginRequest {
                user_name,
                password: _,
                user_role,
            } => write!(
                f,
                "LoginRequest, username: {}, role: {}",
                user_name, user_role
            ),
            UiEvent::ReloginRequest { .. } => write!(f, "ReloginRequest"),
            UiEvent::SetConnectionState { state } => write!(f, "SetConnectionState: {}", state),
            UiEvent::LogoutRequest => write!(f, "LogoutRequest"),
            UiEvent::DisconnectRequest => write!(f, "DisconnectRequest"),
            UiEvent::SubscribeRequest { topic , update_mode } => write!(f, "SubscribeRequest, topic: {}, update_mode: {}", topic, update_mode),
            UiEvent::SaveGuiLayout { path, user_role } => write!(
                f,
                "SaveGuiLayout, path: {}, UserRole: {}",
                path.display(),
                user_role
            ),
            UiEvent::LoadGuiLayout { path } => write!(f, "LoadGuiLayout: {}", path.display()),
            UiEvent::ResetGuiLayout => write!(f, "ResetGuiLayout"),
            UiEvent::CloseTab { tab } => write!(f, "CloseTab: {}", tab),
            UiEvent::UnsubscribeRequest { topic } => write!(f, "UnsubscribeRequest: {}", topic),
            UiEvent::SwitchCanvasSlot(slot) => write!(f, "SwitchCanvasSlot: {}", slot),
            UiEvent::RenameCanvasSlot { slot, name } => write!(f, "RenameCanvasSlot: {} -> {}", slot, name),
            UiEvent::ClearCanvasSlot(slot) => write!(f, "ClearCanvasSlot: {}", slot),
        }
    }
}

/// Drains incoming DMX universe frame data from the UDP receiver channel
/// and updates the matching Universe panels in the docking tree.
///
/// # Arguments
/// * `dmx_receiver` - Receiver channel producing `(universe_id, dmx_data)` tuples.
/// * `tree` - Mutable reference to the UI docking tree containing active tabs.
pub(crate) fn handle_dmx_data(
    dmx_receiver: &Receiver<(u8, [u8; MAX_CHANNEL])>,
    tree: &mut DockState<Tab>,
    canvas_layout: &mut CanvasLayout,
    ui_mode: &GuiMode,
) {
    while let Ok((universe_id, dmx_data)) = dmx_receiver.try_recv() {
        if ui_mode == &GuiMode::Classic {
            for (_, tab) in tree.iter_all_tabs_mut() {
                if let Tab::Universe(panel) = tab {
                    if panel.selected_universe - 1 == universe_id {
                        panel.dmx_data.copy_from_slice(&dmx_data);
                    }
                }
            }
        } else {
            let current_slot = canvas_layout.current_slot;
            if let Some(slot) = canvas_layout.slots.get_mut(current_slot).and_then(Option::as_mut) {
                for widget in &mut slot.canvas.widgets {
                    if let Tab::Universe(panel) = &mut widget.content {
                        if panel.selected_universe - 1 == universe_id {
                            panel.dmx_data.copy_from_slice(&dmx_data);
                        }
                    }
                }
            }
        }
    }
}

/// Returns the count of tabs in the docking tree that are of the same variant type as the provided tab.
pub fn get_tab_count<'a>(tab: &Tab, tabs: impl Iterator<Item = &'a Tab>) -> u32 {
    tabs.filter(|candidate| tab.is_same_type(candidate)).count() as u32
}

/// Thread-safe helper to send a [`UiEvent`] into the global [`crate::UI_EVENT_SENDER`] channel.
///
/// # Arguments
/// * `event` - The [`UiEvent`] to send.
pub fn send_ui_event(event: UiEvent) {
    if let Ok(guard) = crate::UI_EVENT_SENDER.read() {
        if let Some(sender) = guard.as_ref() {
            let _ = sender.send(event);
        }
    }
}

/// Maps a common [`LogLevel`] enum variant to a corresponding `egui` [`Color32`] for UI rendering.
///
/// # Arguments
/// * `level` - The log level to convert.
///
/// # Returns
/// An `egui::Color32` representing the log level.
pub fn log_level_to_color32(level: LogLevel) -> Color32 {
    match level {
        SuccessEvent => Color32::GREEN,
        Info => Color32::BLUE,
        Warning => Color32::YELLOW,
        Error => Color32::RED,
        UserError => Color32::GOLD,
        UserSuccess => Color32::LIGHT_GREEN,
    }
}

/// Saves the current GUI layout to a JSON file at the specified path.
fn save_gui_layout(path_buf: PathBuf, tree: &mut DockState<Tab>, user_role: UserRole) {
    if let Some(parent) = path_buf.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let file = match OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&path_buf)
    {
        Ok(file) => file,
        Err(e) => {
            r_log!(Error, "Failed to open config file {:?}: {}", path_buf, e);
            return;
        }
    };

    let saved_layout = tree.map_tabs(|tab| {
        match tab {
            Tab::Universe(universe_panel) => TabSaveData::Universe {
                selected_universe: universe_panel.selected_universe,
            },
            Tab::Terminal(_) => TabSaveData::Terminal,
            Tab::Patch(_) => TabSaveData::Patch,
            Tab::ViewBar(panel) => TabSaveData::ViewBar { slot_count: panel.slots.len() },
        }
    });

    let gui_layout = GuiLayout {
        role: user_role,
        description: "".to_string(),
        window_layout: saved_layout,
    };

    if let Err(e) = serde_json::to_writer_pretty(file, &gui_layout) {
        r_log!(Error, "Failed to serialize GUI config: {}", e);
    }
}

/// Loads a GUI layout from a JSON file and applies it to the docking tree.
fn load_gui_layout(path_buf: PathBuf, tree: &mut DockState<Tab>) {
    let file = match std::fs::File::open(&path_buf) {
        Ok(f) => f,
        Err(e) => {
            r_log!(Warning, "Could not open layout file {:?}: {}", path_buf, e);
            return;
        }
    };

    let gui_config: GuiLayout = match serde_json::from_reader(file) {
        Ok(cfg) => cfg,
        Err(e) => {
            r_log!(Error, "Failed to parse GUI config: {}", e);
            return;
        }
    };

    *tree = gui_config
        .window_layout
        .map_tabs(|save_data| match save_data {
            TabSaveData::Terminal => Tab::Terminal(panels::terminal::TerminalPanel::new(0, false)),
            TabSaveData::Patch => Tab::Patch(panels::patch::PatchPanel::new(0)),
            TabSaveData::Universe { selected_universe } => {
                let mut panel = panels::universe::UniversePanel::new(0);
                panel.selected_universe = *selected_universe;
                Tab::Universe(panel)
            }
            TabSaveData::ViewBar { slot_count } => {
                Tab::ViewBar(panels::view_bar::ViewBarPanel::new(0, *slot_count))
            }
        });

    let mut id = 1;
    for (_, tab) in tree.iter_all_tabs_mut() {
        match tab {
            Tab::Terminal(p) => {
                p.tab_id = id;
                id += 1;
            }
            Tab::Patch(p) => {
                p.tab_id = id;
                id += 1;
            }
            Tab::Universe(p) => {
                p.tab_id = id;
                id += 1;
            }
            Tab::ViewBar(p) => {
                p.tab_id = id;
                id += 1;
            }
        }
    }

    r_log!(
        UserSuccess,
        "Successfully loaded GUI layout from {:?}",
        path_buf
    );
}

/// Processes a command entered into a terminal tab.
///
/// Handles built-in local terminal commands (like `"logout"`) directly or packages
/// generic commands into a [`TcpClientMessage::ExecuteCommand`] to send to the server.
///
/// # Arguments
/// * `id` - The unique ID of the terminal tab.
/// * `command` - The command string entered by the user.
/// * `tcp_sender` - Optional sender channel to transmit messages to the TCP network thread.
/// * `tree` - Mutable reference to the UI docking tree to update terminal outputs.
fn process_terminal_command(
    id: u32,
    command: String,
    tcp_sender: &Option<Sender<TcpClientMessage>>,
    tree: &mut DockState<Tab>,
) {
    match command.as_str() {
        "logout" => {
            send_ui_event(UiEvent::LogoutRequest);
            for (_, tab) in tree.iter_all_tabs_mut() {
                if let Tab::Terminal(panel) = tab {
                    panel.add_fragments(vec![TextFragment {
                        text: "[SUCCESS] Logout successful, Terminal inactive!".to_string(),
                        color: log_level_to_color32(SuccessEvent),
                    }]);
                };
            }
        }
        _ => {
            let msg = TcpClientMessage::ExecuteCommand {
                response_id: id,
                command,
            };
            if let Some(tcp_sender) = tcp_sender {
                if let Err(e) = tcp_sender.send(msg) {
                    r_log!(Error, "Failed to send execute command: {}", e);
                }
            } else {
                r_log!(
                    Error,
                    "Failed to send execute command: tcp sender doesn't exist"
                );
            }
        }
    }
}

/// Implements `PartialEq` for references to [`GuiMode`] to allow comparison between `&GuiMode` and `GuiMode`.
impl PartialEq<GuiMode> for &GuiMode {
    fn eq(&self, other: &GuiMode) -> bool {
        match (self, other) {
            (GuiMode::Classic, GuiMode::Classic) => true,
            (GuiMode::Canvas, GuiMode::Canvas) => true,
            _ => false,
        }
    }
}

/// Drains incoming network messages ([`TcpServerMessage`]) from the TCP receiver channel
/// and updates UI tabs or triggers connection state changes.
///
/// # Arguments
/// * `tcp_receiver` - Mutable reference to the optional TCP network message receiver channel.
/// * `tree` - Mutable reference to the UI docking tree.
pub(crate) fn handle_incoming_network_data(
    tcp_receiver: &mut Option<Receiver<TcpServerMessage>>,
    gui_config: &mut GuiConfig,
    tree: &mut DockState<Tab>,
    canvas_layout: &mut CanvasLayout,
    ui_mode: &GuiMode
) {
    if let Some(tcp_receiver) = tcp_receiver {
        while let Ok(msg) = tcp_receiver.try_recv() {
            match msg {
                TcpServerMessage::CommandOutput {
                    answer,
                    response_id,
                } => {
                    if ui_mode == GuiMode::Classic {
                        for (_, tab) in tree.iter_all_tabs_mut() {
                            if let Tab::Terminal(panel) = tab {
                                if panel.tab_id == response_id {
                                    let (log_level, ref answer_string) = answer;
                                    panel.add_fragments(vec![TextFragment {
                                        text: format!("[{}]: {}", log_level, answer_string),
                                        color: log_level_to_color32(log_level),
                                    }]);
                                }
                            }
                        }
                    } else {
                        let current_slot = canvas_layout.current_slot;
                        if let Some(slot) = canvas_layout.slots.get_mut(current_slot).and_then(Option::as_mut) {
                            for widget in &mut slot.canvas.widgets {
                                if let Tab::Terminal(panel) = &mut widget.content {
                                    if panel.tab_id == response_id {
                                        let (log_level, ref answer_string) = answer;
                                        panel.add_fragments(vec![TextFragment {
                                            text: format!("[{}]: {}", log_level, answer_string),
                                            color: log_level_to_color32(log_level),
                                        }]);
                                    }
                                }
                            }
                        }
                    }
                }
                TcpServerMessage::LoginOk { token } => {
                    r_log!(UserSuccess, "Login Successful! Token: {}", token);
                    save_session_token(gui_config, Some(token));
                    send_ui_event(UiEvent::SetConnectionState {
                        state: ConnectionState::Connected {
                            session_state: LoggedIn,
                        },
                    });
                }
                TcpServerMessage::LoginFailed { reason } => {
                    r_log!(UserError, "Login Failed: {}", reason);
                    send_ui_event(UiEvent::SetConnectionState {
                        state: ConnectionState::Connected {
                            session_state: LoginFailed(reason),
                        },
                    });
                }
                TcpServerMessage::LogoutOk => {
                    r_log!(UserSuccess, "Logout Successful");
                    save_session_token(gui_config, None);
                    send_ui_event(UiEvent::SetConnectionState {
                        state: ConnectionState::Connected {
                            session_state: LoggedOut,
                        },
                    });
                }
                TcpServerMessage::TopicUpdate { data } => match data {
                    TopicPayload::Gdtfs(_) => {} //TODO..
                    TopicPayload::Fixtures(_) => {} //TODO..
                    TopicPayload::Programmer(_) => {} //TODO..
                    TopicPayload::DMXConfiguration(dmx_config) => {
                        if ui_mode == GuiMode::Classic {
                            for (_, tab) in tree.iter_all_tabs_mut() {
                                if let Tab::Universe(panel) = tab {
                                    panel.device_configuration = Some(dmx_config.clone());
                                }
                            }
                        } else {
                            let current_slot = canvas_layout.current_slot;
                            if let Some(slot) = canvas_layout.slots.get_mut(current_slot).and_then(Option::as_mut) {
                                for widget in &mut slot.canvas.widgets {
                                    if let Tab::Universe(panel) = &mut widget.content {
                                        panel.device_configuration = Some(dmx_config.clone());
                                    }
                                }
                            }
                        }
                    }
                },
                TcpServerMessage::ShutdownAnnouncement => {
                    send_ui_event(UiEvent::SetConnectionState {
                        state: ConnectionState::Disconnected,
                    });
                }
                TcpServerMessage::Unauthenticated => {
                    r_log!(
                        UserError,
                        "Server couldn't handle request: User Unauthenticated!"
                    );
                }
                TcpServerMessage::ReloginOk { token } => {
                    r_log!(UserSuccess, "Relogin Successful! Token: {}", token);
                    save_session_token(gui_config, Some(token));
                    send_ui_event(UiEvent::SetConnectionState {
                        state: ConnectionState::Connected {
                            session_state: LoggedIn,
                        },
                    });
                }
                TcpServerMessage::ReloginFailed { reason } => {
                    r_log!(UserError, "Relogin failed: {}", reason);
                    save_session_token(gui_config, None);
                    send_ui_event(UiEvent::SetConnectionState {
                        state: ConnectionState::Connected {
                            session_state: LoginFailed(reason),
                        },
                    });
                }
                TcpServerMessage::Kicked { reason } => {
                    r_log!(UserError, "Client was kicked: {}", reason);
                    send_ui_event(UiEvent::SetConnectionState {
                        state: ConnectionState::Kicked,
                    });
                }
                TcpServerMessage::ImplicitCommandOutput { .. } => {} //TODO..
                TcpServerMessage::ImportFinished { .. } => {} //TODO..
                TcpServerMessage::FetchResult { .. } => {} //TODO..
                TcpServerMessage::ValuesTaken { .. } => {} //TODO..
                TcpServerMessage::EditGranted { .. } => {}
                TcpServerMessage::EditDenied { .. } => {}
                TcpServerMessage::DropEditAck(_) => {}
            }
        }
    }
}

/// Saves the session token in the app config and persists it to disk.
fn save_session_token(gui_config: &mut GuiConfig, token: Option<SessionID>) {
    gui_config.session.token = token;
    gui_config.save(&crate::APP_CONFIG_DIR.join("gui_config.json"));
}

/// Drains and processes all queued [`UiEvent`] items sent from UI interactions or network handlers.
///
/// Manages connection state transitions, sends outgoing TCP messages, and activates/deactivates
/// UI panels in the docking tree accordingly.
///
/// # Arguments
/// * `ui_receiver` - Receiver channel for queued [`UiEvent`]s.
/// * `tcp_sender` - Mutable reference to the optional TCP client sender channel.
/// * `connection_state` - Mutable reference to the application's central [`ConnectionState`].
/// * `tree` - Mutable reference to the UI docking tree.
/// * `canvas_layout` - Mutable reference to the canvas layout manager.
pub(crate) fn handle_events(
    ui_receiver: &Receiver<UiEvent>,
    tcp_sender: &mut Option<Sender<TcpClientMessage>>,
    connection_state: &mut ConnectionState,
    tree: &mut DockState<Tab>,
    canvas_layout: &mut CanvasLayout,
) {
    while let Ok(event) = ui_receiver.try_recv() {
        r_debug_log!(Info, "UIEvent: {}", event);
        match event {
            UiEvent::SendTerminalCommand { id, command } => {
                process_terminal_command(id, command, tcp_sender, tree);
            }
            UiEvent::LoginRequest {
                password,
                user_name,
                user_role,
            } => {
                let msg = TcpClientMessage::Login {
                    password,
                    user_name,
                    user_role,
                };
                if let Some(tcp_sender) = tcp_sender {
                    if let Err(e) = tcp_sender.send(msg) {
                        r_log!(Error, "Failed to send login request: {}", e);
                    } else {
                        *connection_state = ConnectionState::Connected {
                            session_state: SessionState::LoginPending,
                        };
                    }
                } else {
                    r_log!(
                        Error,
                        "Failed to send execute command: tcp sender doesn't exist"
                    );
                }
            }
            UiEvent::ReloginRequest { token } => {
                if let Some(tcp_sender) = tcp_sender {
                    if let Err(error) = tcp_sender.send(TcpClientMessage::Relogin {
                        user_id: token,
                        clear_subscriptions: false,
                    }) {
                        r_log!(Error, "Failed to send relogin request: {}", error);
                    } else {
                        *connection_state = ConnectionState::Connected {
                            session_state: SessionState::LoginPending,
                        };
                    }
                } else {
                    r_log!(Error, "Failed to send relogin request: TCP sender doesn't exist");
                }
                r_log!(Info, "Relogin request sent for token: {}", token);
            }
            UiEvent::SetConnectionState { state } => {
                r_log!(Info, "New ConnectionState: {}", state);
                for (_, tab) in tree.iter_all_tabs_mut() {
                    if state == (ConnectionState::Connected {
                            session_state: LoggedIn}) {
                        tab.on_connect();
                    }
                    if let Tab::Terminal(panel) = tab {
                        panel.is_active = state
                            == (ConnectionState::Connected {
                                session_state: LoggedIn,
                            });
                        if state
                            == (ConnectionState::Connected {
                                session_state: LoggedIn,
                            })
                        {
                            panel.add_fragments(vec![TextFragment {
                                text: "[INFO] Logins successful, Terminal ready!".to_string(),
                                color: Color32::GREEN,
                            }]);
                        }
                    }
                }
                *connection_state = state;
            }
            UiEvent::LogoutRequest => {
                let msg = TcpClientMessage::Logout;
                if let Some(tcp_sender) = tcp_sender {
                    if let Err(e) = tcp_sender.send(msg) {
                        r_log!(Error, "Failed to send logout request: {}", e);
                    } else {
                        for (_, tab) in tree.iter_all_tabs_mut() {
                            if let Tab::Terminal(panel) = tab {
                                panel.is_active = false;
                            }
                        }
                    }
                } else {
                    r_log!(
                        Error,
                        "Failed to send logout request: tcp sender doesn't exist"
                    );
                }
            }
            UiEvent::DisconnectRequest => {
                r_log!(Info, "Closing connection requested via UI");
                *tcp_sender = None;
                *connection_state = ConnectionState::Disconnected;
            }
            UiEvent::SubscribeRequest { topic , update_mode } => {
                let msg = TcpClientMessage::Subscribe {
                    topic: topic.clone(),
                    update_mode: update_mode.clone(),
                };
                if let Some(tcp_sender) = tcp_sender {
                    if let Err(e) = tcp_sender.send(msg) {
                        r_log!(Error, "Failed to send subscribe request: {}", e);
                    }
                }
            }
            UiEvent::SaveGuiLayout { path, user_role } => {
                save_gui_layout(path, tree, user_role);
            }
            UiEvent::LoadGuiLayout { path } => {
                load_gui_layout(PathBuf::new().join(path), tree);
                for (_, tab) in tree.iter_all_tabs_mut() {
                    tab.on_open(connection_state.clone());
                }
            }
            UiEvent::ResetGuiLayout => {
                load_gui_layout(
                    crate::APP_CONFIG_DIR.join("window_layouts/default.json"),
                    tree,
                );
            }
            UiEvent::CloseTab { tab } => {
                let tabs = tree
                    .iter_all_tabs_mut()
                    .map(|(_, existing)| &*existing)
                    .chain(
                        canvas_layout
                            .slots
                            .iter()
                            .flatten()
                            .flat_map(|slot| slot.canvas.widgets.iter())
                            .map(|widget| &widget.content),
                    );
                if get_tab_count(&tab, tabs) == 0 {
                    let topic_option: Option<SubscribeTopic> = match tab {
                        Tab::Terminal { .. } => None,
                        Tab::Universe { .. } => Some(SubscribeTopic::DMXConfiguration),
                        Tab::Patch { .. } => None,
                        Tab::ViewBar { .. } => None,
                    };
                    if let Some(topic) = topic_option {
                        send_ui_event(UiEvent::UnsubscribeRequest { topic });
                    }
                }
            }
            UiEvent::UnsubscribeRequest { topic } => {
                let msg = TcpClientMessage::Unsubscribe { topic };
                if let Some(tcp_sender) = tcp_sender {
                    if let Err(e) = tcp_sender.send(msg) {
                        r_log!(Error, "Failed to send unsubscribe message: {}", e);
                    }
                }
            }
            UiEvent::SwitchCanvasSlot(slot) => {
                canvas_layout.switch_to(slot);
            }
            UiEvent::RenameCanvasSlot { slot, name } => {
                canvas_layout.rename_slot(slot, name);
            }
            UiEvent::ClearCanvasSlot(slot) => {
                canvas_layout.clear_slot(slot);
            }
        }
    }
}
