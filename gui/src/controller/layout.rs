use crate::configuration::GuiLayout;
use crate::panels;
use crate::panels::{Tab, TabSaveData};
use common::logging::LogLevel::{Error, UserSuccess, Warning};
use common::networking::messages::UserRole;
use common::r_log;
use egui_dock::DockState;
use std::fs::OpenOptions;
use std::path::PathBuf;

pub(crate) fn save_gui_layout(path_buf: PathBuf, tree: &mut DockState<Tab>, user_role: UserRole) {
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

    let saved_layout = tree.map_tabs(|tab| match tab {
        Tab::Universe(universe_panel) => TabSaveData::Universe {
            selected_universe: universe_panel.selected_universe,
        },
        Tab::Terminal(_) => TabSaveData::Terminal,
        Tab::Patch(_) => TabSaveData::Patch,
        Tab::ViewBar(panel) => TabSaveData::ViewBar {
            slot_count: panel.slots.len(),
        },
    });

    let gui_layout = GuiLayout {
        role: user_role,
        description: String::new(),
        window_layout: saved_layout,
    };

    if let Err(e) = serde_json::to_writer_pretty(file, &gui_layout) {
        r_log!(Error, "Failed to serialize GUI config: {}", e);
    }
}

pub(crate) fn load_gui_layout(path_buf: PathBuf, tree: &mut DockState<Tab>) {
    let file = match std::fs::File::open(&path_buf) {
        Ok(file) => file,
        Err(e) => {
            r_log!(Warning, "Could not open layout file {:?}: {}", path_buf, e);
            return;
        }
    };

    let gui_config: GuiLayout = match serde_json::from_reader(file) {
        Ok(config) => config,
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
            Tab::Terminal(panel) => {
                panel.tab_id = id;
                id += 1;
            }
            Tab::Patch(panel) => {
                panel.tab_id = id;
                id += 1;
            }
            Tab::Universe(panel) => {
                panel.tab_id = id;
                id += 1;
            }
            Tab::ViewBar(panel) => {
                panel.tab_id = id;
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
