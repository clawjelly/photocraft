//! Slice Studio: export slices like the Export Persona's Slice Studio in Affinity Photo.
//!
//! Unlike the Photoshop-style web slices in [`crate::slices`], which tile the canvas and never
//! overlap, a studio slice is an independent export region: slices may overlap freely, every
//! enabled slice is written in full, and each carries its own file format, quality, scale and
//! file-name template. A slice either has fixed bounds (`Manual`) or follows a layer or layer
//! folder (`Layer`); a followed slice is re-fitted to its layer after every command, plus its
//! `padding`, and becomes manual as soon as its bounds are set by hand.
//!
//! File names come from a template with `{token}` placeholders ([`expand_template`]): the
//! document's name, the slice's name, its layer, a running index, its size and position, its
//! scale, its format and the date.

use photocraft_geom::Rect;
use serde::{Deserialize, Serialize};

use crate::LayerId;

/// The file-name template a new slice starts with.
pub const DEFAULT_TEMPLATE: &str = "{filename}_{slice}";

/// The most studio slices one document keeps.
pub const MAX_STUDIO_SLICES: usize = 10_000;

/// The longest file name a template may expand to, in bytes (file systems stop at 255).
pub const MAX_NAME_BYTES: usize = 255;

/// Where a slice's bounds come from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StudioSource {
    /// Fixed bounds, set by hand.
    #[default]
    Manual,
    /// Follows a layer or layer folder (bounds including effects, plus padding).
    Layer,
}

impl StudioSource {
    pub fn id(self) -> &'static str {
        match self {
            StudioSource::Manual => "manual",
            StudioSource::Layer => "layer",
        }
    }
}

/// The file format of one slice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StudioFormat {
    #[default]
    Png,
    Jpeg,
    Webp,
    Gif,
}

impl StudioFormat {
    pub const ALL: [StudioFormat; 4] = [StudioFormat::Png, StudioFormat::Jpeg, StudioFormat::Webp, StudioFormat::Gif];

    pub fn id(self) -> &'static str {
        match self {
            StudioFormat::Png => "png",
            StudioFormat::Jpeg => "jpeg",
            StudioFormat::Webp => "webp",
            StudioFormat::Gif => "gif",
        }
    }
    pub fn from_id(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "png" => StudioFormat::Png,
            "jpeg" | "jpg" => StudioFormat::Jpeg,
            "webp" => StudioFormat::Webp,
            "gif" => StudioFormat::Gif,
            _ => return None,
        })
    }
    /// The file extension, without the dot.
    pub fn ext(self) -> &'static str {
        match self {
            StudioFormat::Png => "png",
            StudioFormat::Jpeg => "jpg",
            StudioFormat::Webp => "webp",
            StudioFormat::Gif => "gif",
        }
    }
    /// Whether the format has a quality setting.
    pub fn has_quality(self) -> bool {
        matches!(self, StudioFormat::Jpeg | StudioFormat::Webp)
    }
}

/// One studio slice and its export settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StudioSlice {
    /// Stable id, unique within the document.
    pub id: u32,
    /// The slice's name (the `{slice}` token).
    pub name: String,
    pub source: StudioSource,
    /// The layer or folder a `Layer` slice follows.
    pub layer: Option<LayerId>,
    /// Document pixels. A followed slice: the layer's bounds plus `padding`.
    pub rect: Rect,
    /// A followed slice: extra margin around the layer, [top, left, bottom, right].
    pub padding: [i32; 4],
    /// Written by Export All and on save.
    pub enabled: bool,
    pub format: StudioFormat,
    /// JPEG and WebP quality, 1..=100.
    pub quality: u8,
    /// Output size factor, 0.01..=16 (2 writes a slice twice as wide and high).
    pub scale: f64,
    /// The file name, without extension, with `{token}` placeholders.
    pub template: String,
    /// Export only the followed layer's own pixels (on transparent), not the document's
    /// composite inside the bounds. Needs a `Layer` slice.
    pub isolate: bool,
}

impl Default for StudioSlice {
    fn default() -> Self {
        StudioSlice {
            id: 0,
            name: String::new(),
            source: StudioSource::Manual,
            layer: None,
            rect: Rect::EMPTY,
            padding: [0; 4],
            enabled: true,
            format: StudioFormat::Png,
            quality: 90,
            scale: 1.0,
            template: DEFAULT_TEMPLATE.into(),
            isolate: false,
        }
    }
}

