//! Slice Studio export: writes each studio slice (see `photocraft_doc::slice_studio`) as an
//! image file of its own format, quality, scale and file name.
//!
//! A slice is the document's composite inside its bounds, or, with `isolate`, only the followed
//! layer or folder drawn on a transparent canvas. It is cut at the canvas edge. The region is
//! cropped first and scaled afterwards, so a small slice at 4× never renders the whole canvas at
//! 4×. Files are written below the export folder through the same symlink-safe path check as
//! generated image assets.

use std::collections::HashSet;

use photocraft_doc::slice_studio::{self, StudioSlice, TemplateVars};
use photocraft_doc::{Document, Layer, LayerContent, LayerId};
use photocraft_raster::{Surface, from_rgba};

use super::assets::asset_output_path;
use super::optimizer::{optimize, web_document};
use super::settings::WebSettings;
use super::{EngineError, Rect, Result, Value, join, json, other, portable_device_name, stem, write_file};

/// The most pixels a slice's source region and its output may each have (2^26).
pub const MAX_SLICE_PIXELS: u64 = 1 << 26;

/// What a slice writes: the part of the canvas it covers and the size of the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    /// The slice's bounds cut at the canvas edge.
    pub src: Rect,
    pub width: u32,
    pub height: u32,
}

/// The part of `canvas` that `rect` covers and the size it is written at, or why nothing is.
pub fn piece(canvas: Rect, rect: Rect, scale: f64) -> std::result::Result<Piece, String> {
    let src = rect.intersect(&canvas);
    if src.is_empty() {
        return Err(if rect.is_empty() { "the slice has no area".into() } else { "the slice is outside the canvas".into() });
    }
    if !(0.01..=16.0).contains(&scale) || !scale.is_finite() {
        return Err("the scale must be between 0.01 and 16".into());
    }
    let dim = |n: u32| (f64::from(n) * scale).round().max(1.0);
    let (w, h) = (dim(src.width()), dim(src.height()));
    if u64::from(src.width()) * u64::from(src.height()) > MAX_SLICE_PIXELS || w * h > MAX_SLICE_PIXELS as f64 {
        return Err("the slice is too large to export (limit 64 megapixels, scaled or not)".into());
    }
    Ok(Piece { src, width: w as u32, height: h as u32 })
}

/// The settings a slice's format, quality and (always on) transparency make.
pub fn slice_settings(s: &StudioSlice) -> Result<WebSettings> {
    let format = match s.format {
        slice_studio::StudioFormat::Png => "png24",
        slice_studio::StudioFormat::Jpeg => "jpeg",
        slice_studio::StudioFormat::Webp => "webp",
        slice_studio::StudioFormat::Gif => "gif",
    };
    let mut st = WebSettings::from_params(&json!({"format": format, "quality": s.quality.clamp(1, 100), "metadata": "none"}), "sliceStudio.export")?;
    st.convert_to_srgb = true;
    Ok(st)
}

/// The template values of slice number `index` (1-based) of `doc`, written `width`×`height`.
pub fn template_vars(doc: &Document, filename: &str, s: &StudioSlice, index: usize, p: &Piece, date: &str) -> TemplateVars {
    TemplateVars {
        filename: filename.to_string(),
        slice: s.name.clone(),
        layer: s.layer.and_then(|id| doc.layer(id)).map(|l| l.name.clone()).unwrap_or_default(),
        index: u32::try_from(index).unwrap_or(u32::MAX),
        width: p.width,
        height: p.height,
        x: p.src.x0,
        y: p.src.y0,
        scale: slice_studio::scale_text(s.scale),
        ext: s.format.ext().to_string(),
        date: date.to_string(),
    }
}

/// The file name (with extension) slice number `index` is written as.
pub fn file_name(doc: &Document, filename: &str, s: &StudioSlice, index: usize, date: &str) -> std::result::Result<String, String> {
    let p = piece(doc.bounds(), s.rect, s.scale)?;
    let name = slice_studio::expand_template(&s.template, &template_vars(doc, filename, s, index, &p, date))?;
    Ok(format!("{}.{}", portable_device_name(name), s.format.ext()))
}

/// Today's UTC date, `YYYY-MM-DD` (empty in the web build, which has no clock and writes no files).
#[cfg(not(target_arch = "wasm32"))]
pub fn today() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}
#[cfg(target_arch = "wasm32")]
pub fn today() -> String {
    String::new()
}

