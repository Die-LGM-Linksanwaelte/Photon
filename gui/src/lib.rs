//! Core library implementing application state, docking panels, and network communication.

use crate::controller::{send_ui_event, UiEvent};
use crate::network::udp_client::MAX_CHANNEL;
use crate::panels::Tab;
use crate::windows::layout_manager::LayoutManagerWindow;
use common::fixture::FixtureType;
use common::networking::messages::{TcpClientMessage, TcpServerMessage, UserRole};
use egui_dock::DockState;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{LazyLock, RwLock};
use virtual_keyboard::VirtualKeyboard;

pub mod app;
pub mod canvas;
pub mod configuration;
pub mod controller;
pub mod icons;
pub mod network;
pub mod panels;
pub mod platform;
pub mod virtual_keyboard;
pub mod windows;

pub static UI_EVENT_SENDER: LazyLock<RwLock<Option<Sender<UiEvent>>>> =
    LazyLock::new(|| RwLock::new(None));

pub static APP_CONFIG_DIR: LazyLock<PathBuf> = LazyLock::new(|| {
    let mut path = platform::ANDROID_CONFIG_DIR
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

#[derive(Clone, PartialEq)]
pub enum GuiMode {
    Classic,
    Canvas,
}

pub struct Gui {
    pub tree: DockState<Tab>,
    pub show_session_settings: bool,
    pub show_connection_settings: bool,
    pub show_about: bool,
    pub layout_manager: LayoutManagerWindow,
    pub show_layout_browser: bool,
    pub server_address: String,
    pub username: String,
    pub next_tab_id: u32,
    pub dmx_receiver: Receiver<(u8, [u8; MAX_CHANNEL])>,
    pub tcp_listen_receiver: Option<Receiver<TcpServerMessage>>,
    pub ui_event_sender: Sender<UiEvent>,
    pub ui_event_receiver: Receiver<UiEvent>,
    pub tcp_write_sender: Option<Sender<TcpClientMessage>>,
    pub connection_state: network::connection_state::ConnectionState,
    pub gui_config: configuration::GuiConfig,
    pub role: UserRole,
    pub password: String,
    pub draft_username: String,
    pub draft_role: UserRole,
    pub window_layout: PathBuf,
    pub device_configuration: Option<Vec<FixtureType>>,
    pub gui_mode: GuiMode,
    pub canvas_layout: canvas::CanvasLayout,
    pub virtual_keyboard: VirtualKeyboard,
}
