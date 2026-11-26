//! Window › Slice Studio: the export slices of the document, as in the Export Persona of Affinity
//! Photo. A slice is made from layers or layer folders (it then follows them) or by hand, has
//! exact bounds, a file format, quality, scale and a file-name template with `{filename}`-style
//! variables, and is written by Export All or after every save of the document.
//!
//! The rows come from `sliceStudio.list` (computed file names and problems included); every
//! edit runs as a `sliceStudio.*` engine command, so the panel keeps no state of its own besides
//! the selected slice (`UiState::slice_studio_selected`).

use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::Text;
use craft::ui::pickers::Select;
use craft::ui::runtime::env::Label;
use craft::ui::sections::Section;
use craft::ui::text::{NumberField, TextField};
use photocraft_doc::slice_studio::{StudioFormat, TOKENS};
use serde_json::{Value, json};

use crate::PhotocraftApp;
use crate::theme::Tokens;

fn label(text: &str) -> Label {
    Label::from(text.to_string())
}

/// The slice the panel acts on: the selected one if it still exists, else the first.
fn target(rows: &[Value], selected: Option<u32>) -> Option<u32> {
    let id = |r: &Value| r["id"].as_u64().map(|v| v as u32);
    selected.filter(|s| rows.iter().any(|r| id(r) == Some(*s))).or_else(|| rows.first().and_then(id))
}

/// The panel menu has no rows.
pub(crate) fn panel_rows(_app: &PhotocraftApp) -> Vec<craft::ui::menu::PanelRow> {
    Vec::new()
}

/// The panel has no menu commands to run.
pub(crate) fn run_fired(_app: &mut PhotocraftApp, _ctx: &egui::Context, _command: &craft::ui::runtime::commands::CommandRef) -> bool {
    false
}

/// One bounds field (X, Y, W, H) of the selected slice: the new value when the field was edited.
fn bounds_field(ui: &mut egui::Ui, caption: &str, value: i64, min: f64) -> Option<i64> {
    let edited = NumberField::new(label(caption), Bind::given(Some(value as f64))).range(min..=1_000_000.0).commit_decimals(0).show(ui);
    let landed = edited.events.committed().copied().flatten()?;
    let landed = landed.round() as i64;
    (landed != value).then_some(landed)
}

fn format_entries() -> Vec<Entry<String>> {
    StudioFormat::ALL
        .iter()
        .map(|f| {
            let name = match f {
                StudioFormat::Png => "PNG",
                StudioFormat::Jpeg => "JPEG",
                StudioFormat::Webp => "WebP",
                StudioFormat::Gif => "GIF",
            };
            Entry::new(f.id().to_string(), label(name))
        })
        .collect()
}

