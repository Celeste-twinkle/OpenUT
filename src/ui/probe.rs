use eframe::egui::{self, FontFamily, RichText};

use super::desktop::{fonts, shell};

const PREVIEW_SAMPLE: &str = "待機中：トラッカーの接続を確認しています";

const TITLE: &str = "OpenUT ウィンドウの試作";

pub(super) fn run() -> Result<(), String> {
    shell::run(
        TITLE,
        egui::ViewportBuilder::default().with_inner_size([500.0, 210.0]),
        |ui, openings| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.heading(TITLE);
                ui.label(format!("ウィンドウを表示した回数：{openings}"));
                ui.separator();
                ui.label("通常");
                ui.label(RichText::new(PREVIEW_SAMPLE).family(FontFamily::Proportional));
                ui.label("太字");
                ui.label(RichText::new(PREVIEW_SAMPLE).family(fonts::bold_family()));
            });
        },
        None,
    )
    .map_err(|failure| failure.message(openut::language::Language::Ja).into_owned())
}
