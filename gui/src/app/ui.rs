use crate::app::MyTabViewer;
use crate::controller::UiEvent;
use crate::network::connection_state::ConnectionState::Connected;
use crate::network::connection_state::{ConnectionState, SessionState};
use crate::panels::Tab;
use crate::virtual_keyboard::{register_keyboard_profile, KeyboardProfile};
use crate::{icons, panels, send_ui_event, Gui, GuiMode};
use common::logging::LogLevel::Error;
use common::networking::messages::UserRole;
use common::networking::subscription_objects::SubscribeTopic::DMXConfiguration;
use common::networking::subscription_objects::UpdateMode;
use common::{networking, r_log};
use eframe::egui;
use eframe::emath::Align;
use egui::{vec2, Align2, Id, Layout, Order};
use egui_dock::DockArea;

impl Gui {
    pub fn draw_top_bar(&mut self, ctx: &egui::Context) {
        let previous_theme = self.gui_config.theme;
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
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
                                self.canvas_layout
                                    .current_canvas_mut()
                                    .place_widget_auto(tab, 6, 4);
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
                                self.canvas_layout
                                    .current_canvas_mut()
                                    .place_widget_auto(tab, 6, 4);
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
                                self.canvas_layout
                                    .current_canvas_mut()
                                    .place_widget_auto(tab, 6, 4);
                            }
                        }
                        ui.close_menu();
                    }

                    if self.gui_mode == GuiMode::Canvas {
                        if ui.button("Views (ViewBar)").clicked() {
                            let new_tab_id = self.next_tab_id;
                            self.next_tab_id += 1;
                            let tab =
                                Tab::ViewBar(panels::view_bar::ViewBarPanel::new(new_tab_id, 10));
                            self.canvas_layout
                                .current_canvas_mut()
                                .place_widget_auto(tab, 1, 10);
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
                        if ui
                            .radio(self.gui_mode == GuiMode::Classic, "Classic (Tabs & Dock)")
                            .clicked()
                        {
                            self.gui_mode = GuiMode::Classic;
                            ui.close_menu();
                        }
                        if ui
                            .radio(self.gui_mode == GuiMode::Canvas, "Canvas Mode")
                            .clicked()
                        {
                            self.gui_mode = GuiMode::Canvas;
                            ui.close_menu();
                        }
                    });

                    ui.separator();

                    if ui
                        .button(format!(
                            "{} Save window layout",
                            icons::regular::FLOPPY_DISK
                        ))
                        .clicked()
                    {
                        send_ui_event(UiEvent::SaveGuiLayout {
                            path: self.window_layout.clone(),
                            user_role: self.role.clone(),
                        });
                        ui.close_menu();
                    }
                    if ui
                        .button(format!(
                            "{} Save window layout as...",
                            icons::regular::FILE_ARROW_DOWN
                        ))
                        .clicked()
                    {
                        self.layout_manager.open_save_as();
                        ui.close_menu();
                    }
                    if ui
                        .button(format!(
                            "{} Load window layout",
                            icons::regular::FILE_ARROW_UP
                        ))
                        .clicked()
                    {
                        self.layout_manager.open_load();
                        ui.close_menu();
                    }
                    if ui
                        .button(format!(
                            "{} Reset window layout",
                            icons::regular::ARROW_COUNTER_CLOCKWISE
                        ))
                        .clicked()
                    {
                        send_ui_event(UiEvent::ResetGuiLayout);
                        ui.close_menu();
                    }
                });

                ui.menu_button("Theme", |ui| {
                    if ui
                        .selectable_value(&mut self.gui_config.theme, eframe::Theme::Dark, "Dark")
                        .clicked()
                    {
                        ui.close_menu();
                    }
                    if ui
                        .selectable_value(&mut self.gui_config.theme, eframe::Theme::Light, "Light")
                        .clicked()
                    {
                        ui.close_menu();
                    }
                });

                ui.menu_button("Help", |ui| {
                    if ui
                        .button(format!(
                            "{} Get Started",
                            icons::regular::ARTICLE
                        ))
                        .clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(
                            "https://photon-wiki.lgm-linksanwaelte.de/",
                        ));
                        ui.close_menu();
                    }
                    if ui
                        .button(format!(
                            "{} About",
                            icons::regular::QUESTION_MARK
                        ))
                        .clicked() {
                        self.show_about = true;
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

    /// Renders application, license, and third-party attribution information.
    pub fn draw_about(&mut self, ctx: &egui::Context) {
        let mut is_about_open = self.show_about;
        let mut request_close = false;

        if is_about_open {
            egui::Window::new("About Photon")
                .open(&mut is_about_open)
                .collapsible(false)
                .resizable([false, false])
                .pivot(Align2::CENTER_CENTER)
                .show(ctx, |ui| {
                    ui.heading("Photon");
                    ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                    ui.add_space(8.0);

                    ui.label("Lighting control with a graphical interface, kernel, and Art-Net output.");
                    ui.hyperlink_to(
                        "Project repository",
                        "https://github.com/Die-LGM-Linksanwaelte/Photon",
                    );
                    ui.hyperlink_to(
                        "PHOTON Wiki",
                        "https://photon-wiki.lgm-linksanwaelte.de/",
                    );
                    ui.hyperlink_to(
                        "Rust documentation",
                        "https://photon-doku.lgm-linksanwaelte.de/",
                    );

                    ui.separator();
                    ui.heading("License");
                    ui.label("Photon is licensed under the GNU General Public License v3.0.");
                    ui.hyperlink_to(
                        "GNU GPL v3",
                        "https://github.com/Die-LGM-Linksanwaelte/Photon/blob/main/LICENSE",
                    );

                    ui.separator();
                    ui.heading("Third-party notices");

                    ui.label("The GUI uses egui-phosphor and the Phosphor icon set.");
                    ui.horizontal(|ui| {
                        ui.hyperlink_to(
                            "egui-phosphor",
                            "https://github.com/amPerl/egui-phosphor",
                        );
                        ui.label("-");
                        ui.hyperlink_to(
                            "Phosphor Icons",
                            "https://phosphoricons.com/",
                        );
                        ui.label("(MIT OR Apache-2.0 / MIT)");
                    });

                    ui.add_space(8.0);
                    ui.label("GDTF fixture data and GDTF Share API integration:");
                    ui.hyperlink_to(
                        "GDTF Share API documentation",
                        "https://gdtf-share.com/help/developers/gdtf_share_dev/gdtf_share_api_1/index.html",
                    );

                    ui.add_space(4.0);
                    let gdtf_image = img_crate::load_from_memory(include_bytes!(
                        "../../assets/gdtf-logo.png"
                    ))
                    .expect("GDTF logo konnte nicht geladen werden")
                    .into_rgba8();
                    let gdtf_size = [gdtf_image.width() as usize, gdtf_image.height() as usize];
                    let gdtf_texture = ctx.load_texture(
                        "gdtf-logo",
                        egui::ColorImage::from_rgba_unmultiplied(gdtf_size, &gdtf_image),
                        egui::TextureOptions::LINEAR,
                    );
                    ui.add(egui::Image::new(&gdtf_texture).fit_to_exact_size(vec2(180.0, 180.0)));
                    ui.label(
                        egui::RichText::new("Powered by GDTF")
                            .strong(),
                    );

                    ui.add_space(8.0);
                    if ui.button("Close").clicked() {
                        request_close = true;
                    }
                });
        }

        if request_close {
            is_about_open = false;
        }
        self.show_about = is_about_open;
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
        if self
            .canvas_layout
            .current_canvas_mut()
            .pending_placement
            .is_none()
        {
            return;
        }

        let logged_in = self.connection_state
            == Connected {
                session_state: SessionState::LoggedIn,
            };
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
                        chosen = Some(Tab::Terminal(panels::terminal::TerminalPanel::new(
                            id, logged_in,
                        )));
                    }
                    if ui.button("Universe").clicked() {
                        let _ = self.ui_event_sender.send(UiEvent::SubscribeRequest {
                            topic: DMXConfiguration,
                            update_mode: UpdateMode::OnChange,
                        });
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
                        let slot_count = if let Some(region) =
                            &self.canvas_layout.current_canvas_mut().pending_placement
                        {
                            (region.col_span * region.row_span)
                                .saturating_sub(1)
                                .max(10)
                        } else {
                            10
                        };
                        chosen = Some(Tab::ViewBar(panels::view_bar::ViewBarPanel::new(
                            id, slot_count,
                        )));
                    }
                    ui.add_space(10.0);
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

        if let Some(tab) = chosen {
            if let Some(region) = self
                .canvas_layout
                .current_canvas_mut()
                .pending_placement
                .take()
            {
                self.canvas_layout
                    .current_canvas_mut()
                    .place_widget(tab, region);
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
                    format!(
                        "{} {} | {}",
                        icons::regular::USER,
                        self.username,
                        self.role.to_string()
                    )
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

                        if ui
                            .button(format!("{} Connection Settings", icons::regular::LINK))
                            .clicked()
                        {
                            self.show_connection_settings = true;
                            ui.memory_mut(|mem| mem.close_popup());
                        }

                        if ui
                            .add_enabled(
                                matches!(self.connection_state, Connected { .. }),
                                egui::Button::new(format!(
                                    "{} Session Settings",
                                    icons::regular::GEAR
                                )),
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
                                egui::Button::new(format!(
                                    "{} Disconnect",
                                    icons::regular::LINK_BREAK
                                )),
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
                            if ui
                                .small_button(format!(
                                    "{} Keyboard schließen",
                                    icons::regular::KEYBOARD
                                ))
                                .clicked()
                            {
                                self.virtual_keyboard.close();
                            }
                        } else if ui
                            .small_button(format!("{} Keyboard", icons::regular::KEYBOARD))
                            .clicked()
                        {
                            self.virtual_keyboard.open(ctx.memory(|mem| mem.focused()));
                        }
                    });
                });
            });
        });
    }
}
