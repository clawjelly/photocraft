//! Window › Slice Studio draws, and its buttons run the `sliceStudio.*` commands: From Layers makes a
//! slice for each selected layer, New Slice one over the canvas, Delete removes the selected slice and
//! Export All writes the enabled slices beside the document.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use photocraft_engine::Session;
use serde_json::json;

use crate::PhotocraftApp;

type H = Harness<'static, Box<PhotocraftApp>>;

fn harness(s: Session) -> H {
    let mut h = Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).with_max_steps(64).build_eframe(|cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        PhotocraftApp::with_context(cc.egui_ctx.clone(), s, crate::Services::default())
    });
    h.state_mut().run("window.panel.activate", json!({"panel": "sliceStudio"})).unwrap();
    h.run_steps(8);
    h
}

fn two_layers() -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 200, "height": 100})).unwrap();
    for (name, rect) in [("A", [10, 10, 40, 30]), ("B", [100, 20, 60, 50])] {
        let id = s.execute("layer.new.layer", json!({"name": name})).unwrap()["layer"].as_u64().unwrap();
        s.execute("select.rect", json!({"x": rect[0], "y": rect[1], "width": rect[2], "height": rect[3]})).unwrap();
        s.execute("edit.fill", json!({"contents": "color", "color": "#336699"})).unwrap();
        s.execute("select.deselect", json!({})).unwrap();
        s.execute("layer.select", json!({"layer": id})).unwrap();
    }
    s
}

fn studio(h: &H) -> &photocraft_doc::SliceStudio {
    &h.state().session.active().unwrap().doc.slices.studio
}

#[test]
fn the_panel_draws_its_buttons_and_they_run_the_commands() {
    let mut h = harness(two_layers());
    assert!(h.query_by_label("Export All").is_some(), "the panel is open");

    h.get_by_label("New Slice").click();
    h.run_steps(4);
    assert_eq!(studio(&h).list.len(), 1);
    assert_eq!(studio(&h).list[0].rect, photocraft_doc::Rect::new(0, 0, 200, 100), "a new slice covers the canvas");

    // From Layers: the selected layers (A and B) each get a slice that follows them.
    let ids: Vec<u64> = ["A", "B"].iter().map(|n| crate::layers_panel_nodes::layer_id(h.state(), n).0).collect();
    h.state_mut().run("layer.select", json!({"layer": ids[0]})).unwrap();
    h.state_mut().run("layer.select", json!({"layer": ids[1], "mode": "add"})).unwrap();
    h.run_steps(4);
    h.get_by_label("From Layers").click();
    h.run_steps(4);
    let names: Vec<&str> = studio(&h).list.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(names.contains(&"A") && names.contains(&"B"), "{names:?}");
    assert!(studio(&h).list.iter().filter(|s| s.source == photocraft_doc::StudioSource::Layer).count() == 2);

    // The selected slice's settings show: bounds, format, file name and its preview.
    assert!(h.query_all_by_label("Format").next().is_some(), "the Format section shows for the selected slice");
    assert!(h.query_all_by_label_contains("{filename}").next().is_some(), "the token hint is shown");

    // Delete removes the selected slice, and one undo brings it back.
    let before = studio(&h).list.len();
    h.get_by_label("Delete").click();
    h.run_steps(4);
    assert_eq!(studio(&h).list.len(), before - 1);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(studio(&h).list.len(), before);
}

#[test]
fn export_all_writes_the_enabled_slices_beside_the_document() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = two_layers();
    s.active_mut().unwrap().path = Some(dir.path().join("poster.pcraft").to_string_lossy().into_owned());
    s.execute("sliceStudio.add", json!({"rect": [0, 0, 100, 50], "name": "Top"})).unwrap();
    let mut h = harness(s);
    h.get_by_label("Export All").click();
    h.run_steps(4);
    assert!(dir.path().join("poster-slices").join("poster_Top.png").is_file());
}

/// Window › Slice Studio is live (not greyed out) with and without a document, and opens the panel.
#[test]
fn the_window_menu_item_is_enabled_and_opens_the_panel() {
    for session in [Session::new(), two_layers()] {
        let mut h = harness(session);
        let ctx = h.ctx.clone();
        assert!(crate::menus::is_enabled(h.state(), "window.panel.sliceStudio"), "Window > Slice Studio is greyed out");
        // Shown and hidden again through the menu command.
        let hidden = crate::menus::invoke(h.state_mut(), &ctx, "window.panel.sliceStudio", json!({"show": false})).unwrap();
        assert_eq!(hidden["shown"], false);
        let shown = crate::menus::invoke(h.state_mut(), &ctx, "window.panel.sliceStudio", json!({"show": true})).unwrap();
        assert_eq!(shown["shown"], true);
    }
}
