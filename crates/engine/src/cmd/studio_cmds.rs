//! Slice Studio: export slices like the Export Persona's Slice Studio in Affinity Photo
//! (`sliceStudio.*`).
//!
//! A studio slice (`photocraft_doc::slice_studio`) is an export region of its own: it may overlap
//! other slices, follows a layer or layer folder (re-fitted after every command by [`refresh`],
//! without a history step of its own) or has bounds set by hand, and carries its own format,
//! quality, scale and file-name template (`{filename}`, `{slice}`, `{layer}`, `{index}`, `{width}`,
//! `{height}`, `{x}`, `{y}`, `{scale}`, `{ext}`, `{date}`). `sliceStudio.export` writes the
//! enabled slices, and [`on_saved`] does the same after a save when the document asks for it.
//!
//! The export code is `web_cmds::studio_export`.

use std::sync::Arc;

use photocraft_doc::slice_studio::{self, MAX_STUDIO_SLICES, StudioFormat, StudioSlice, StudioSource};
use photocraft_doc::{Document, LayerId};
use photocraft_geom::Rect;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, int_i32, u32_id};
use crate::slice_cmds::layer_bounds;
use crate::web_cmds;
use crate::{EngineError, Result, Session};

fn bad(cmd: &str, msg: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: cmd.into(), msg: msg.into() }
}

// ---------- predicates ----------

fn has_doc(s: &Session) -> std::result::Result<(), String> {
    s.active().map(|_| ()).ok_or_else(|| "no document open".into())
}

fn has_slices(s: &Session) -> std::result::Result<(), String> {
    has_doc(s)?;
    if s.active().is_some_and(|d| !d.doc.slices.studio.is_empty()) { Ok(()) } else { Err("the document has no studio slices".into()) }
}

// ---------- geometry ----------

/// The bounds a slice that follows its layer has now: the layer's bounds with effects plus the
/// slice's padding. `None` when the layer is gone or has nothing on the canvas.
fn fitted(doc: &Document, sl: &StudioSlice) -> Option<Rect> {
    let b = layer_bounds(doc.layer(sl.layer?)?);
    if b.is_empty() {
        return None;
    }
    let [t, l, bo, r] = sl.padding;
    let fit = Rect::new(b.x0.saturating_sub(l), b.y0.saturating_sub(t), b.x1.saturating_add(r), b.y1.saturating_add(bo));
    (!fit.is_empty()).then_some(fit)
}

/// Re-fits the studio slices that follow a layer to it. A slice whose layer was deleted keeps its
/// bounds and becomes a fixed one; one whose layer is empty keeps its last bounds. Not a history
/// step: the change is implied by the edit that moved the layer.
pub(crate) fn refresh(s: &mut Session) {
    let Some(st) = s.active_mut() else { return };
    if !st.doc.slices.studio.list.iter().any(|sl| sl.source == StudioSource::Layer) {
        return;
    }
    let doc = &st.doc;
    let mut changes: Vec<(u32, Option<Rect>)> = Vec::new();
    for sl in doc.slices.studio.list.iter().filter(|sl| sl.source == StudioSource::Layer) {
        match sl.layer.map(|l| doc.layer(l).is_some()) {
            Some(true) => {
                if let Some(r) = fitted(doc, sl).filter(|r| *r != sl.rect) {
                    changes.push((sl.id, Some(r)));
                }
            }
            _ => changes.push((sl.id, None)),
        }
    }
    if changes.is_empty() {
        return;
    }
    let doc = Arc::make_mut(&mut st.doc);
    for (id, r) in changes {
        if let Some(sl) = doc.slices.studio.get_mut(id) {
            match r {
                Some(r) => sl.rect = r,
                None => {
                    sl.source = StudioSource::Manual;
                    sl.layer = None;
                    sl.isolate = false;
                }
            }
        }
    }
}

fn rect_json(r: Rect) -> Value {
    json!([r.x0, r.y0, r.width(), r.height()])
}

