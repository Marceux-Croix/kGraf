use super::*;

fn strength(backend: Backend, gaps: &'static str) -> IsolationStrength {
    IsolationStrength {
        backend,
        writes_confined: true,
        reads: ReadConfinement::AllowList,
        unix_sockets_confined: true,
        network_deniable: true,
        gitlink_protected: true,
        git_config_freezable: true,
        gaps,
    }
}

fn joined(v: &SandboxView) -> String {
    v.texts().join("\n")
}

#[test]
fn a_gap_the_backend_reports_reaches_the_drawn_text() {
    let s = strength(Backend::LinuxLandlock, "fake-gap-xyzzy is not stopped");
    let v = SandboxView::from_strength(&s);
    assert_eq!(v.state, State::Partial);
    assert!(joined(&v).contains("fake-gap-xyzzy is not stopped"));
}

#[test]
fn a_flag_that_is_false_reads_not_confined() {
    let mut s = strength(Backend::LinuxLandlock, "");
    s.network_deniable = false;
    let v = SandboxView::from_strength(&s);
    assert_eq!(v.state, State::Partial);
    assert!(v.areas.iter().any(|a| a == "Network: not confined"));
}

#[test]
fn only_a_fully_confined_report_with_no_gap_is_confined() {
    let v = SandboxView::from_strength(&strength(Backend::MacosSeatbelt, ""));
    assert_eq!(v.state, State::Confined);
    assert_eq!(v.name, "macOS Seatbelt");
    assert!(v.warning.is_none());
}

#[test]
fn the_windows_dns_warning_shows_for_both_windows_backends_only() {
    for b in [Backend::WindowsRestrictedToken, Backend::WindowsSandboxUser] {
        let v = SandboxView::from_strength(&strength(b, "x"));
        assert!(joined(&v).contains("DNS lookups are not confined"), "{b:?}");
    }
    for b in [Backend::MacosSeatbelt, Backend::LinuxLandlock] {
        let v = SandboxView::from_strength(&strength(b, "x"));
        assert!(!joined(&v).contains("DNS"), "{b:?}");
    }
}

#[test]
fn a_backend_that_cannot_report_says_so_and_is_not_confined() {
    let err = SandboxError::Unsupported {
        platform: "plan9",
        reason: "no backend here",
    };
    let v = SandboxView::from_report(&Err(err));
    assert_eq!(v.state, State::Unavailable);
    assert!(joined(&v).contains("no backend here"));
    assert!(v.areas.is_empty());
}

#[test]
fn the_current_machine_view_matches_the_backend_report() {
    let v = SandboxView::current();
    assert_eq!(
        v,
        SandboxView::from_report(&kgraf_sandbox::platform_isolation())
    );
}

#[test]
fn drawing_the_view_does_not_panic() {
    let ctx = egui::Context::default();
    let p = Palette::dark();
    let v = SandboxView::from_strength(&strength(Backend::WindowsSandboxUser, "gap"));
    theme::install(
        &ctx,
        crate::settings::Appearance::Dark,
        kgraf_core::palette::Vision::default(),
    );
    // Font definitions apply from the next pass.
    for _ in 0..2 {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| draw(ui, &p, &v));
        out.textures_delta.clear();
    }
}
