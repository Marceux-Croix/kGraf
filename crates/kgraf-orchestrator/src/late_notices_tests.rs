use super::*;

#[test]
fn a_posted_notice_is_taken_once_and_its_slot_closes() {
    let late = LateNotices::new();
    let slot = late.expect("unfinished".into());
    assert_eq!(late.pending(), 1);
    assert!(late.take_arrived().is_empty());
    slot.post("done".into());
    assert_eq!(late.pending(), 0);
    assert_eq!(late.take_arrived(), vec!["done".to_owned()]);
    assert!(late.take_arrived().is_empty());
}

#[test]
fn at_close_an_open_slot_is_said_with_its_unfinished_sentence_and_a_late_post_is_dropped() {
    let late = LateNotices::new();
    let open = late.expect("not checked: the run ended first".into());
    let done = late.expect("never said".into());
    done.post("checked".into());
    let said = late.close();
    assert_eq!(
        said,
        vec![
            "checked".to_owned(),
            "not checked: the run ended first".to_owned()
        ]
    );
    open.post("too late".into());
    late.post_now("also too late".into());
    assert!(late.take_arrived().is_empty());
    assert!(late.close().is_empty());
}

#[test]
fn a_post_from_another_thread_arrives() {
    let late = LateNotices::new();
    let slot = late.expect("u".into());
    std::thread::spawn(move || slot.post("from a thread".into()))
        .join()
        .expect("join");
    assert_eq!(late.take_arrived(), vec!["from a thread".to_owned()]);
}