/// A rectangle from `rect: [x,y,w,h]` or any of `x`, `y`, `width`, `height` (the rest from
/// `current`). `Ok(None)` when none is given.
fn rect_param(p: &Value, current: Rect, cmd: &str) -> Result<Option<Rect>> {
    if let Some(a) = p.get("rect") {
        let v: Vec<i64> = a
            .as_array()
            .filter(|a| a.len() == 4)
            .map(|a| a.iter().filter_map(|n| n.as_f64().filter(|f| f.is_finite()).map(|f| f.round() as i64)).collect())
            .unwrap_or_default();
        if v.len() != 4 {
            return Err(bad(cmd, "`rect` is [x, y, width, height]"));
        }
        return rect_from(v[0], v[1], v[2], v[3], cmd).map(Some);
    }
    let (x, y, w, h) = (int_i32(cmd, p, "x")?, int_i32(cmd, p, "y")?, int_i32(cmd, p, "width")?, int_i32(cmd, p, "height")?);
    if x.is_none() && y.is_none() && w.is_none() && h.is_none() {
        return Ok(None);
    }
    rect_from(
        i64::from(x.unwrap_or(current.x0)),
        i64::from(y.unwrap_or(current.y0)),
        w.map_or(i64::from(current.width()), i64::from),
        h.map_or(i64::from(current.height()), i64::from),
        cmd,
    )
    .map(Some)
}

fn rect_from(x: i64, y: i64, w: i64, h: i64, cmd: &str) -> Result<Rect> {
    let limit = i64::from(i32::MAX / 2);
    if w <= 0 || h <= 0 {
        return Err(bad(cmd, "a slice needs a positive width and height"));
    }
    if [x, y, w, h].iter().any(|v| v.abs() > limit) {
        return Err(bad(cmd, "the bounds are out of range"));
    }
    Ok(Rect::new(x as i32, y as i32, (x + w) as i32, (y + h) as i32))
}

// ---------- params ----------

/// The document's name for the `{filename}` token: the file's name without extension, else the
/// document's.
pub fn export_filename(path: Option<&str>, doc: &Document) -> String {
    match path {
        Some(p) => crate::file_cmds::stem(p),
        None => doc.name.rsplit_once('.').map_or(doc.name.as_str(), |(a, _)| a).to_string(),
    }
}

fn layer_value(s: &Session, v: &Value) -> Result<LayerId> {
    crate::commands::explicit_layer(s, &json!({ "layer": v }))?.ok_or_else(|| bad("sliceStudio", "no such layer"))
}

fn check_template(t: &str, cmd: &str) -> Result<()> {
    slice_studio::expand_template(
        t,
        &slice_studio::TemplateVars { filename: "a".into(), slice: "a".into(), layer: "a".into(), index: 1, width: 1, height: 1, ..Default::default() },
    )
    .map(|_| ())
    .map_err(|e| bad(cmd, e))
}

/// The settings fields present in `p` applied to `sl` (everything but the bounds and the layer).
fn apply_fields(sl: &mut StudioSlice, p: &Value, cmd: &str) -> Result<()> {
    let text = |k: &str| p.get(k).and_then(Value::as_str);
    if let Some(v) = text("name") {
        sl.name = v.to_string();
    }
    if let Some(b) = p.get("enabled").and_then(Value::as_bool) {
        sl.enabled = b;
    }
    if let Some(b) = p.get("isolate").and_then(Value::as_bool) {
        sl.isolate = b;
    }
    if let Some(v) = text("format") {
        sl.format = StudioFormat::from_id(v).ok_or_else(|| bad(cmd, format!("unknown format `{v}` (png|jpeg|webp|gif)")))?;
    }
    if let Some(q) = p.get("quality").and_then(Value::as_f64) {
        if !(1.0..=100.0).contains(&q) {
            return Err(bad(cmd, "`quality` is 1..100"));
        }
        sl.quality = q.round() as u8;
    }
    if let Some(v) = p.get("scale").and_then(Value::as_f64) {
        if !(0.01..=16.0).contains(&v) {
            return Err(bad(cmd, "`scale` is 0.01..16"));
        }
        sl.scale = v;
    }
    if let Some(v) = text("template") {
        check_template(v, cmd)?;
        sl.template = v.to_string();
    }
    if let Some(a) = p.get("padding") {
        let pad: Vec<i64> = match a {
            Value::Number(n) => n.as_f64().map(|f| vec![f.round() as i64; 4]).unwrap_or_default(),
            Value::Array(a) if a.len() == 4 => a.iter().filter_map(Value::as_f64).map(|f| f.round() as i64).collect(),
            _ => Vec::new(),
        };
        if pad.len() != 4 || pad.iter().any(|v| v.abs() > 100_000) {
            return Err(bad(cmd, "`padding` is a number or [top, left, bottom, right], each within ±100000"));
        }
        sl.padding = [pad[0] as i32, pad[1] as i32, pad[2] as i32, pad[3] as i32];
    }
    Ok(())
}

