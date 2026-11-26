use super::*;
use photocraft_doc::slice_studio::{StudioFormat, StudioSource};
use photocraft_doc::{Color, ColorMode, Document, Layer, LayerContent, SampleType, Size};

fn doc(w: u32, h: u32) -> Document {
    Document::with_background("Poster.pcraft", Size::new(w, h), ColorMode::Rgb, SampleType::U8, Color::WHITE)
}

fn slice(id: u32, name: &str, rect: Rect) -> StudioSlice {
    StudioSlice { id, name: name.into(), rect, ..Default::default() }
}

fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let sig = bytes.get(..8)?;
    (sig == [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]).then_some(())?;
    let w = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let h = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    Some((w, h))
}

#[test]
fn a_piece_is_cut_at_the_canvas_and_scaled() {
    let canvas = Rect::new(0, 0, 100, 50);
    let p = piece(canvas, Rect::new(90, 10, 130, 30), 2.0).unwrap();
    assert_eq!((p.src, p.width, p.height), (Rect::new(90, 10, 100, 30), 20, 40));
    let p = piece(canvas, Rect::new(0, 0, 3, 3), 0.25).unwrap();
    assert_eq!((p.width, p.height), (1, 1), "never smaller than a pixel");
    assert!(piece(canvas, Rect::new(200, 0, 210, 10), 1.0).unwrap_err().contains("outside"));
    assert!(piece(canvas, Rect::EMPTY, 1.0).unwrap_err().contains("no area"));
    assert!(piece(canvas, canvas, 0.0).is_err() && piece(canvas, canvas, 17.0).is_err() && piece(canvas, canvas, f64::NAN).is_err());
    let huge = Rect::new(0, 0, 40_000, 40_000);
    assert!(piece(huge, huge, 1.0).unwrap_err().contains("too large"));
}

#[test]
fn file_names_follow_the_template_and_the_format() {
    let d = doc(100, 50);
    let s = StudioSlice {
        template: "{filename}-{slice:lower}-{width}x{height}@{scale}x".into(),
        scale: 2.0,
        format: StudioFormat::Jpeg,
        ..slice(1, "Hero", Rect::new(0, 0, 40, 20))
    };
    assert_eq!(file_name(&d, "Poster", &s, 1, "2026-11-19").as_deref(), Ok("Poster-hero-80x40@2x.jpg"));
    let bad = StudioSlice { template: "{oops}".into(), ..slice(2, "B", Rect::new(0, 0, 4, 4)) };
    assert!(file_name(&d, "Poster", &bad, 2, "").unwrap_err().contains("unknown token"));
    // A reserved Windows device name is made usable.
    let con = StudioSlice { template: "CON".into(), ..slice(3, "C", Rect::new(0, 0, 4, 4)) };
    assert_ne!(file_name(&d, "Poster", &con, 3, "").unwrap(), "CON.png");
}

#[test]
fn export_dir_stays_below_the_document_unless_absolute() {
    assert!(export_dir("", None).is_err(), "an unsaved document needs an absolute folder");
    let base = if cfg!(windows) { r"C:\work\Poster.pcraft" } else { "/work/Poster.pcraft" };
    assert!(export_dir("", Some(base)).unwrap().ends_with("Poster-slices"));
    assert!(export_dir("out", Some(base)).unwrap().ends_with("out"));
    assert!(export_dir("../elsewhere", Some(base)).is_err());
    let abs = if cfg!(windows) { r"D:\exports" } else { "/exports" };
    assert_eq!(export_dir(abs, None).unwrap(), abs);
}

