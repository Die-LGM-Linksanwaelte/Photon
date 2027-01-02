use super::events::{log_level_to_color32, send_ui_event, UiEvent};
use super::layout::{load_gui_layout, save_gui_layout};
use crate::canvas::CanvasLayout;
use crate::network::connection_state::{ConnectionState, SessionState};
use crate::panels::terminal::TextFragment;
use crate::panels::Tab;
use common::logging::LogLevel::{Error, Info, SuccessEvent};
use common::networking::messages::TcpClientMessage;
use common::networking::subscription_objects::SubscribeTopic;
use common::{r_debug_log, r_log};
use eframe::egui::Color32;
use egui_dock::DockState;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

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
                    r_log!(
                        Error,
                        "Failed to send relogin request: TCP sender doesn't exist"
                    );
                }
                r_log!(Info, "Relogin request sent for token: {}", token);
            }
            UiEvent::SetConnectionState { state } => {
                r_log!(Info, "New ConnectionState: {}", state);
                for (_, tab) in tree.iter_all_tabs_mut() {
                    if state
                        == (ConnectionState::Connected {
                            session_state: SessionState::LoggedIn,
                        })
                    {
                        tab.on_connect();
                    }
                    if let Tab::Terminal(panel) = tab {
                        panel.is_active = state
                            == (ConnectionState::Connected {
                                session_state: SessionState::LoggedIn,
                            });
                        if state
                            == (ConnectionState::Connected {
                                session_state: SessionState::LoggedIn,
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
            UiEvent::SubscribeRequest { topic, update_mode } => {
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
                        Tab::Terminal(_) => None,
                        Tab::Universe(_) => Some(SubscribeTopic::DMXConfiguration),
                        Tab::Patch(_) => None,
                        Tab::ViewBar(_) => None,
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

pub fn get_tab_count<'a>(tab: &Tab, tabs: impl Iterator<Item = &'a Tab>) -> u32 {
    tabs.filter(|candidate| tab.is_same_type(candidate)).count() as u32
}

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
                }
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