/// The folder slices are written to: `folder` when absolute, else below the folder of the
/// document's file (`<document name>-slices` when `folder` is empty).
pub fn export_dir(folder: &str, doc_path: Option<&str>) -> Result<String> {
    let folder = folder.trim();
    if !folder.is_empty() && std::path::Path::new(folder).is_absolute() {
        return Ok(folder.to_string());
    }
    let Some(doc_path) = doc_path else {
        return Err(other("save the document first, or choose an absolute export folder"));
    };
    let relative = if folder.is_empty() { format!("{}-slices", stem(doc_path)) } else { folder.to_string() };
    // A relative folder stays below the document's folder.
    let safe = std::path::Path::new(&relative).components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir));
    if !safe {
        return Err(other(format!("the export folder {relative:?} must stay below the document's folder; use an absolute path to write elsewhere")));
    }
    let parent = std::path::Path::new(doc_path).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(join(&parent, &relative))
}

/// `doc` with only `layer` (or the whole composite when `None`), as a document of `piece.src`'s
/// size whose one layer holds those pixels. The canvas's selection and the layer's blend mode,
/// clipping and visibility do not apply.
fn region_document(doc: &Document, layer: Option<LayerId>, p: &Piece) -> Result<Document> {
    let tmp;
    let source = match layer {
        Some(id) => {
            let l = doc.layer(id).ok_or(EngineError::NoLayer(id))?;
            let mut alone: Layer = l.clone();
            alone.visible = true;
            alone.blend = if alone.is_group() { photocraft_color::BlendMode::PassThrough } else { photocraft_color::BlendMode::Normal };
            alone.clipped = false;
            let mut t = doc.clone();
            t.layers = vec![alone];
            t.selection = None;
            tmp = t;
            &tmp
        }
        None => doc,
    };
    let buf = photocraft_compose::render(source, p.src);
    let (w, h) = (p.src.width() as usize, p.src.height() as usize);
    if buf.px.len() != w * h {
        return Err(other("the slice could not be rendered"));
    }
    let fmt = doc.pixel_format();
    let mut out = Document::new("slice".to_string(), photocraft_doc::Size::new(p.src.width(), p.src.height()), doc.mode, doc.depth);
    out.resolution_dpi = doc.resolution_dpi;
    out.icc_profile = doc.icc_profile.clone();
    let rows: Vec<f32> = buf.px.iter().flat_map(|q| from_rgba(&fmt, *q)).collect();
    let mut surf = Surface::new(fmt);
    surf.write_region(Rect::from_xywh(0, 0, p.src.width(), p.src.height()), &rows);
    out.layers.push(Layer::new("slice".to_string(), LayerContent::Raster(surf)));
    Ok(out)
}

/// The encoded file of one slice and its size in pixels.
pub fn render_slice(doc: &Document, s: &StudioSlice) -> Result<(Vec<u8>, u32, u32)> {
    let p = piece(doc.bounds(), s.rect, s.scale).map_err(other)?;
    let layer = if s.isolate { Some(s.layer.ok_or_else(|| other("Isolate needs a slice that follows a layer or folder"))?) } else { None };
    let st = slice_settings(s)?;
    let region = region_document(doc, layer, &p)?;
    let (wdoc, _, _) = web_document(&region, &json!({"width": p.width, "height": p.height}), &st)?;
    let buf = photocraft_compose::flatten(&wdoc);
    let o = optimize(&buf.px, wdoc.size.width as usize, wdoc.bounds(), &st, None, None, None, wdoc.resolution_dpi, false)?;
    Ok((o.bytes, o.width, o.height))
}

/// Writes the studio slices of `doc` into `dir`: the enabled ones, or those in `only` (enabled or
/// not). `filename` is the `{filename}` token. Returns (files, errors); one slice failing does not
/// stop the others. Each file is written once per run: when two slices expand to the same name
/// (ignoring case, as Windows and macOS do), the first keeps it and the other is an error.
pub fn export_studio(doc: &Document, filename: &str, dir: &str, only: Option<&[u32]>) -> (Vec<Value>, Vec<Value>) {
    let date = today();
    let mut files = Vec::new();
    let mut errors = Vec::new();
    let mut written: HashSet<String> = HashSet::new();
    for (i, s) in doc.slices.studio.list.iter().enumerate() {
        let wanted = match only {
            Some(ids) => ids.contains(&s.id),
            None => s.enabled,
        };
        if !wanted {
            continue;
        }
        let r = (|| -> Result<Value> {
            let rel = file_name(doc, filename, s, i + 1, &date).map_err(other)?;
            if !written.insert(rel.to_lowercase()) {
                return Err(other(format!("{rel}: another slice already writes this file; change the file name of one of them")));
            }
            let (bytes, w, h) = render_slice(doc, s)?;
            let (out, reported) = asset_output_path(dir, &rel)?;
            write_file(&out, &bytes)?;
            Ok(json!({"slice": s.id, "file": reported, "bytes": bytes.len(), "width": w, "height": h}))
        })();
        match r {
            Ok(f) => files.push(f),
            Err(e) => errors.push(json!({"slice": s.id, "name": s.name, "error": e.to_string()})),
        }
    }
    (files, errors)
}

#[cfg(test)]
#[path = "studio_export_tests.rs"]
mod tests;
