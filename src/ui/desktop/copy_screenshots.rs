//! Capture actual minimum-size layouts using Windows Japanese UI fonts.

use super::{fonts, frame, render};
use crate::ui::view;
use crate::ui::window_frame::WindowFrame;
use eframe::egui::{self, Pos2, Rect, Shape, vec2};
use openut::language::Language;
use openut_core::display::{DeviceRow, Overall, UserState};
use openut_core::state::Connection;
use openut_core::tracker::{HubNumber, Serial, TrackerLabel};

fn preview_directory() -> Option<std::path::PathBuf> {
    std::env::var_os("OPENUT_UI_CAPTURE_DIR")
        .filter(|path| !path.is_empty())
        .map(std::path::PathBuf::from)
}

fn layout_checks_enabled() -> bool {
    matches!(std::env::var("OPENUT_VERIFY_UI_LAYOUT").as_deref(), Ok("1"))
        || preview_directory().is_some()
}

fn assert_visible_text(output: &egui::FullOutput, expected: &str) -> Rect {
    let matches = output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Text(shape) if shape.galley.text().replace('\n', "") == expected => {
                let bounds = Rect::from_min_size(shape.pos, shape.galley.size());
                assert!(
                    clipped.clip_rect.contains_rect(bounds),
                    "clipped {expected}"
                );
                assert!(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0)).contains_rect(bounds));
                Some(bounds)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(matches.len(), 1, "one actual galley for {expected}");
    matches[0]
}

#[test]
fn minimum_rows_capture_approved_copy_without_clipping() {
    if !layout_checks_enabled() {
        return;
    }
    let mut display = view::waiting();
    display.overall = Overall::Waiting;
    display.devices = (0..3)
        .map(|index| DeviceRow {
            label: TrackerLabel {
                hub_number: Some(HubNumber(index + 1)),
                ..Default::default()
            },
            serial: Some(Serial(format!("SYNTHETIC-000{}", index + 1))),
            identify_stalled: false,
            position_estimated: false,
            standby: index == 1,
            tracking_loss_ms: (index == 0).then_some(760_000),
            connection: if index == 1 {
                Connection::Disconnected
            } else {
                Connection::Dongle
            },
            battery: None,
            state: Some(if index == 0 {
                UserState::Waiting
            } else {
                UserState::Ok
            }),
            firmware: Some("synthetic-1.0".to_owned()),
            host: index == 0,
        })
        .collect();
    let view = view::trial_window(Language::Ja, &display, 60);
    let ctx = egui::Context::default();
    ctx.set_fonts(fonts::load().expect("capture requires actual Windows Japanese UI fonts"));
    ctx.set_visuals(render::visuals());
    let mut bar = frame::Frame::new(WindowFrame::Custom);
    let mut capture = Capture::default();
    let mut output = None;
    for tick in 0..3 {
        let mut current = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))),
                time: Some(tick as f64),
                ..Default::default()
            },
            |ui| {
                bar.reserve(ui);
                render::draw(
                    ui,
                    &view,
                    None,
                    None,
                    Some(render::PairingControls {
                        open_available: true,
                        unpair_controls: &[
                            crate::ui::pairing::RowControl::Hidden,
                            crate::ui::pairing::RowControl::Hidden,
                            crate::ui::pairing::RowControl::Hidden,
                        ],
                    }),
                    false,
                    None,
                );
                bar.show(ui, Language::Ja, Overall::Waiting);
            },
        );
        capture.textures(&mut current.textures_delta);
        output = Some(current);
    }
    let output = output.unwrap();
    let loss = assert_visible_text(
        &output,
        "カメラが隠れていないか、周りが暗くないかを確認してください",
    );
    let standby = assert_visible_text(
        &output,
        "トラッカーの電源ボタンを押して、電源を入れてください",
    );
    let status = assert_visible_text(&output, "電源オフ");
    assert!(loss.bottom() < status.top());
    assert!(status.bottom() < standby.top());
    capture.save("copy-rows-1000x600", &ctx, &output, [1000, 600]);
}

fn capture_settings(
    state: &mut view::settings::SettingsState,
) -> (egui::Context, Capture, egui::FullOutput) {
    let version = view::settings::version_text(openut::build_info::current());
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
    let mut notify = openut::config::NotifyConfig::default();
    let mut autostart = false;
    capture_ui(|ui| {
        render::settings(
            ui,
            render::settings::SettingsView {
                language: Language::Ja,
                selected_language: openut::config::UiLanguage::Auto,
                released_languages: openut::language::released(),
                version: &version,
                rows: &[],
                frequency: None,
                voice_guide: None,
            },
            state,
            &mut notify,
            &mut autostart,
        );
    })
}

