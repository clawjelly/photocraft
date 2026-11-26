use super::*;
use photocraft_doc::Layer;

fn session() -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 120, "height": 90, "depth": 8, "name": "site"})).unwrap();
    s
}

fn doc(s: &Session) -> &Document {
    &s.active().unwrap().doc
}

fn add_square(s: &mut Session, r: Rect) -> LayerId {
    s.edit("sq", |doc, active| {
        let fmt = doc.pixel_format();
        let mut l = Layer::raster(doc.next_layer_name("Layer"), fmt);
        l.surface_mut().unwrap().fill_rect(r, &photocraft_raster::from_rgba(&fmt, [1.0, 0.0, 0.0, 1.0]));
        let id = doc.insert_above(None, l);
        *active = Some(id);
        Ok(id)
    })
    .unwrap()
}

fn first_id(r: &Value) -> u32 {
    r["slice"].as_u64().unwrap() as u32
}

#[test]
fn a_slice_without_arguments_covers_the_canvas_and_overlaps_freely() {
    let mut s = session();
    let a = first_id(&s.execute("sliceStudio.add", json!({})).unwrap());
    let b = first_id(&s.execute("sliceStudio.add", json!({"rect": [10, 10, 50, 40], "name": "Card"})).unwrap());
    let c = first_id(&s.execute("sliceStudio.add", json!({"x": 20, "y": 20, "width": 30, "height": 30})).unwrap());
    let st = &doc(&s).slices.studio;
    assert_eq!(st.get(a).unwrap().rect, Rect::new(0, 0, 120, 90));
    assert_eq!(st.get(b).unwrap().rect, Rect::new(10, 10, 60, 50), "the rect is x, y, width, height");
    assert_eq!(st.get(c).unwrap().rect, Rect::new(20, 20, 50, 50));
    assert_eq!(st.get(a).unwrap().name, format!("Slice {a}"));
    assert!(st.list.iter().all(|sl| sl.source == StudioSource::Manual && sl.enabled && sl.template == slice_studio::DEFAULT_TEMPLATE));
    assert!(doc(&s).slices.list.is_empty(), "web slices are untouched");
    assert!(s.undo());
    assert_eq!(doc(&s).slices.studio.list.len(), 2);
}

#[test]
fn layer_slices_follow_their_layer_and_stop_when_the_bounds_are_set_by_hand() {
    let mut s = session();
    let l = add_square(&mut s, Rect::new(10, 10, 30, 20));
    let r = s.execute("sliceStudio.add", json!({"layer": l.0, "padding": 2, "format": "jpeg", "quality": 70})).unwrap();
    let id = first_id(&r);
    let sl = doc(&s).slices.studio.get(id).unwrap().clone();
    assert_eq!(
        (sl.source, sl.layer, sl.rect, sl.padding, sl.format, sl.quality),
        (StudioSource::Layer, Some(l), Rect::new(8, 8, 32, 22), [2; 4], StudioFormat::Jpeg, 70)
    );
    assert_eq!(sl.name, doc(&s).layer(l).unwrap().name, "named after its layer");
    // The layer moves; the slice goes with it.
    s.execute("layer.translate", json!({"layer": l.0, "dx": 5, "dy": 7})).unwrap();
    assert_eq!(doc(&s).slices.studio.get(id).unwrap().rect, Rect::new(13, 15, 37, 29));
    // Padding re-fits at once.
    s.execute("sliceStudio.set", json!({"slice": id, "padding": [0, 0, 0, 0]})).unwrap();
    assert_eq!(doc(&s).slices.studio.get(id).unwrap().rect, Rect::new(15, 17, 35, 27));
    // Exact bounds by hand: the slice is fixed from then on, but still knows its layer.
    s.execute("sliceStudio.set", json!({"slice": id, "x": 0, "width": 50})).unwrap();
    let sl = doc(&s).slices.studio.get(id).unwrap().clone();
    assert_eq!((sl.source, sl.layer, sl.rect), (StudioSource::Manual, Some(l), Rect::new(0, 17, 50, 27)));
    s.execute("layer.translate", json!({"layer": l.0, "dx": 5, "dy": 5})).unwrap();
    assert_eq!(doc(&s).slices.studio.get(id).unwrap().rect, Rect::new(0, 17, 50, 27), "a fixed slice stays");
    // Following again re-fits.
    s.execute("sliceStudio.set", json!({"slice": id, "follow": true})).unwrap();
    assert_eq!(doc(&s).slices.studio.get(id).unwrap().rect, Rect::new(20, 22, 40, 32));
}

