use crate::canvas::CanvasLayout;
use crate::controller;
use crate::controller::{send_ui_event, UiEvent};
use crate::network::connection_state::ConnectionState::Connected;
use crate::network::connection_state::{ConnectionState, SessionState};
use crate::network::tcp_client::TcpClient;
use crate::network::udp_client;
use crate::panels::Tab;
use crate::platform::parse_args;
use crate::virtual_keyboard::VirtualKeyboard;
use crate::windows::layout_manager::LayoutManagerWindow;
use crate::{configuration, icons, panels, Gui, GuiMode, APP_CONFIG_DIR, UI_EVENT_SENDER};
use common::logging::LogLevel::{Error, Info};
use common::networking::messages::TcpClientMessage;
use common::r_log;
use egui_dock::DockState;
use std::net::ToSocketAddrs;
use std::sync::mpsc;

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
            show_about: false,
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

    pub(crate) fn save_gui_config(&self) {
        self.gui_config
            .save(&APP_CONFIG_DIR.join("gui_config.json"));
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
            ctx.input_mut(|input| {
                crate::platform::android_keyboard::add_android_keyboard_text_events(&mut input.events)
            });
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
            &self.gui_mode,
        );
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
        self.draw_about(ctx);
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
