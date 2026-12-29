//! The Logitech K120. A plain keyboard, with nothing to set in it: it is
//! only shown, on the home and on a page like those of the other keyboards.

pub mod photo;

use crate::configurator::layout::{self, Part};
use crate::configurator::photo_view::PhotoView;
use crate::ui_kit as kit;
use device::{Connection, Snapshot};
use eframe::egui;
use i18n::tr;
use photo::PROFILE;

pub fn page_ui(ui: &mut egui::Ui, snapshot: Option<&Snapshot>) {
    layout::device_bar(ui, tr("Tastiera", "Keyboard"), &PROFILE, snapshot);
    let aspect = PROFILE.photo.crop_aspect();
    layout::split(ui, "k120", aspect, 1.0, |ui, part| match part {
        Part::Photo => {
            if let Some(area) = layout::photo_area(ui) {
                PhotoView::new("k120").show(ui, &PROFILE, area, |_, _, _| {});
            }
        }
        Part::Panel => panel(ui),
    });
}

fn panel(ui: &mut egui::Ui) {
    kit::header(ui, PROFILE.name, &[]);
    kit::section(ui, tr("Periferica", "Device"), |ui| {
        let link = Connection::UsbCable.to_string();
        kit::row(ui, tr("Collegamento", "Connection"), link);
        kit::row(ui, tr("Tasti", "Keys"), "105");
    });
    kit::section(ui, "", |ui| {
        kit::note(
            ui,
            tr(
                "Questa tastiera non ha funzioni da configurare.",
                "This keyboard has no functions to configure.",
            ),
        );
    });
}