// ---------- commands ----------

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "sliceStudio.add";
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let canvas = d.doc.bounds();
    let mut layers: Vec<LayerId> = Vec::new();
    if let Some(a) = p.get("layers") {
        let a = a.as_array().ok_or_else(|| bad(cmd, "`layers` is a list of layer ids or names"))?;
        for v in a {
            layers.push(layer_value(s, v)?);
        }
    } else if let Some(v) = p.get("layer") {
        layers.push(layer_value(s, v)?);
    }
    let manual = rect_param(p, canvas, cmd)?;
    if manual.is_some() && !layers.is_empty() && layers.len() > 1 {
        return Err(bad(cmd, "`rect` and several `layers` can't be combined"));
    }
    if layers.is_empty() && manual.is_none() && p.get("follow").is_some() {
        return Err(bad(cmd, "`follow` needs a `layer`"));
    }
    let follow = p.get("follow").and_then(Value::as_bool).unwrap_or(manual.is_none());
    // Check the shared fields once, on a scratch slice, so a bad value changes nothing.
    let mut template = StudioSlice::default();
    apply_fields(&mut template, p, cmd)?;
    if template.isolate && layers.is_empty() {
        return Err(bad(cmd, "`isolate` needs a `layer`"));
    }
    let mut skipped: Vec<String> = Vec::new();
    let added = s.edit("New Export Slice", |doc, _| {
        let mut added: Vec<u32> = Vec::new();
        let mut make = |doc: &mut Document, layer: Option<LayerId>| -> Result<()> {
            if doc.slices.studio.list.len() >= MAX_STUDIO_SLICES {
                return Err(bad(cmd, format!("a document holds at most {MAX_STUDIO_SLICES} export slices")));
            }
            let id = doc.slices.studio.next_id().ok_or_else(|| EngineError::Other("slice id space exhausted".into()))?;
            let mut sl = StudioSlice { id, layer, ..template.clone() };
            let layer_name = layer.and_then(|l| doc.layer(l)).map(|l| l.name.clone());
            if p.get("name").and_then(Value::as_str).is_none() {
                sl.name = layer_name.unwrap_or_else(|| format!("Slice {id}"));
            }
            match (layer, manual) {
                (_, Some(r)) => {
                    sl.rect = r;
                    sl.source = StudioSource::Manual;
                }
                (Some(l), None) if follow => {
                    sl.source = StudioSource::Layer;
                    match fitted(doc, &sl) {
                        Some(r) => sl.rect = r,
                        None => {
                            let name = doc.layer(l).map(|l| l.name.clone()).unwrap_or_default();
                            skipped.push(name);
                            return Ok(());
                        }
                    }
                }
                (Some(l), None) => {
                    let b = doc.layer(l).map(layer_bounds).unwrap_or(Rect::EMPTY);
                    if b.is_empty() {
                        skipped.push(doc.layer(l).map(|l| l.name.clone()).unwrap_or_default());
                        return Ok(());
                    }
                    sl.rect = b;
                }
                (None, None) => sl.rect = canvas,
            }
            doc.slices.studio.list.push(sl);
            added.push(id);
            Ok(())
        };
        if layers.is_empty() {
            make(doc, None)?;
        } else {
            for l in &layers {
                make(doc, Some(*l))?;
            }
        }
        if added.is_empty() {
            return Err(bad(cmd, "the layers are empty, so there is nothing to slice"));
        }
        Ok(added)
    })?;
    Ok(json!({"slices": added, "slice": added.first(), "skipped": skipped}))
}

