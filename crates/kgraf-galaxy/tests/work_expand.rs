//! Expanding a work node places its children around it and moves no other node
//! (through the real model, galaxy and fold; the mechanism, not the setting).

use kgraf_galaxy::fold::Toggle;
use kgraf_galaxy::work_layout::CHILD_GAP;
use kgraf_galaxy::{Chunks, Galaxy, PlanNode, ProjectModel, RenderBudget, WorkState};
use kgraf_graph::snapshot::GraphSnapshot;

fn gpu() -> (wgpu::Device, wgpu::Queue) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..wgpu::InstanceDescriptor::new_without_display_handle_from_env()
    });
    let mut adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    assert!(!adapters.is_empty(), "no graphics adapter found");
    adapters.sort_by_key(|a| match a.get_info().device_type {
        wgpu::DeviceType::Cpu => 0,
        wgpu::DeviceType::DiscreteGpu => 1,
        _ => 2,
    });
    let adapter = adapters.remove(0);
    let required_limits = wgpu::Limits::default().using_resolution(adapter.limits());
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits,
        ..Default::default()
    }))
    .expect("device")
}

fn work(key: &str, parent: Option<&str>) -> PlanNode {
    PlanNode {
        key: key.into(),
        state: WorkState::Planned,
        label: key.into(),
        blocked_by: Vec::new(),
        asks: 0,
        parent: parent.map(str::to_owned),
    }
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn bits(p: [f32; 3]) -> [u32; 3] {
    p.map(f32::to_bits)
}

#[test]
fn expanding_places_children_around_the_parent_and_moves_nothing_else() {
    let (device, _q) = gpu();
    let (mut model, scene) = ProjectModel::build(&GraphSnapshot::default()).expect("build");
    let mut g = Galaxy::new(&device, scene, RenderBudget::Gpu);
    let mut plan = vec![
        work("work:a", None),
        work("work:b", None),
        work("work:b/x", Some("work:b")),
    ];
    for i in 0..6 {
        plan.push(work(&format!("work:a/c{i}"), Some("work:a")));
    }
    model.set_plan(&mut g, &plan).expect("plan");
    let mut chunks = Chunks::default();
    chunks.refresh(&model, &mut g, false);

    let parent = model.task_slot("work:a").expect("parent");
    let kids: Vec<u32> = (0..6)
        .map(|i| model.task_slot(&format!("work:a/c{i}")).expect("child"))
        .collect();
    let all: Vec<u32> = (0..g.scene().nodes().len() as u32)
        .filter(|&s| g.scene().is_alive(s))
        .collect();
    let before: Vec<[u32; 3]> = all
        .iter()
        .map(|&s| bits(g.scene().nodes()[s as usize].position))
        .collect();

    chunks.toggle(&model, &mut g, Toggle::Expand(parent));
    let pp = g.scene().nodes()[parent as usize].position;
    for (n, &s) in kids.iter().enumerate() {
        assert!(g.is_drawn(s));
        let p = g.scene().nodes()[s as usize].position;
        assert!(dist(p, pp) >= CHILD_GAP, "clear of the parent");
        assert!(dist(p, pp) < 10.0 * CHILD_GAP, "near the parent");
        for &t in &kids[n + 1..] {
            assert!(dist(p, g.scene().nodes()[t as usize].position) >= CHILD_GAP - 0.01);
        }
    }
    for (&s, b) in all.iter().zip(&before) {
        if !kids.contains(&s) {
            assert_eq!(&bits(g.scene().nodes()[s as usize].position), b, "slot {s}");
        }
    }

    chunks.toggle(&model, &mut g, Toggle::Collapse(parent));
    for (&s, b) in all.iter().zip(&before) {
        assert_eq!(
            &bits(g.scene().nodes()[s as usize].position),
            b,
            "restored {s}"
        );
    }
}
