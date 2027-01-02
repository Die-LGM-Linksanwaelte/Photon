use crate::network::connection_state::ConnectionState;
use crate::panels::Tab;
use common::logging::LogLevel;
use common::logging::LogLevel::{Error, Info, SuccessEvent, UserError, UserSuccess, Warning};
use common::networking::messages::{SessionID, UserRole};
use common::networking::subscription_objects::{SubscribeTopic, UpdateMode};
use eframe::egui::Color32;
use std::fmt;
use std::fmt::{Display, Formatter};
use std::path::PathBuf;

/// Enum describing global GUI events dispatched across the application.
pub enum UiEvent {
    SetConnectionState {
        state: ConnectionState,
    },
    /// Saves the GUI layout to a JSON file.
    SaveGuiLayout {
        path: PathBuf,
        user_role: UserRole,
    },
    LoadGuiLayout {
        path: PathBuf,
    },
    ResetGuiLayout,
    SendTerminalCommand {
        id: u32,
        command: String,
    },
    LoginRequest {
        password: String,
        user_name: String,
        user_role: UserRole,
    },
    ReloginRequest {
        token: SessionID,
    },
    LogoutRequest,
    DisconnectRequest,
    SubscribeRequest {
        topic: SubscribeTopic,
        update_mode: UpdateMode,
    },
    UnsubscribeRequest {
        topic: SubscribeTopic,
    },
    CloseTab {
        tab: Tab,
    },
    SwitchCanvasSlot(usize),
    RenameCanvasSlot {
        slot: usize,
        name: String,
    },
    ClearCanvasSlot(usize),
}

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
            UiEvent::SubscribeRequest { topic, update_mode } => {
                write!(
                    f,
                    "SubscribeRequest, topic: {}, update_mode: {}",
                    topic, update_mode
                )
            }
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
            UiEvent::RenameCanvasSlot { slot, name } => {
                write!(f, "RenameCanvasSlot: {} -> {}", slot, name)
            }
            UiEvent::ClearCanvasSlot(slot) => write!(f, "ClearCanvasSlot: {}", slot),
        }
    }
}

pub fn send_ui_event(event: UiEvent) {
    if let Ok(guard) = crate::UI_EVENT_SENDER.read() {
        if let Some(sender) = guard.as_ref() {
            let _ = sender.send(event);
        }
    }
}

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
