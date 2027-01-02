use super::events::{log_level_to_color32, send_ui_event, UiEvent};
use crate::canvas::CanvasLayout;
use crate::configuration::GuiConfig;
use crate::network::connection_state::ConnectionState;
use crate::network::connection_state::SessionState::{LoggedIn, LoggedOut, LoginFailed};
use crate::panels::terminal::TextFragment;
use crate::panels::Tab;
use crate::GuiMode;
use common::logging::LogLevel::{UserError, UserSuccess};
use common::networking::messages::{SessionID, TcpServerMessage};
use common::networking::subscription_objects::TopicPayload;
use common::r_log;
use egui_dock::DockState;
use std::sync::mpsc::Receiver;

pub(crate) fn handle_incoming_network_data(
    tcp_receiver: &mut Option<Receiver<TcpServerMessage>>,
    gui_config: &mut GuiConfig,
    tree: &mut DockState<Tab>,
    canvas_layout: &mut CanvasLayout,
    ui_mode: &GuiMode,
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
                        if let Some(slot) = canvas_layout
                            .slots
                            .get_mut(current_slot)
                            .and_then(Option::as_mut)
                        {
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
                    TopicPayload::Gdtfs(_) => {}
                    TopicPayload::Fixtures(_) => {}
                    TopicPayload::Programmer(_) => {}
                    TopicPayload::DMXConfiguration(dmx_config) => {
                        if ui_mode == GuiMode::Classic {
                            for (_, tab) in tree.iter_all_tabs_mut() {
                                if let Tab::Universe(panel) = tab {
                                    panel.device_configuration = Some(dmx_config.clone());
                                }
                            }
                        } else {
                            let current_slot = canvas_layout.current_slot;
                            if let Some(slot) = canvas_layout
                                .slots
                                .get_mut(current_slot)
                                .and_then(Option::as_mut)
                            {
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
                TcpServerMessage::ImplicitCommandOutput { .. } => {}
                TcpServerMessage::ImportFinished { .. } => {}
                TcpServerMessage::FetchResult { .. } => {}
                TcpServerMessage::ValuesTaken { .. } => {}
                TcpServerMessage::EditGranted { .. } => {}
                TcpServerMessage::EditDenied { .. } => {}
                TcpServerMessage::DropEditAck(_) => {}
            }
        }
    }
}

fn save_session_token(gui_config: &mut GuiConfig, token: Option<SessionID>) {
    gui_config.session.token = token;
    gui_config.save(&crate::APP_CONFIG_DIR.join("gui_config.json"));
}