#[test]
fn minimum_settings_window_fits_the_voice_switch_and_save_error() {
    use openut::text::{common, settings};
    use view::settings::{SettingRow, SettingsState, general_rows};

    if !layout_checks_enabled() {
        return;
    }
    let language = Language::Ja;
    let mut state = SettingsState::default();
    state.release.integrated = true;
    state.save_result(SettingRow::SetupVoiceGuide, false);
    let (_, _, output) = capture_ui(|ui| {
        render::settings(
            ui,
            render::settings::SettingsView {
                language,
                selected_language: openut::config::UiLanguage::Auto,
                released_languages: openut::language::released(),
                version: "0.1.0",
                rows: general_rows(true, true, true),
                frequency: None,
                voice_guide: Some(false),
            },
            &mut state,
            &mut openut::config::NotifyConfig::default(),
            &mut false,
        );
    });
    let label = assert_visible_text(&output, settings::setup_voice_guide(language));
    let error = assert_visible_text(&output, common::save_failed(language));
    let (status_text, toggle) = (
        output.shapes.iter().find_map(|item| match &item.shape {
            Shape::Text(text) if text.galley.text() == settings::off(language) => {
                let bounds = Rect::from_min_size(text.pos, text.galley.size());
                ((bounds.center().y - label.center().y).abs() < 1.0).then(|| {
                    assert!(item.clip_rect.contains_rect(bounds));
                    bounds
                })
            }
            _ => None,
        }),
        output.shapes.iter().find_map(|item| match &item.shape {
            Shape::Rect(rect)
                if rect.rect.size() == vec2(40.0, 20.0)
                    && (rect.rect.center().y - label.center().y).abs() < 1.0 =>
            {
                assert!(item.clip_rect.contains_rect(rect.rect));
                Some(rect.rect)
            }
            _ => None,
        }),
    );
    let status_text = status_text.expect("visible off label at the voice switch");
    let toggle = toggle.expect("visible voice switch");
    assert!(label.right() + 24.0 <= status_text.left());
    assert!((toggle.left() - status_text.right() - 12.0).abs() < 1.0);
    assert!(label.bottom() < error.top());
}

fn capture_ui(mut draw: impl FnMut(&mut egui::Ui)) -> (egui::Context, Capture, egui::FullOutput) {
    let ctx = egui::Context::default();
    ctx.set_fonts(fonts::load().expect("capture requires actual Windows Japanese UI fonts"));
    ctx.set_visuals(render::visuals());
    let mut bar = frame::Frame::new(WindowFrame::Custom);
    let mut capture = Capture::default();
    let mut output = None;
    for tick in 0..3 {
        let mut current = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))),
                time: Some(tick as f64),
                ..Default::default()
            },
            |ui| {
                bar.reserve(ui);
                draw(ui);
                bar.show(ui, Language::Ja, Overall::Waiting);
            },
        );
        capture.textures(&mut current.textures_delta);
        output = Some(current);
    }
    (ctx, capture, output.expect("three complete egui frames"))
}

fn steamvr_buttons(output: &egui::FullOutput) -> Vec<Rect> {
    output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Rect(shape) if shape.rect.size() == vec2(112.0, 34.0) => {
                assert!(clipped.clip_rect.contains_rect(shape.rect));
                Some(shape.rect)
            }
            _ => None,
        })
        .collect()
}

fn assert_text_absent(output: &egui::FullOutput, unwanted: &str) {
    assert!(!output.shapes.iter().any(|clipped| {
        matches!(&clipped.shape, Shape::Text(shape) if shape.galley.text().contains(unwanted))
    }));
}