#[test]
fn deleting_the_layer_fixes_the_slice_where_it_was() {
    let mut s = session();
    let l = add_square(&mut s, Rect::new(10, 10, 30, 20));
    let id = first_id(&s.execute("sliceStudio.add", json!({"layer": l.0, "isolate": true})).unwrap());
    s.execute("layer.delete", json!({"layer": l.0})).unwrap();
    let sl = doc(&s).slices.studio.get(id).unwrap();
    assert_eq!((sl.source, sl.layer, sl.rect, sl.isolate), (StudioSource::Manual, None, Rect::new(10, 10, 30, 20), false));
}

#[test]
fn several_layers_make_a_slice_each_and_empty_ones_are_skipped() {
    let mut s = session();
    let a = add_square(&mut s, Rect::new(0, 0, 10, 10));
    let b = add_square(&mut s, Rect::new(20, 20, 40, 40));
    let empty = s
        .edit("empty", |doc, _| {
            let l = Layer::raster("Empty", doc.pixel_format());
            Ok(doc.insert_above(None, l))
        })
        .unwrap();
    let r = s.execute("sliceStudio.add", json!({"layers": [a.0, b.0, empty.0], "format": "webp"})).unwrap();
    assert_eq!(r["slices"].as_array().unwrap().len(), 2);
    assert_eq!(r["skipped"], json!(["Empty"]));
    assert!(doc(&s).slices.studio.list.iter().all(|sl| sl.format == StudioFormat::Webp));
    assert!(s.execute("sliceStudio.add", json!({"layers": [empty.0]})).is_err(), "nothing to slice");
}

#[test]
fn a_group_is_sliced_by_the_bounds_of_its_children() {
    let mut s = session();
    let a = add_square(&mut s, Rect::new(10, 10, 20, 20));
    let b = add_square(&mut s, Rect::new(40, 30, 60, 50));
    s.execute("layer.select", json!({"layer": a.0})).unwrap();
    s.execute("layer.select", json!({"layer": b.0, "mode": "add"})).unwrap();
    s.execute("layer.groupLayers", json!({"name": "Icons"})).unwrap();
    let group = doc(&s).walk().iter().find(|(_, _, l)| l.name == "Icons").map(|(_, _, l)| l.id).unwrap();
    let id = first_id(&s.execute("sliceStudio.add", json!({"layer": group.0})).unwrap());
    assert_eq!(doc(&s).slices.studio.get(id).unwrap().rect, Rect::new(10, 10, 60, 50));
}

#[test]
fn bad_parameters_change_nothing() {
    let mut s = session();
    let id = first_id(&s.execute("sliceStudio.add", json!({})).unwrap());
    let before = doc(&s).slices.studio.clone();
    for p in [
        json!({"slice": id, "format": "bmp"}),
        json!({"slice": id, "quality": 0}),
        json!({"slice": id, "scale": 17}),
        json!({"slice": id, "template": "{nope}"}),
        json!({"slice": id, "template": "a/b"}),
        json!({"slice": id, "width": -5}),
        json!({"slice": id, "padding": [1, 2]}),
        json!({"slice": id, "isolate": true}),
        json!({"slice": id, "follow": true}),
        json!({"slice": 999, "name": "x"}),
        json!({"name": "no id"}),
    ] {
        assert!(s.execute("sliceStudio.set", p.clone()).is_err(), "{p}");
    }
    assert!(s.execute("sliceStudio.add", json!({"isolate": true})).is_err(), "isolate needs a layer");
    assert!(s.execute("sliceStudio.add", json!({"rect": [0, 0, 0, 5]})).is_err());
    assert!(s.execute("sliceStudio.add", json!({"layer": 99999})).is_err());
    assert_eq!(doc(&s).slices.studio, before);
}

#[test]
fn list_shows_file_names_sizes_and_problems() {
    let mut s = session();
    s.execute(
        "sliceStudio.add",
        json!({"rect": [0, 0, 60, 30], "name": "Hero", "scale": 2, "format": "jpeg", "template": "{filename}-{slice:lower}-{width}x{height}@{scale}x"}),
    )
    .unwrap();
    s.execute("sliceStudio.add", json!({"rect": [500, 500, 10, 10], "name": "Gone"})).unwrap();
    let l = s.execute("sliceStudio.list", json!({})).unwrap();
    let v = l["slices"].as_array().unwrap();
    assert_eq!((v[0]["file"].as_str(), v[0]["width"].as_u64(), v[0]["height"].as_u64()), (Some("site-hero-120x60@2x.jpg"), Some(120), Some(60)));
    assert_eq!(v[0]["index"], 1);
    assert!(v[1]["file"].is_null() && v[1]["error"].as_str().unwrap().contains("outside"), "{}", v[1]);
    assert!(l["dir"].is_null() && l["dirError"].as_str().unwrap().contains("save the document"), "an unsaved document has no folder yet");
}

