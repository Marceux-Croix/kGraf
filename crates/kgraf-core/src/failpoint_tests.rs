use super::*;

#[test]
fn an_unarmed_point_passes() {
    assert_eq!(check("core.test.unarmed", "s"), Ok(()));
}

#[test]
fn an_armed_point_fires_once_for_its_scope_only() {
    let armed = arm("core.test.once", "s1");
    assert_eq!(check("core.test.once", "s2"), Ok(()), "another scope");
    assert!(!armed.fired());
    assert_eq!(
        check("core.test.once", "s1"),
        Err(Fault {
            name: "core.test.once"
        })
    );
    assert!(armed.fired());
    assert_eq!(
        check("core.test.once", "s1"),
        Ok(()),
        "disarmed after firing"
    );
    assert_eq!(fired("core.test.once", "s1"), 1);
}

#[test]
fn dropping_the_guard_disarms_the_point() {
    drop(arm("core.test.drop", "s"));
    assert_eq!(check("core.test.drop", "s"), Ok(()));
}

#[test]
fn a_fault_names_its_point() {
    let e = Fault { name: "x.y" };
    assert_eq!(e.to_string(), "injected fault at failpoint `x.y`");
}
