//! Central controller module for GUI events and network data.

mod dmx_events;
mod events;
mod layout;
mod tcp_events;
mod ui_events;

pub(crate) use dmx_events::handle_dmx_data;
pub use events::{log_level_to_color32, send_ui_event, UiEvent};
pub(crate) use tcp_events::handle_incoming_network_data;
pub use ui_events::get_tab_count;
pub(crate) use ui_events::handle_events;

use crate::GuiMode;

/// Allows comparisons such as `&GuiMode == GuiMode::Classic`.
impl PartialEq<GuiMode> for &GuiMode {
    fn eq(&self, other: &GuiMode) -> bool {
        match (self, other) {
            (GuiMode::Classic, GuiMode::Classic) => true,
            (GuiMode::Canvas, GuiMode::Canvas) => true,
            _ => false,
        }
    }
}