/// The document's studio slices and what to do with them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SliceStudio {
    /// Where files go: absolute, or relative to the folder of the document's file. Empty = that
    /// folder itself.
    pub folder: String,
    /// Export every enabled slice after each save of the document.
    pub export_on_save: bool,
    /// In creation order.
    pub list: Vec<StudioSlice>,
}

impl SliceStudio {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    /// A fresh slice id, `None` when the `u32` id space is used up.
    pub fn next_id(&self) -> Option<u32> {
        self.list.iter().map(|s| s.id).max().unwrap_or(0).checked_add(1)
    }
    pub fn get(&self, id: u32) -> Option<&StudioSlice> {
        self.list.iter().find(|s| s.id == id)
    }
    pub fn get_mut(&mut self, id: u32) -> Option<&mut StudioSlice> {
        self.list.iter_mut().find(|s| s.id == id)
    }
}

/// The values a file-name template can use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateVars {
    /// The document's name without its extension.
    pub filename: String,
    pub slice: String,
    /// The followed layer's name (empty for a manual slice).
    pub layer: String,
    /// The slice's 1-based position among the document's slices.
    pub index: u32,
    /// The written image's size in pixels.
    pub width: u32,
    pub height: u32,
    /// The slice's position in document pixels.
    pub x: i32,
    pub y: i32,
    /// The scale as text (`1`, `2`, `1.5`).
    pub scale: String,
    /// The file extension, without the dot.
    pub ext: String,
    /// `YYYY-MM-DD`.
    pub date: String,
}

/// The tokens a template may use, for the panel's hint.
pub const TOKENS: [&str; 11] = ["filename", "slice", "layer", "index", "width", "height", "x", "y", "scale", "ext", "date"];

/// Replaces characters a file name can't hold (path separators, reserved and control
/// characters) with `_`.
pub fn sanitize_value(s: &str) -> String {
    s.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect()
}

/// Expands `template` for `vars`: `{token}`, `{token:upper}`, `{token:lower}` and, for the
/// numeric tokens (`index`, `width`, `height`, `x`, `y`), `{token:N}` padding with zeros to `N`
/// digits (1..=9). `{{` and `}}` are literal braces. Values are made file-name safe; the template's
/// own text may not hold path separators or reserved characters, so a template can't leave the
/// export folder. An unknown token, an unmatched brace, a bad modifier, an empty result or one
/// longer than [`MAX_NAME_BYTES`] is an error naming the problem.
pub fn expand_template(template: &str, vars: &TemplateVars) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                let mut body = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(ch) => body.push(ch),
                        None => return Err("unmatched `{` in the file name".into()),
                    }
                }
                out.push_str(&expand_token(&body, vars)?);
            }
            '}' => return Err("unmatched `}` in the file name".into()),
            c if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') => {
                return Err(format!("the file name may not contain `{c}`"));
            }
            c => out.push(c),
        }
    }
    let name = out.trim_matches(|c: char| c == ' ' || c == '.').to_string();
    if name.is_empty() {
        return Err("the file name is empty".into());
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(format!("the file name is longer than {MAX_NAME_BYTES} bytes"));
    }
    Ok(name)
}

fn expand_token(body: &str, v: &TemplateVars) -> Result<String, String> {
    let (token, modifier) = match body.split_once(':') {
        Some((t, m)) => (t.trim(), Some(m.trim())),
        None => (body.trim(), None),
    };
    let number = |n: i64| -> Result<String, String> {
        let digits = match modifier {
            None => 0,
            Some(m) => match m.parse::<usize>() {
                Ok(d @ 1..=9) => d,
                _ => return Err(format!("`{{{body}}}`: a number token takes a padding of 1 to 9")),
            },
        };
        let sign = if n < 0 { "-" } else { "" };
        Ok(format!("{sign}{:0>digits$}", n.unsigned_abs()))
    };
    let text = |s: &str| -> Result<String, String> {
        let s = sanitize_value(s);
        match modifier {
            None => Ok(s),
            Some("upper") => Ok(s.to_uppercase()),
            Some("lower") => Ok(s.to_lowercase()),
            Some(_) => Err(format!("`{{{body}}}`: a text token takes `upper` or `lower`")),
        }
    };
    match token {
        "index" => number(i64::from(v.index)),
        "width" => number(i64::from(v.width)),
        "height" => number(i64::from(v.height)),
        "x" => number(i64::from(v.x)),
        "y" => number(i64::from(v.y)),
        "filename" => text(&v.filename),
        "slice" => text(&v.slice),
        "layer" => text(&v.layer),
        "scale" => text(&v.scale),
        "ext" | "format" => text(&v.ext),
        "date" => text(&v.date),
        _ => Err(format!("unknown token `{{{token}}}` (use {})", TOKENS.map(|t| format!("{{{t}}}")).join(" "))),
    }
}