/// The Slice Studio panel body.
pub fn panel(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let tokens = Tokens::get(&ctx);
    let Some(st) = app.session.active() else {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(tl!("No document")).color(tokens.text_faint));
        return;
    };
    // The layers the From Layers button slices: the selection, else the active layer.
    let layers: Vec<u64> =
        if st.selected_layers.is_empty() { st.active_layer.into_iter().map(|l| l.0).collect() } else { st.selected_layers.iter().map(|l| l.0).collect() };
    let Ok(listed) = photocraft_engine::studio_cmds::list(&app.session) else { return };
    let rows: Vec<Value> = listed["slices"].as_array().cloned().unwrap_or_default();
    let folder = listed["folder"].as_str().unwrap_or_default().to_string();
    let on_save = listed["exportOnSave"].as_bool().unwrap_or(false);
    let dir_note = match (listed["dir"].as_str(), listed["dirError"].as_str()) {
        (Some(dir), _) => dir.to_string(),
        (None, Some(why)) => why.to_string(),
        _ => String::new(),
    };
    let selected = target(&rows, app.ui.slice_studio_selected);
    app.ui.slice_studio_selected = selected;
    let mut run: Vec<(&'static str, Value)> = Vec::new();
    let mut pick: Option<u32> = None;

    ui.horizontal_wrapped(|ui| {
        if Button::new(label(tl!("From Layers"))).enabled(!layers.is_empty()).show(ui).clicked() {
            run.push(("sliceStudio.add", json!({ "layers": layers })));
        }
        if Button::new(label(tl!("New Slice"))).show(ui).clicked() {
            run.push(("sliceStudio.add", json!({})));
        }
        if Button::new(label(tl!("Delete"))).enabled(selected.is_some()).show(ui).clicked()
            && let Some(id) = selected
        {
            run.push(("sliceStudio.delete", json!({ "slice": id })));
        }
        if Button::new(label(tl!("Export All"))).enabled(!rows.is_empty()).show(ui).clicked() {
            run.push(("sliceStudio.export", json!({})));
        }
    });

    Section::new(tl!("Export")).show(ui, |ui, _| {
        if let Some(f) = TextField::new(label(tl!("Folder")), Bind::given(folder.clone())).placeholder(label(tl!("<document>-slices"))).show(ui).value() {
            run.push(("sliceStudio.settings", json!({ "folder": f })));
        }
        if let Some(on) = Checkbox::new(Bind::given(on_save)).label(label(tl!("Export slices when the document is saved"))).show(ui).value().copied() {
            run.push(("sliceStudio.settings", json!({ "exportOnSave": on })));
        }
        if !dir_note.is_empty() {
            ui.label(egui::RichText::new(dir_note.clone()).small().color(tokens.text_faint));
        }
    });

    Section::new(tl!("Slices")).show(ui, |ui, _| {
        if rows.is_empty() {
            ui.label(egui::RichText::new(tl!("No slices. Select layers or folders and choose From Layers.")).color(tokens.text_faint));
        }
        for r in &rows {
            let Some(id) = r["id"].as_u64().map(|v| v as u32) else { continue };
            ui.push_id(id, |ui| {
                ui.horizontal(|ui| {
                    let enabled = r["enabled"].as_bool().unwrap_or(true);
                    if let Some(on) = Checkbox::new(Bind::given(enabled)).label(label("")).show(ui).value().copied() {
                        run.push(("sliceStudio.set", json!({ "slice": id, "enabled": on })));
                    }
                    let name = r["name"].as_str().unwrap_or("");
                    let size = match (r["width"].as_u64(), r["height"].as_u64()) {
                        (Some(w), Some(h)) => format!("{w}×{h}"),
                        _ => String::new(),
                    };
                    let text = if r["error"].is_null() { format!("{name}  {size}") } else { format!("{name}  ⚠") };
                    if ui.selectable_label(selected == Some(id), text).clicked() {
                        pick = Some(id);
                    }
                });
            });
        }
    });

    if let Some(r) = rows.iter().find(|r| r["id"].as_u64().map(|v| v as u32) == selected) {
        let id = selected.unwrap_or_default();
        Section::new(tl!("Slice")).show(ui, |ui, _| {
            if let Some(n) = TextField::new(label(tl!("Name")), Bind::given(r["name"].as_str().unwrap_or("").to_string())).show(ui).value() {
                run.push(("sliceStudio.set", json!({ "slice": id, "name": n })));
            }
            let follows = r["source"] == "layer";
            let layer_name = r["layerName"].as_str();
            let source = match (follows, layer_name) {
                (true, Some(n)) => crate::i18n::fmt(tl!("Follows {layer}"), &[("layer", n)]),
                (false, Some(n)) => crate::i18n::fmt(tl!("Fixed bounds (layer {layer})"), &[("layer", n)]),
                _ => tl!("Fixed bounds").to_string(),
            };
            ui.label(egui::RichText::new(source).small().color(tokens.text_faint));
            if layer_name.is_some()
                && let Some(on) = Checkbox::new(Bind::given(follows)).label(label(tl!("Follow the layer's bounds"))).show(ui).value().copied()
            {
                run.push(("sliceStudio.set", json!({ "slice": id, "follow": on })));
            }
            let rect = r["rect"].as_array().map(|a| a.iter().map(|v| v.as_i64().unwrap_or(0)).collect::<Vec<_>>()).unwrap_or_default();
            if let [x, y, w, h] = rect[..] {
                ui.horizontal(|ui| {
                    if let Some(v) = bounds_field(ui, tl!("X"), x, -1_000_000.0) {
                        run.push(("sliceStudio.set", json!({ "slice": id, "x": v })));
                    }
                    if let Some(v) = bounds_field(ui, tl!("Y"), y, -1_000_000.0) {
                        run.push(("sliceStudio.set", json!({ "slice": id, "y": v })));
                    }
                });
                ui.horizontal(|ui| {
                    if let Some(v) = bounds_field(ui, tl!("W"), w, 1.0) {
                        run.push(("sliceStudio.set", json!({ "slice": id, "width": v })));
                    }
                    if let Some(v) = bounds_field(ui, tl!("H"), h, 1.0) {
                        run.push(("sliceStudio.set", json!({ "slice": id, "height": v })));
                    }
                });
            }
            let pad: Vec<i64> = r["padding"].as_array().map(|a| a.iter().map(|v| v.as_i64().unwrap_or(0)).collect()).unwrap_or_default();
            if follows && let [t, l, b, rr] = pad[..] {
                // One padding for all four sides while they agree; the command takes four.
                if t == l
                    && l == b
                    && b == rr
                    && let Some(v) = bounds_field(ui, tl!("Padding"), t, -100_000.0)
                {
                    run.push(("sliceStudio.set", json!({ "slice": id, "padding": v })));
                }
            }
            if layer_name.is_some()
                && let Some(on) = Checkbox::new(Bind::given(r["isolate"].as_bool().unwrap_or(false)))
                    .label(label(tl!("Only this layer (transparent background)")))
                    .show(ui)
                    .value()
                    .copied()
            {
                run.push(("sliceStudio.set", json!({ "slice": id, "isolate": on })));
            }
        });
        Section::new(tl!("Format")).show(ui, |ui, _| {
            let entries = format_entries();
            let current = r["format"].as_str().unwrap_or("png").to_string();
            if let Some(f) = Select::new(label(tl!("Format")), Bind::given(current.clone()), &entries).show(ui).value() {
                run.push(("sliceStudio.set", json!({ "slice": id, "format": f })));
            }
            if StudioFormat::from_id(&current).is_some_and(StudioFormat::has_quality) {
                let q = r["quality"].as_f64().unwrap_or(90.0);
                if let Some(Some(v)) =
                    NumberField::new(label(tl!("Quality")), Bind::given(Some(q))).range(1.0..=100.0).commit_decimals(0).show(ui).events.committed().copied()
                {
                    run.push(("sliceStudio.set", json!({ "slice": id, "quality": v.round() })));
                }
            }
            let scale = r["scale"].as_f64().unwrap_or(1.0);
            if let Some(Some(v)) =
                NumberField::new(label(tl!("Scale")), Bind::given(Some(scale))).range(0.01..=16.0).unit("×").show(ui).events.committed().copied()
            {
                run.push(("sliceStudio.set", json!({ "slice": id, "scale": v })));
            }
        });
        Section::new(tl!("File Name")).show(ui, |ui, _| {
            let template = r["template"].as_str().unwrap_or("").to_string();
            if let Some(t) = TextField::new(label(tl!("Name")), Bind::given(template)).mono().show(ui).value() {
                run.push(("sliceStudio.set", json!({ "slice": id, "template": t })));
            }
            let preview = match (r["file"].as_str(), r["error"].as_str()) {
                (Some(file), None) => file.to_string(),
                (_, Some(why)) => format!("⚠ {why}"),
                _ => String::new(),
            };
            ui.label(egui::RichText::new(preview).color(if r["error"].is_null() { tokens.text } else { tokens.text_faint }));
            let vars = TOKENS.map(|t| format!("{{{t}}}")).join("  ");
            Text::new(label(&vars)).show(ui);
        });
    }

    if let Some(id) = pick {
        app.ui.slice_studio_selected = Some(id);
    }
    for (id, params) in run {
        if let Err(e) = app.run(id, params) {
            app.ui.status = e;
            app.ui.status_error = true;
        }
    }
}