#[test]
fn settings_capture_driver_states_with_aligned_columns_and_version_number() {
    use crate::ui::release::ReleaseState;
    use openut::steamvr_settings::HubDriverState;
    use view::settings::{SettingsPage, SettingsState};

    if !layout_checks_enabled() {
        return;
    }
    for registered in [true, false] {
        for hub in [HubDriverState::Enabled, HubDriverState::Disabled] {
            let mut state = SettingsState {
                page: SettingsPage::SteamVr,
                release: ReleaseState::new(true, false, Default::default()),
                ..Default::default()
            };
            state.release.driver.startup_pending = false;
            state.release.driver.steamvr_available = true;
            state.release.driver.registered = registered;
            state.release.driver.hub = hub;
            let (ctx, capture, output) = capture_settings(&mut state);
            let registration = assert_visible_text(
                &output,
                if registered {
                    "登録済み"
                } else {
                    "未登録"
                },
            );
            let hub_state = assert_visible_text(
                &output,
                if hub == HubDriverState::Enabled {
                    "有効"
                } else {
                    "無効"
                },
            );
            assert_eq!(registration.left(), hub_state.left());
            let buttons = steamvr_buttons(&output);
            assert_eq!(buttons.len(), 2, "one action per driver row");
            assert_eq!(buttons[0].left(), buttons[1].left());
            assert_eq!(buttons[0].left() - registration.left(), 176.0 + 16.0);
            for (text, bounds) in [
                (
                    if registered {
                        "登録を解除"
                    } else {
                        "登録"
                    },
                    buttons[0],
                ),
                (
                    if hub == HubDriverState::Enabled {
                        "無効にする"
                    } else {
                        "有効にする"
                    },
                    buttons[1],
                ),
            ] {
                let text = assert_visible_text(&output, text);
                assert!(bounds.contains_rect(text), "button text fits within 112×34");
                assert!((bounds.center().x - text.center().x).abs() < 0.1);
            }
            assert_text_absent(&output, "登録し直す");
            assert_text_absent(&output, "VIVE Hubに戻す");
            capture.save(
                &format!(
                    "settings-702-{}-hub-{}-1000x600",
                    if registered {
                        "registered"
                    } else {
                        "unregistered"
                    },
                    if hub == HubDriverState::Enabled {
                        "enabled"
                    } else {
                        "disabled"
                    }
                ),
                &ctx,
                &output,
                [1000, 600],
            );
        }
    }

    let mut state = SettingsState {
        page: SettingsPage::SteamVr,
        release: ReleaseState::new(true, false, Default::default()),
        ..Default::default()
    };
    state.release.driver.startup_pending = false;
    let (ctx, capture, output) = capture_settings(&mut state);
    let unavailable = assert_visible_text(&output, "SteamVRが見つかりません");
    let absent = assert_visible_text(&output, "なし");
    assert_eq!(unavailable.left(), absent.left());
    assert!(steamvr_buttons(&output).is_empty());
    capture.save(
        "settings-702-steamvr-unavailable-1000x600",
        &ctx,
        &output,
        [1000, 600],
    );

    state.change_page(SettingsPage::Version);
    let (ctx, capture, output) = capture_settings(&mut state);
    assert_visible_text(&output, env!("CARGO_PKG_VERSION"));
    for unwanted in ["開発版", "リリース", "コミット"] {
        assert_text_absent(&output, unwanted);
    }
    capture.save("settings-702-version-1000x600", &ctx, &output, [1000, 600]);

    state.change_page(SettingsPage::Report);
    state.release.report.finished(Ok(true));
    let (ctx, capture, output) = capture_settings(&mut state);
    assert_visible_text(&output, "匿名化した報告用のファイルを作成しました");
    for unwanted in ["まだどこにも", "中身を確かめて", "体の動き"] {
        assert_text_absent(&output, unwanted);
    }
    capture.save(
        "settings-702-report-created-1000x600",
        &ctx,
        &output,
        [1000, 600],
    );
}

#[test]
fn hub_question_capture_has_no_initial_focus_and_escape_selects_later() {
    use crate::ui::release::{HubChoice, HubQuestion};

    if !layout_checks_enabled() {
        return;
    }
    let mut state = HubQuestion::default();
    state.queue(true);
    assert!(state.show_when_available(true, false));
    let (ctx, capture, output) = capture_ui(|ui| {
        assert_eq!(
            render::release::hub_question(ui, Language::Ja, &state),
            None
        );
        assert_eq!(ui.memory(|memory| memory.focused()), None);
    });
    assert_eq!(ctx.memory(|memory| memory.focused()), None);
    for text in ["無効にする", "今はしない", "今後は聞かない"] {
        assert_visible_text(&output, text);
    }
    capture.save(
        "settings-702-hub-question-1000x600",
        &ctx,
        &output,
        [1000, 600],
    );
    let mut choice = None;
    let mut escape_output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))),
            time: Some(3.0),
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ui| choice = render::release::hub_question(ui, Language::Ja, &state),
    );
    escape_output.textures_delta.clear();
    assert_eq!(choice, Some(HubChoice::Later));
    assert!(state.choose(choice.unwrap()));
    assert!(!state.visible);
}

