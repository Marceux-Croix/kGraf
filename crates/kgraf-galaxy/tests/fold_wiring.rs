//! The fold features of a project view, through real egui passes, a real index and the
//! real saved view state: the fold key, the fold kept across a restart, edges drawn
//! between folded parents, and a pill click that asks for its cards.

use std::path::Path;
use std::time::Duration;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};
use kgraf_galaxy::badges::MarkAction;
use kgraf_galaxy::feed::FeedOptions;
use kgraf_galaxy::{PlanNode, ProjectView, RenderBudget, WorkState};

fn render_state() -> egui_wgpu::RenderState {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    pollster::block_on(egui_wgpu::RenderState::create(
        &egui_wgpu::WgpuConfiguration::default(),
        &instance,
        None,
        egui_wgpu::RendererOptions::default(),
    ))
    .expect("headless egui-wgpu render state")
}

/// A project with two files whose functions call across them, indexed for real.
fn project() -> (tempfile::TempDir, usize) {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
    let w = |name: &str, text: &str| {
        std::fs::write(dir.path().join("src").join(name), text).expect("write");
    };
    w("lib.rs", "mod a;\nmod b;\n");
    w(
        "a.rs",
        "use crate::b::{beta, delta};\npub fn alpha() { beta(); delta(); }\npub fn gamma() { beta(); }\n",
    );
    w("b.rs", "pub fn beta() {}\npub fn delta() {}\n");
    std::fs::create_dir_all(dir.path().join(".kgraf")).expect("state");
    let store = kgraf_graph::GraphStore::open(
        &kgraf_graph::snapshot::graph_db_path(dir.path()),
        dir.path(),
    )
    .expect("store");
    kgraf_graph::Indexer::new(&store).index().expect("index");
    let nodes = store.node_count().expect("n") as usize;
    (dir, nodes)
}

struct Rig {
    rs: egui_wgpu::RenderState,
    ctx: egui::Context,
    panel: ProjectView,
}

impl Rig {
    /// Opens the project at `root` and waits for its index to load.
    fn open(root: &Path, nodes: usize) -> Self {
        let rs = render_state();
        let ctx = egui::Context::default();
        let options = FeedOptions {
            poll: Duration::from_millis(20),
            recheck: Duration::from_millis(20),
            ..FeedOptions::default()
        };
        let panel = ProjectView::open_with(root.to_path_buf(), RenderBudget::Gpu, options, &ctx)
            .expect("feed");
        let mut rig = Self { rs, ctx, panel };
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while rig
            .panel
            .model()
            .is_none_or(|m| m.code_node_count() != nodes)
        {
            assert!(std::time::Instant::now() < deadline, "never loaded");
            rig.show(vec![]);
            std::thread::sleep(Duration::from_millis(10));
        }
        rig.settle();
        rig
    }

    fn show(&mut self, events: Vec<Event>) {
        self.show_with(events, Modifiers::NONE);
    }

    fn show_with(&mut self, mut events: Vec<Event>, modifiers: Modifiers) {
        events.insert(0, Event::ModifiersChanged(modifiers));
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            events,
            ..Default::default()
        };
        let mut out = self.ctx.run_ui(raw, |ui| self.panel.show(ui, &self.rs));
        out.textures_delta.clear();
    }

    fn settle(&mut self) {
        for _ in 0..900 {
            self.show(vec![]);
            let g = self.panel.view().expect("live").galaxy();
            if !g.camera().is_flying() && !g.is_animating() {
                self.show(vec![]);
                return;
            }
        }
        panic!("never settled");
    }

    fn press(&mut self, key: Key, modifiers: Modifiers) {
        let ev = |pressed| Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        };
        self.show_with(vec![ev(true)], modifiers);
        self.show_with(vec![ev(false)], Modifiers::NONE);
        self.settle();
    }

    fn select(&mut self, slot: u32) {
        self.panel
            .view_mut()
            .expect("live")
            .galaxy_mut()
            .select(Some(slot));
        self.settle();
    }

    fn file(&self, name: &str) -> u32 {
        let m = self.panel.model().expect("live");
        m.code_nodes()
            .find(|(_, label, ..)| label.ends_with(name))
            .map(|(s, ..)| s)
            .unwrap_or_else(|| panic!("no node {name}"))
    }

    fn kids(&self, slot: u32) -> Vec<u32> {
        self.panel
            .model()
            .expect("live")
            .hierarchy()
            .children(slot)
            .to_vec()
    }

    fn drawn(&self, slot: u32) -> bool {
        self.panel.view().expect("live").galaxy().is_drawn(slot)
    }
}

#[test]
fn the_fold_key_folds_and_unfolds_the_selected_node() {
    let (dir, nodes) = project();
    let mut rig = Rig::open(dir.path(), nodes);
    let file = rig.file("/a.rs");
    let kids = rig.kids(file);
    assert!(kids.len() >= 2, "two functions");
    assert!(kids.iter().all(|&k| rig.drawn(k)));
    rig.select(file);

    // A modifier chord is not the shortcut (INT-4).
    rig.press(Key::F, Modifiers::COMMAND);
    assert!(kids.iter().all(|&k| rig.drawn(k)), "Cmd+F folds nothing");

    rig.press(Key::F, Modifiers::NONE);
    assert!(kids.iter().all(|&k| !rig.drawn(k)), "f folds");
    assert_eq!(
        rig.panel
            .view()
            .expect("live")
            .galaxy()
            .selection()
            .map(|s| s.selected()),
        Some(file),
        "the node stays selected"
    );
    rig.press(Key::F, Modifiers::NONE);
    assert!(kids.iter().all(|&k| rig.drawn(k)), "f unfolds");
}