fn ids_param(s: &Session, p: &Value, cmd: &str) -> Result<Vec<u32>> {
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let ids: Vec<u32> = match p.get("slices").and_then(Value::as_array) {
        Some(a) => a.iter().map(|v| u32_id(cmd, "slices", v)).collect::<Result<_>>()?,
        None => vec![u32_id(cmd, "slice", p.get("slice").ok_or_else(|| bad(cmd, "give a `slice` id or a list of `slices`"))?)?],
    };
    if let Some(missing) = ids.iter().find(|id| d.doc.slices.studio.get(**id).is_none()) {
        return Err(bad(cmd, format!("no studio slice with id {missing}")));
    }
    Ok(ids)
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "sliceStudio.set";
    let ids = ids_param(s, p, cmd)?;
    let layer = match p.get("layer") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(v) => Some(Some(layer_value(s, v)?)),
    };
    // Validate before anything is committed.
    apply_fields(&mut StudioSlice::default(), p, cmd)?;
    let bounds_given = ["rect", "x", "y", "width", "height"].iter().any(|k| p.get(k).is_some());
    if bounds_given && ids.len() > 1 && p.get("rect").is_some() {
        return Err(bad(cmd, "`rect` sets one slice; for several, give `x`, `y`, `width` or `height`"));
    }
    s.edit("Export Slice Options", |doc, _| {
        for id in &ids {
            let mut sl = doc.slices.studio.get(*id).cloned().ok_or_else(|| bad(cmd, "slice vanished"))?;
            apply_fields(&mut sl, p, cmd)?;
            match layer {
                Some(Some(l)) => sl.layer = Some(l),
                Some(None) => {
                    sl.layer = None;
                    sl.source = StudioSource::Manual;
                    sl.isolate = false;
                }
                None => {}
            }
            let follow = p.get("follow").and_then(Value::as_bool);
            if follow == Some(true) && sl.layer.is_none() {
                return Err(bad(cmd, "a slice can only follow a layer it has: give a `layer`"));
            }
            if let Some(r) = rect_param(p, sl.rect, cmd)? {
                // Setting the bounds by hand ends the following, unless asked for in the same call.
                sl.rect = r;
                sl.source = StudioSource::Manual;
            }
            match follow {
                Some(true) => sl.source = StudioSource::Layer,
                Some(false) => sl.source = StudioSource::Manual,
                None => {}
            }
            if sl.source == StudioSource::Layer {
                sl.rect = fitted(doc, &sl).ok_or_else(|| bad(cmd, "the layer is empty or gone, so the slice has no bounds to follow"))?;
            }
            if sl.isolate && sl.layer.is_none() {
                return Err(bad(cmd, "Isolate needs a slice that has a layer or folder"));
            }
            if let Some(slot) = doc.slices.studio.get_mut(*id) {
                *slot = sl;
            }
        }
        Ok(())
    })?;
    Ok(json!({"slices": ids}))
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    let ids = ids_param(s, p, "sliceStudio.delete")?;
    s.edit("Delete Export Slice", |doc, _| {
        doc.slices.studio.list.retain(|sl| !ids.contains(&sl.id));
        Ok(())
    })?;
    Ok(json!({"deleted": ids}))
}

/// Moves a slice to position `to` (0-based) in the list, which numbers `{index}`.
fn reorder(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "sliceStudio.move";
    let id = u32_id(cmd, "slice", p.get("slice").ok_or_else(|| bad(cmd, "give a `slice` id"))?)?;
    let to = p.get("to").and_then(Value::as_u64).ok_or_else(|| bad(cmd, "`to` is the new 0-based position"))? as usize;
    s.edit("Move Export Slice", |doc, _| {
        let list = &mut doc.slices.studio.list;
        let from = list.iter().position(|sl| sl.id == id).ok_or_else(|| bad(cmd, format!("no studio slice with id {id}")))?;
        let sl = list.remove(from);
        list.insert(to.min(list.len()), sl);
        Ok(())
    })?;
    Ok(json!({"slice": id}))
}