// Keep the actual egui font atlas and tessellated output; do not recreate text.
#[derive(Default)]
struct Capture(std::collections::BTreeMap<String, eframe::egui::ColorImage>);

impl Capture {
    fn textures(&mut self, delta: &mut eframe::egui::TexturesDelta) {
        for (id, deltas) in &delta.set {
            for delta in deltas {
                let eframe::egui::ImageData::Color(image) = &delta.image;
                let key = format!("{id:?}");
                if let Some([x, y]) = delta.pos {
                    let target = self
                        .0
                        .get_mut(&key)
                        .expect("a texture patch needs its original");
                    assert!(x + image.size[0] <= target.size[0]);
                    assert!(y + image.size[1] <= target.size[1]);
                    for row in 0..image.size[1] {
                        let from = row * image.size[0];
                        let to = (y + row) * target.size[0] + x;
                        target.pixels[to..to + image.size[0]]
                            .copy_from_slice(&image.pixels[from..from + image.size[0]]);
                    }
                } else {
                    self.0.insert(key, image.as_ref().clone());
                }
            }
        }
        delta.clear();
    }

    fn save(
        &self,
        name: &str,
        ctx: &eframe::egui::Context,
        output: &eframe::egui::FullOutput,
        size: [usize; 2],
    ) {
        use eframe::egui::epaint::Primitive;

        let Some(directory) = preview_directory() else {
            return;
        };
        let meshes: Vec<_> = ctx.tessellate(output.shapes.clone(), output.pixels_per_point)
            .into_iter().map(|clipped| {
                let Primitive::Mesh(mesh) = clipped.primitive else { panic!("unexpected GPU callback in UI capture") };
                let vertices: Vec<_> = mesh.vertices.iter().map(|vertex| {
                    let [r,g,b,a] = vertex.color.to_array();
                    [vertex.pos.x, vertex.pos.y, vertex.uv.x, vertex.uv.y, r as f32,g as f32,b as f32,a as f32]
                }).collect();
                serde_json::json!({"texture":format!("{:?}",mesh.texture_id), "indices":mesh.indices,
                    "vertices":vertices,"clip":[clipped.clip_rect.min.x,clipped.clip_rect.min.y,
                    clipped.clip_rect.max.x,clipped.clip_rect.max.y]})
            }).collect();
        let textures: serde_json::Map<_, _> = self
            .0
            .iter()
            .map(|(id, image)| {
                let rgba: Vec<_> = image
                    .pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_array())
                    .collect();
                (
                    id.clone(),
                    serde_json::json!({"size":image.size,"rgba":rgba}),
                )
            })
            .collect();
        std::fs::create_dir_all(&directory).expect("create UI capture directory");
        std::fs::write(
            directory.join(format!("{name}.json")),
            serde_json::to_vec(&serde_json::json!({
            "width":size[0],"height":size[1],"scale":output.pixels_per_point,
            "textures":textures,"meshes":meshes}))
            .expect("serialize actual egui output"),
        )
        .expect("write UI capture");
    }
}

// The unmodified pre-LG5 loader, with only its own tests omitted. Kept in the
// repository so Windows CI compares both loaders on the same installed fonts.
#[path = "fixtures/lg5_fonts_before.rs"]
mod lg5_old_fonts;

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
struct WindowPayload {
    unique_font_payload_bytes: usize,
    texture_rgba_payload_bytes: usize,
    mesh_payload_bytes: usize,
    mesh_vector_capacity_bytes: usize,
    textures: usize,
    meshes: usize,
}

fn font_payload(definitions: &egui::FontDefinitions) -> usize {
    let mut seen: Vec<&egui::FontData> = Vec::new();
    let mut total = 0;
    for font in definitions.font_data.values() {
        if !seen
            .iter()
            .any(|old| std::sync::Arc::ptr_eq(&old.font, &font.font))
        {
            total += font.bytes().len();
            seen.push(font.as_ref());
        }
    }
    total
}

fn main_display_fixture() -> openut_core::display::DisplayModel {
    let mut display = view::waiting();
    display.overall = Overall::Waiting;
    display.devices = (0..3)
        .map(|index| DeviceRow {
            label: TrackerLabel {
                hub_number: Some(HubNumber(index + 1)),
                ..Default::default()
            },
            serial: Some(Serial(format!("SYNTHETIC-000{}", index + 1))),
            identify_stalled: false,
            position_estimated: false,
            standby: index == 1,
            tracking_loss_ms: (index == 0).then_some(760_000),
            connection: if index == 1 {
                Connection::Disconnected
            } else {
                Connection::Dongle
            },
            battery: None,
            state: Some(if index == 0 {
                UserState::Waiting
            } else {
                UserState::Ok
            }),
            firmware: Some("synthetic-1.0".to_owned()),
            host: index == 0,
        })
        .collect();
    display
}