#[test]
fn the_fold_key_does_nothing_while_the_user_types() {
    let (dir, nodes) = project();
    let mut rig = Rig::open(dir.path(), nodes);
    let file = rig.file("/a.rs");
    let kids = rig.kids(file);
    rig.select(file);
    // A text field holds the keyboard.
    let id = egui::Id::new("field");
    rig.ctx.memory_mut(|m| m.request_focus(id));
    let mut text = String::new();
    let raw = |events| RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
        events,
        ..Default::default()
    };
    let key = |pressed| Event::Key {
        key: Key::F,
        physical_key: Some(Key::F),
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    for events in [vec![], vec![key(true)], vec![key(false)]] {
        let (ctx, panel, rs) = (&rig.ctx, &mut rig.panel, &rig.rs);
        let mut out = ctx.run_ui(raw(events), |ui| {
            ui.add(egui::TextEdit::singleline(&mut text).id(id));
            panel.show(ui, rs);
        });
        out.textures_delta.clear();
    }
    assert!(kids.iter().all(|&k| rig.drawn(k)), "typing folds nothing");
}

#[test]
fn a_fold_survives_a_restart_through_the_saved_view_state() {
    let (dir, nodes) = project();
    let (file_label, kid_labels);
    {
        let mut rig = Rig::open(dir.path(), nodes);
        let file = rig.file("/a.rs");
        rig.select(file);
        rig.press(Key::F, Modifiers::NONE);
        assert!(rig.kids(file).iter().all(|&k| !rig.drawn(k)));
        file_label = "/a.rs";
        kid_labels = rig.kids(file).len();
    }
    assert!(
        kgraf_galaxy::fold_store::path(dir.path()).is_file(),
        "the choice is on disk"
    );
    // A new view of the same project, from nothing but the files.
    let mut rig = Rig::open(dir.path(), nodes);
    let file = rig.file(file_label);
    assert_eq!(rig.kids(file).len(), kid_labels);
    assert!(
        rig.kids(file).iter().all(|&k| !rig.drawn(k)),
        "the file is still folded after the restart"
    );
    // And an unfold is kept too.
    rig.select(file);
    rig.press(Key::F, Modifiers::NONE);
    drop(rig);
    let rig = Rig::open(dir.path(), nodes);
    let file = rig.file(file_label);
    assert!(rig.kids(file).iter().all(|&k| rig.drawn(k)));
}

#[test]
fn a_damaged_view_state_is_said_and_the_view_still_opens() {
    let (dir, nodes) = project();
    std::fs::write(kgraf_galaxy::fold_store::path(dir.path()), "{ not json").expect("write");
    let rig = Rig::open(dir.path(), nodes);
    assert!(
        rig.panel
            .error()
            .is_some_and(|e| e.contains("saved folds ignored")),
        "{:?}",
        rig.panel.error()
    );
}

#[test]
fn edges_between_folded_files_draw_between_the_files_and_return_on_unfold() {
    let (dir, nodes) = project();
    let mut rig = Rig::open(dir.path(), nodes);
    let (a, b) = (rig.file("/a.rs"), rig.file("/b.rs"));
    assert!(
        rig.panel.reroutes().is_empty(),
        "nothing is folded, so nothing is rerouted"
    );
    for f in [a, b] {
        rig.select(f);
        rig.press(Key::F, Modifiers::NONE);
    }
    let (from, to) = (a.min(b), a.max(b));
    let r = rig.panel.reroutes().to_vec();
    assert_eq!(r.len(), 1, "one line for the pair: {r:?}");
    assert_eq!((r[0].from, r[0].to), (from, to));
    assert!(r[0].count >= 2, "several calls share it: {r:?}");

    // Unfold one file: its edges go back to its functions.
    rig.select(a);
    rig.press(Key::F, Modifiers::NONE);
    let r = rig.panel.reroutes().to_vec();
    assert!(
        r.iter().all(|x| x.to == b || x.from == b) && r.iter().all(|x| x.from != a && x.to != a),
        "{r:?}"
    );
    rig.select(b);
    rig.press(Key::F, Modifiers::NONE);
    assert!(rig.panel.reroutes().is_empty(), "all open again");
}

#[test]
fn a_click_on_a_pill_asks_for_the_cards_it_stands_for() {
    let (dir, nodes) = project();
    let mut rig = Rig::open(dir.path(), nodes);
    let node = |key: &str, state, asks, parent: Option<&str>| PlanNode {
        key: key.into(),
        state,
        label: key.into(),
        blocked_by: Vec::new(),
        asks,
        parent: parent.map(str::to_owned),
    };
    rig.panel.set_plan(vec![
        node("run/p", WorkState::InFlight, 0, None),
        node("run/p.1", WorkState::InFlight, 2, Some("run/p")),
        node("run/p.2", WorkState::HeldForUser, 0, Some("run/p")),
    ]);
    rig.panel.view_mut().expect("live").galaxy_mut().frame_all();
    rig.settle();
    eprintln!("{:?} {:?}", rig.panel.marks(), rig.panel.stage_tally());
    let pill = rig
        .panel
        .marks()
        .iter()
        .find(|m| matches!(m.action, MarkAction::Pill(_)))
        .copied()
        .expect("a pill on the folded parent");
    assert!(rig.panel.take_card_request().is_none());
    let at = pill.rect.center();
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    rig.show(vec![Event::PointerMoved(at), button(true)]);
    rig.show(vec![button(false)]);
    let req = rig.panel.take_card_request().expect("a request");
    assert_eq!(req.keys, ["run/p.1", "run/p.2"]);
    assert!(rig.panel.take_card_request().is_none(), "taken once");
}