fn settings(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "sliceStudio.settings";
    let folder = p.get("folder").map(|v| v.as_str().ok_or_else(|| bad(cmd, "`folder` is a path"))).transpose()?;
    let on_save = p.get("exportOnSave").map(|v| v.as_bool().ok_or_else(|| bad(cmd, "`exportOnSave` is true or false"))).transpose()?;
    if folder.is_some() || on_save.is_some() {
        s.edit("Export Slice Settings", |doc, _| {
            if let Some(f) = folder {
                doc.slices.studio.folder = f.trim().to_string();
            }
            if let Some(b) = on_save {
                doc.slices.studio.export_on_save = b;
            }
            Ok(())
        })?;
    }
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let st = &d.doc.slices.studio;
    Ok(json!({"folder": st.folder, "exportOnSave": st.export_on_save, "dir": web_cmds::export_dir(&st.folder, d.path.as_deref()).ok()}))
}

fn slice_json(doc: &Document, filename: &str, date: &str, index: usize, sl: &StudioSlice) -> Value {
    let piece = web_cmds::piece(doc.bounds(), sl.rect, sl.scale);
    let (file, error) = match &piece {
        Ok(_) => match web_cmds::file_name(doc, filename, sl, index, date) {
            Ok(f) => (Some(f), None),
            Err(e) => (None, Some(e)),
        },
        Err(e) => (None, Some(e.clone())),
    };
    let error = error.or_else(|| (sl.isolate && sl.layer.is_none()).then(|| "Isolate needs a slice that has a layer or folder".to_string()));
    json!({
        "id": sl.id,
        "index": index,
        "name": sl.name,
        "source": sl.source.id(),
        "layer": sl.layer.map(|l| l.0),
        "layerName": sl.layer.and_then(|l| doc.layer(l)).map(|l| l.name.clone()),
        "rect": rect_json(sl.rect),
        "padding": sl.padding,
        "enabled": sl.enabled,
        "format": sl.format.id(),
        "quality": sl.quality,
        "scale": sl.scale,
        "template": sl.template,
        "isolate": sl.isolate,
        "file": file,
        "width": piece.as_ref().ok().map(|p| p.width),
        "height": piece.as_ref().ok().map(|p| p.height),
        "error": error,
    })
}

/// The studio slices of the active document as `sliceStudio.list` reports them.
pub fn list(s: &Session) -> Result<Value> {
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let doc = &d.doc;
    let filename = export_filename(d.path.as_deref(), doc);
    let date = web_cmds::today();
    let st = &doc.slices.studio;
    let slices: Vec<Value> = st.list.iter().enumerate().map(|(i, sl)| slice_json(doc, &filename, &date, i + 1, sl)).collect();
    let dir = web_cmds::export_dir(&st.folder, d.path.as_deref());
    Ok(json!({
        "folder": st.folder,
        "exportOnSave": st.export_on_save,
        "dir": dir.as_ref().ok(),
        "dirError": dir.as_ref().err().map(ToString::to_string),
        "slices": slices,
    }))
}

fn export(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "sliceStudio.export";
    if cfg!(target_arch = "wasm32") {
        return Err(bad(cmd, "exporting slices writes files, which the web build can't do"));
    }
    if let Some(authorize) = s.authorize {
        authorize(cmd, p)?;
    }
    let only = match p.get("slices") {
        Some(_) => Some(ids_param(s, p, cmd)?),
        None => None,
    };
    // Floating pixels are committed first, so the export shows what is on the canvas.
    crate::float_cmds::before_command(s, cmd)?;
    let d = s.active().ok_or(EngineError::NoDocument)?;
    if d.doc.slices.studio.is_empty() {
        return Err(bad(cmd, "the document has no studio slices"));
    }
    let folder = match p.get("folder") {
        Some(v) => v.as_str().ok_or_else(|| bad(cmd, "`folder` is a path"))?.to_string(),
        None => d.doc.slices.studio.folder.clone(),
    };
    let dir = web_cmds::export_dir(&folder, d.path.as_deref())?;
    let filename = export_filename(d.path.as_deref(), &d.doc);
    let (files, errors) = web_cmds::export_studio(&d.doc, &filename, &dir, only.as_deref());
    if files.is_empty() && errors.is_empty() {
        return Err(bad(cmd, "no slice is enabled for export"));
    }
    Ok(json!({"dir": dir, "files": files, "errors": errors}))
}

