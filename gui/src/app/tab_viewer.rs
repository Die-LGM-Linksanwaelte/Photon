use crate::panels::Tab;
use egui::{Id, WidgetText};
use egui_dock::TabViewer;

pub struct MyTabViewer;

impl TabViewer for MyTabViewer {
    type Tab = Tab;

    /// Returns the header title for the given tab.
    fn title(&mut self, tab: &mut Self::Tab) -> WidgetText {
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