#[test]
fn slices_can_be_reordered_and_deleted() {
    let mut s = session();
    let ids: Vec<u32> = (0..3).map(|i| first_id(&s.execute("sliceStudio.add", json!({"name": format!("S{i}")})).unwrap())).collect();
    s.execute("sliceStudio.move", json!({"slice": ids[2], "to": 0})).unwrap();
    let order = |s: &Session| doc(s).slices.studio.list.iter().map(|sl| sl.id).collect::<Vec<_>>();
    assert_eq!(order(&s), [ids[2], ids[0], ids[1]]);
    s.execute("sliceStudio.delete", json!({"slices": [ids[0], ids[1]]})).unwrap();
    assert_eq!(order(&s), [ids[2]]);
    assert!(s.undo());
    assert_eq!(order(&s).len(), 3);
}

#[test]
fn settings_are_kept_with_the_document_and_validated() {
    let mut s = session();
    let r = s.execute("sliceStudio.settings", json!({"folder": "  web  ", "exportOnSave": true})).unwrap();
    assert_eq!((r["folder"].as_str(), r["exportOnSave"].as_bool()), (Some("web"), Some(true)));
    assert!(s.execute("sliceStudio.settings", json!({"exportOnSave": "yes"})).is_err());
    assert!(doc(&s).slices.studio.export_on_save);
    assert!(!s.is_enabled("sliceStudio.export"), "no slices to export");
}

#[test]
fn export_writes_files_beside_the_document_and_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = session();
    let file = dir.path().join("site.pcraft").to_string_lossy().into_owned();
    s.active_mut().unwrap().path = Some(file);
    s.execute("sliceStudio.add", json!({"rect": [0, 0, 60, 30], "name": "Hero"})).unwrap();
    s.execute("sliceStudio.add", json!({"rect": [60, 0, 60, 30], "name": "Side", "format": "jpeg", "enabled": false})).unwrap();
    // Nothing exports on save until asked.
    assert!(on_saved(&s, 0).is_none());
    let r = s.execute("sliceStudio.export", json!({})).unwrap();
    assert_eq!(r["files"].as_array().unwrap().len(), 1, "{r}");
    assert!(r["errors"].as_array().unwrap().is_empty());
    let out = dir.path().join("site-slices");
    assert!(out.join("site_Hero.png").is_file());
    assert!(!out.join("site_Side.jpg").exists(), "a disabled slice is skipped");
    // Naming a slice exports it whether or not it is enabled.
    s.execute("sliceStudio.export", json!({"slices": [2], "folder": "elsewhere"})).unwrap();
    assert!(dir.path().join("elsewhere").join("site_Side.jpg").is_file());
    // On save.
    s.execute("sliceStudio.settings", json!({"exportOnSave": true})).unwrap();
    std::fs::remove_dir_all(&out).unwrap();
    let r = on_saved(&s, 0).expect("export on save is on");
    assert_eq!(r["files"].as_array().unwrap().len(), 1);
    assert!(out.join("site_Hero.png").is_file());
    // A document with no enabled slice has nothing to export.
    s.execute("sliceStudio.set", json!({"slices": [1], "enabled": false})).unwrap();
    assert!(on_saved(&s, 0).is_none());
}

#[test]
fn an_unsaved_document_reports_that_it_has_no_folder_on_save() {
    let mut s = session();
    s.execute("sliceStudio.add", json!({})).unwrap();
    s.execute("sliceStudio.settings", json!({"exportOnSave": true})).unwrap();
    let r = on_saved(&s, 0).unwrap();
    assert!(r["files"].as_array().unwrap().is_empty());
    assert!(r["errors"][0]["error"].as_str().unwrap().contains("save the document"), "{r}");
}

#[test]
fn slices_survive_a_json_round_trip_of_the_document_slices() {
    let mut s = session();
    let l = add_square(&mut s, Rect::new(10, 10, 30, 20));
    s.execute("sliceStudio.add", json!({"layer": l.0, "isolate": true, "template": "{layer}_{index:2}"})).unwrap();
    s.execute("sliceStudio.settings", json!({"folder": "out", "exportOnSave": true})).unwrap();
    let before = doc(&s).slices.studio.clone();
    let json = serde_json::to_string(&doc(&s).slices).unwrap();
    assert_eq!(serde_json::from_str::<photocraft_doc::Slices>(&json).unwrap().studio, before);
}