fn capture_main_language(
    language: Language,
    definitions: egui::FontDefinitions,
) -> (WindowPayload, egui::Context, Capture, egui::FullOutput) {
    use egui::epaint::Primitive;
    let font_bytes = font_payload(&definitions);
    let display = main_display_fixture();
    let window = view::trial_window(language, &display, 60);
    let context = egui::Context::default();
    context.set_fonts(definitions);
    context.set_visuals(render::visuals());
    let mut bar = frame::Frame::new(WindowFrame::Custom);
    let mut capture = Capture::default();
    let mut output = None;
    for tick in 0..3 {
        let mut current = context.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))),
                time: Some(tick as f64),
                ..Default::default()
            },
            |ui| {
                bar.reserve(ui);
                render::draw(
                    ui,
                    &window,
                    None,
                    None,
                    Some(render::PairingControls {
                        open_available: true,
                        unpair_controls: &[
                            crate::ui::pairing::RowControl::Hidden,
                            crate::ui::pairing::RowControl::Hidden,
                            crate::ui::pairing::RowControl::Hidden,
                        ],
                    }),
                    false,
                    None,
                );
                bar.show(ui, language, Overall::Waiting);
            },
        );
        capture.textures(&mut current.textures_delta);
        output = Some(current);
    }
    let output = output.expect("three actual main-window frames");
    let primitives = context.tessellate(output.shapes.clone(), output.pixels_per_point);
    let mut metrics = WindowPayload {
        unique_font_payload_bytes: font_bytes,
        texture_rgba_payload_bytes: capture
            .0
            .values()
            .map(|image| image.pixels.len() * std::mem::size_of::<egui::Color32>())
            .sum(),
        mesh_payload_bytes: 0,
        mesh_vector_capacity_bytes: 0,
        textures: capture.0.len(),
        meshes: 0,
    };
    for primitive in &primitives {
        let Primitive::Mesh(mesh) = &primitive.primitive else {
            panic!("unexpected GPU callback in main-window evidence");
        };
        metrics.meshes += 1;
        metrics.mesh_payload_bytes += mesh.vertices.len()
            * std::mem::size_of::<egui::epaint::Vertex>()
            + mesh.indices.len() * std::mem::size_of::<u32>();
        metrics.mesh_vector_capacity_bytes += mesh.vertices.capacity()
            * std::mem::size_of::<egui::epaint::Vertex>()
            + mesh.indices.capacity() * std::mem::size_of::<u32>();
    }
    (metrics, context, capture, output)
}

fn assert_same_japanese_fonts(old: &egui::FontDefinitions, new: &egui::FontDefinitions) {
    assert_eq!(old.families, new.families, "Japanese font family order");
    assert_eq!(
        old.font_data.keys().collect::<Vec<_>>(),
        new.font_data.keys().collect::<Vec<_>>()
    );
    for (name, before) in &old.font_data {
        let after = &new.font_data[name];
        assert_eq!(before.index, after.index, "Japanese face index: {name}");
        assert_eq!(
            before.tweak, after.tweak,
            "Japanese face scale/position: {name}"
        );
        // Do not dump complete font files into a failing CI log.
        assert!(
            before.bytes() == after.bytes(),
            "Japanese font payload: {name}"
        );
    }
}

fn capture_languages() -> Vec<Language> {
    match std::env::var("OPENUT_UI_CAPTURE_LANGUAGE") {
        Ok(tag) if tag != "all" => vec![
            Language::ALL
                .into_iter()
                .find(|language| language.tag() == tag)
                .expect("OPENUT_UI_CAPTURE_LANGUAGE must be a known language or all"),
        ],
        _ => Language::ALL.to_vec(),
    }
}