/// After a save of document `index`: exports its enabled slices when it asks for that. `None`
/// when it doesn't, or has no file yet to put the slices beside (a relative folder needs one).
/// The result is `export`'s: `{dir, files, errors}`.
pub fn on_saved(s: &Session, index: usize) -> Option<Value> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    let d = s.documents().get(index)?;
    let st = &d.doc.slices.studio;
    if !st.export_on_save || !st.list.iter().any(|sl| sl.enabled) {
        return None;
    }
    let filename = export_filename(d.path.as_deref(), &d.doc);
    match web_cmds::export_dir(&st.folder, d.path.as_deref()) {
        Ok(dir) => {
            let (files, errors) = web_cmds::export_studio(&d.doc, &filename, &dir, None);
            Some(json!({"dir": dir, "files": files, "errors": errors}))
        }
        Err(e) => Some(json!({"dir": "", "files": [], "errors": [{"name": "", "error": e.to_string()}]})),
    }
}

pub fn specs() -> Vec<CommandSpec> {
    macro_rules! spec {
        ($id:expr, $label:expr, $params:expr, $enabled:expr, $journal:expr, $run:expr) => {
            CommandSpec { id: $id, label: $label, menu: &[], shortcut: None, params: $params, enabled: $enabled, journal: $journal, run: $run }
        };
    }
    vec![
        spec!(
            "sliceStudio.add",
            "New Export Slice",
            r##"{"layers":[id|name…]? | "layer":id|name? (a slice per layer or folder, following it) | "rect":[x,y,w,h] | "x","y","width","height" (fixed bounds; with no layer or rect: the whole canvas),"follow":bool? (default true for a layer), plus the fields of sliceStudio.set} → {slices:[id…], slice, skipped:[layer name…]}"##,
            has_doc,
            true,
            add
        ),
        spec!(
            "sliceStudio.set",
            "Export Slice Options",
            r##"{"slice":id | "slices":[id…],"rect":[x,y,w,h]? | "x","y","width","height"? (sets the bounds; the slice stops following its layer),"layer":id|name|null? (the layer or folder it follows or isolates),"follow":bool? (follow the layer's bounds, plus padding), "name"?,"enabled"?,"format"?,"quality"?,"scale"?,"template"?,"isolate"?,"padding"?} → {slices}"##,
            has_slices,
            true,
            set
        ),
        spec!("sliceStudio.delete", "Delete Export Slice", r##"{"slice":id | "slices":[id…]} → {deleted}"##, has_slices, true, delete),
        spec!("sliceStudio.move", "Move Export Slice", r##"{"slice":id,"to":0-based position (numbers {index})} → {slice}"##, has_slices, true, reorder),
        spec!(
            "sliceStudio.settings",
            "Export Slice Settings",
            r##"{"folder":path? (absolute, or below the document's folder; empty: <document>-slices),"exportOnSave":bool?} → {folder, exportOnSave, dir}"##,
            has_doc,
            true,
            settings
        ),
        CommandSpec {
            id: "sliceStudio.list",
            label: "List Export Slices",
            menu: &[],
            shortcut: None,
            params: "{} → {folder, exportOnSave, dir, dirError, slices:[{id,index,name,source:manual|layer,layer,layerName,rect:[x,y,w,h],padding,enabled,format,quality,scale,template,isolate,file,width,height,error}]}",
            enabled: has_doc,
            journal: false,
            run: |s, _| list(s),
        },
        spec!(
            "sliceStudio.export",
            "Export Slices",
            r##"{"slices":[id…]? (these, enabled or not; default: every enabled slice),"folder":path? (this once)} → {dir, files:[{slice,file,bytes,width,height}], errors:[{slice,name,error}]}"##,
            has_slices,
            true,
            export
        ),
    ]
}

#[cfg(test)]
#[path = "studio_cmds/tests.rs"]
mod tests;