/// The scale as the `{scale}` token spells it: `2`, `1.5`, `0.25`.
pub fn scale_text(scale: f64) -> String {
    let s = format!("{scale:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> TemplateVars {
        TemplateVars {
            filename: "Poster".into(),
            slice: "Hero Banner".into(),
            layer: "Logo/Dark".into(),
            index: 3,
            width: 640,
            height: 360,
            x: 10,
            y: -20,
            scale: "2".into(),
            ext: "png".into(),
            date: "2026-11-19".into(),
        }
    }

    #[test]
    fn the_default_template_joins_document_and_slice() {
        assert_eq!(expand_template(DEFAULT_TEMPLATE, &vars()).as_deref(), Ok("Poster_Hero Banner"));
    }

    #[test]
    fn tokens_pad_change_case_and_stay_inside_the_folder() {
        let v = vars();
        assert_eq!(expand_template("{filename:upper}-{index:3}@{scale}x", &v).as_deref(), Ok("POSTER-003@2x"));
        assert_eq!(expand_template("{width}x{height}_{x}_{y:4}", &v).as_deref(), Ok("640x360_10_-0020"));
        assert_eq!(expand_template("{slice:lower} {date}", &v).as_deref(), Ok("hero banner 2026-11-19"));
        // A layer name with a separator can't make a path.
        assert_eq!(expand_template("{layer}", &v).as_deref(), Ok("Logo_Dark"));
        assert_eq!(expand_template("{{{index}}}", &v).as_deref(), Ok("{3}"));
    }

    #[test]
    fn bad_templates_are_refused_with_a_reason() {
        let v = vars();
        assert!(expand_template("{nope}", &v).unwrap_err().contains("unknown token"));
        assert!(expand_template("{filename", &v).unwrap_err().contains("unmatched"));
        assert!(expand_template("a}b", &v).unwrap_err().contains("unmatched"));
        assert!(expand_template("{index:0}", &v).unwrap_err().contains("padding"));
        assert!(expand_template("{filename:title}", &v).unwrap_err().contains("upper"));
        assert!(expand_template("../{filename}", &v).is_err());
        assert!(expand_template("a/b", &v).is_err());
        assert!(expand_template("  ..  ", &v).unwrap_err().contains("empty"));
        assert!(expand_template(&"a".repeat(MAX_NAME_BYTES + 1), &v).unwrap_err().contains("longer"));
    }

    #[test]
    fn scale_reads_without_trailing_zeros() {
        assert_eq!(scale_text(1.0), "1");
        assert_eq!(scale_text(2.0), "2");
        assert_eq!(scale_text(1.5), "1.5");
        assert_eq!(scale_text(0.25), "0.25");
    }

    #[test]
    fn ids_count_up_and_slices_round_trip_through_json() {
        let mut st = SliceStudio::default();
        assert_eq!(st.next_id(), Some(1));
        st.list.push(StudioSlice { id: 7, name: "A".into(), format: StudioFormat::Webp, ..Default::default() });
        assert_eq!(st.next_id(), Some(8));
        let json = serde_json::to_string(&st).unwrap_or_default();
        assert_eq!(serde_json::from_str::<SliceStudio>(&json).ok(), Some(st));
        // Old documents have none of the fields.
        assert_eq!(serde_json::from_str::<SliceStudio>("{}").ok(), Some(SliceStudio::default()));
    }

    #[test]
    fn formats_know_their_extension_and_quality() {
        assert_eq!(StudioFormat::from_id("JPG"), Some(StudioFormat::Jpeg));
        assert_eq!(StudioFormat::Jpeg.ext(), "jpg");
        assert!(StudioFormat::Webp.has_quality() && !StudioFormat::Png.has_quality());
        assert_eq!(StudioFormat::from_id("bmp"), None);
    }
}