#[test]
fn lg5_windows_main_window_memory_matches_the_old_japanese_loader() {
    let old_fonts =
        lg5_old_fonts::load().expect("baseline requires actual Windows Japanese UI fonts");
    let (new_fonts, _) =
        fonts::load_with_selection(Language::Ja).expect("Japanese candidate must remain usable");
    assert_same_japanese_fonts(&old_fonts, &new_fonts);
    let (before, before_context, before_pixels, before_output) =
        capture_main_language(Language::Ja, old_fonts);
    let (after, after_context, after_pixels, after_output) =
        capture_main_language(Language::Ja, new_fonts);
    assert_eq!(before, after, "same-runner Japanese main-window buffers");
    assert_eq!(
        before_pixels.0.keys().collect::<Vec<_>>(),
        after_pixels.0.keys().collect::<Vec<_>>()
    );
    for (key, old) in &before_pixels.0 {
        let new = &after_pixels.0[key];
        assert_eq!(old.size, new.size);
        assert!(
            old.pixels == new.pixels,
            "same-runner Japanese atlas pixels: {key}"
        );
    }
    let before_meshes =
        before_context.tessellate(before_output.shapes.clone(), before_output.pixels_per_point);
    let after_meshes =
        after_context.tessellate(after_output.shapes.clone(), after_output.pixels_per_point);
    assert_eq!(
        before_meshes.len(),
        after_meshes.len(),
        "Japanese primitive count"
    );
    for (old, new) in before_meshes.iter().zip(&after_meshes) {
        assert_eq!(old.clip_rect, new.clip_rect, "Japanese mesh clip rectangle");
        let (egui::epaint::Primitive::Mesh(old), egui::epaint::Primitive::Mesh(new)) =
            (&old.primitive, &new.primitive)
        else {
            panic!("unexpected GPU callback in Japanese mesh comparison");
        };
        assert_eq!(old.texture_id, new.texture_id, "Japanese mesh texture");
        assert!(old.indices == new.indices, "Japanese mesh indices changed");
        assert!(
            old.vertices == new.vertices,
            "Japanese mesh vertices changed"
        );
    }
    let mut rows = Vec::new();
    for language in capture_languages() {
        let (authored, total) = openut::text::translation_counts(language);
        let fallback = openut::text::fallback_count(language);
        let candidates: Vec<_> = openut::fonts::candidates(language).iter().map(|candidate| serde_json::json!({
            "regular":candidate.regular,"bold":candidate.bold,"family":candidate.desktop_family,
        })).collect();
        match fonts::load_with_selection(language) {
            Ok((definitions, selected)) => {
                let (payload, context, capture, output) =
                    capture_main_language(language, definitions);
                capture.save(
                    &format!("lg5-main-{}-1000x600", language.tag()),
                    &context,
                    &output,
                    [1000, 600],
                );
                println!(
                    "LG5 main-window language={} authored={}/{} fallback={} font_payload={} texture_rgba_payload={} mesh_payload={} ascii_only={}",
                    language.tag(),
                    authored,
                    total,
                    fallback,
                    payload.unique_font_payload_bytes,
                    payload.texture_rgba_payload_bytes,
                    payload.mesh_payload_bytes,
                    openut::text::font_characters(language).is_ascii()
                );
                rows.push(serde_json::json!({"language":language.tag(),"status":"measured","authored":authored,"total":total,"fallback_items":fallback,"ascii_only_glyph_check":openut::text::font_characters(language).is_ascii(),"selected":selected,"buffers":payload}));
            }
            Err(_) if language != Language::Ja => {
                println!(
                    "LG5 main-window language={} skipped: language-specific font candidate unavailable; authored={}/{}",
                    language.tag(),
                    authored,
                    total
                );
                rows.push(serde_json::json!({"language":language.tag(),"status":"unavailable","authored":authored,"total":total,"fallback_items":fallback,"candidates":candidates,"buffers":null}));
            }
            Err(_) => panic!("Japanese font candidate must remain usable"),
        }
    }
    if let Some(directory) = std::env::var_os("OPENUT_FONT_EVIDENCE_DIR")
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
    {
        std::fs::create_dir_all(&directory).expect("font evidence directory");
        let evidence = serde_json::json!({"schema":1,"size":[1000,600],"scale":1,"japanese_same_runner_exact":true,"japanese_before":before,"japanese_after":after,"languages":rows,"scope":"Logical unique font blobs, actual rendered texture RGBA payload and tessellated mesh payload/capacity; excludes process RSS, allocator overhead and other UI caches. Unpublished previews retain existing text fallback; ASCII-only glyph checks do not establish CJK coverage."});
        std::fs::write(
            directory.join("lg5-main-window-memory.json"),
            serde_json::to_vec_pretty(&evidence).expect("serialize bounded font evidence"),
        )
        .expect("write font evidence");
    }
}