#[test]
fn export_writes_each_enabled_slice_in_its_format_and_scale() {
    let mut d = doc(64, 32);
    d.slices.studio.list = vec![
        slice(1, "Left", Rect::new(0, 0, 32, 32)),
        StudioSlice { scale: 2.0, template: "{slice}@{scale}x".into(), ..slice(2, "Right", Rect::new(32, 0, 64, 32)) },
        StudioSlice { format: StudioFormat::Jpeg, ..slice(3, "Jpg", Rect::new(0, 0, 16, 16)) },
        StudioSlice { enabled: false, ..slice(4, "Off", Rect::new(0, 0, 8, 8)) },
        // Overlaps the first: both are written in full.
        slice(5, "Overlap", Rect::new(16, 0, 48, 32)),
    ];
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().to_string_lossy().into_owned();
    let (files, errors) = export_studio(&d, "Poster", &out, None);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(files.len(), 4, "the disabled slice is skipped");
    let read = |n: &str| std::fs::read(dir.path().join(n)).unwrap();
    assert_eq!(png_size(&read("Poster_Left.png")), Some((32, 32)));
    assert_eq!(png_size(&read("Right@2x.png")), Some((64, 64)));
    assert_eq!(png_size(&read("Poster_Overlap.png")), Some((32, 32)));
    assert_eq!(&read("Poster_Jpg.jpg")[..2], &[0xff, 0xd8], "a JPEG starts with FFD8");
    assert!(!dir.path().join("Poster_Off.png").exists());
    // `only` names a slice whether or not it is enabled.
    let (files, _) = export_studio(&d, "Poster", &out, Some(&[4]));
    assert_eq!(files.len(), 1);
    assert!(dir.path().join("Poster_Off.png").exists());
}

#[test]
fn two_slices_with_one_file_name_do_not_overwrite_each_other() {
    let mut d = doc(16, 16);
    d.slices.studio.list = vec![slice(1, "Same", Rect::new(0, 0, 8, 8)), slice(2, "same", Rect::new(8, 8, 16, 16))];
    let dir = tempfile::tempdir().unwrap();
    let (files, errors) = export_studio(&d, "Poster", &dir.path().to_string_lossy(), None);
    assert_eq!(files.len(), 1);
    assert_eq!(errors.len(), 1);
    assert!(errors[0]["error"].as_str().unwrap().contains("another slice"), "{errors:?}");
    assert_eq!(errors[0]["slice"], 2);
}

#[test]
fn a_bad_slice_is_reported_and_the_rest_still_export() {
    let mut d = doc(16, 16);
    d.slices.studio.list = vec![
        slice(1, "Gone", Rect::new(100, 100, 110, 110)),
        StudioSlice { isolate: true, ..slice(2, "NoLayer", Rect::new(0, 0, 8, 8)) },
        slice(3, "Fine", Rect::new(0, 0, 8, 8)),
    ];
    let dir = tempfile::tempdir().unwrap();
    let (files, errors) = export_studio(&d, "Poster", &dir.path().to_string_lossy(), None);
    assert_eq!(files.len(), 1);
    assert_eq!(errors.len(), 2);
    assert!(errors[0]["error"].as_str().unwrap().contains("outside"));
    assert!(errors[1]["error"].as_str().unwrap().contains("Isolate"));
}

#[test]
fn an_isolated_slice_leaves_out_everything_but_its_layer() {
    let mut d = doc(16, 16);
    let fmt = d.pixel_format();
    let mut layer = Layer::raster("Dot", fmt);
    if let LayerContent::Raster(surf) = &mut layer.content {
        let px: Vec<f32> = (0..16).flat_map(|_| photocraft_raster::from_rgba(&fmt, [1.0, 0.0, 0.0, 1.0])).collect();
        surf.write_region(Rect::new(4, 4, 8, 8), &px);
    }
    let id = layer.id;
    d.layers.push(layer);
    let composite = slice(1, "A", Rect::new(0, 0, 16, 16));
    let isolated = StudioSlice { source: StudioSource::Layer, layer: Some(id), isolate: true, ..slice(2, "B", Rect::new(0, 0, 16, 16)) };
    let (a, ..) = render_slice(&d, &composite).unwrap();
    let (b, ..) = render_slice(&d, &isolated).unwrap();
    assert_ne!(a, b, "the composite has the white background, the isolated slice does not");
}
