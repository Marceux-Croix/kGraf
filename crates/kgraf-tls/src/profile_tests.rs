use super::*;

#[test]
fn the_offered_groups_are_the_approved_groups_in_order() {
    let names: Vec<NamedGroup> = offered_groups().iter().map(|g| g.name()).collect();
    assert_eq!(names, APPROVED_GROUPS);
}

#[test]
fn the_cipher_suites_are_tls13_with_aes_256_first() {
    let suites = cipher_suites();
    assert_eq!(suites.first().map(|s| s.suite()), Some(FIRST_CIPHER_SUITE));
    assert!(suites.iter().all(|s| s.tls13().is_some()), "{suites:?}");
}

#[test]
fn only_groups_with_an_ml_kem_share_count_as_post_quantum() {
    assert!(is_post_quantum(NamedGroup::X25519MLKEM768));
    assert!(is_post_quantum(NamedGroup::MLKEM1024));
    assert!(!is_post_quantum(NamedGroup::X25519));
    assert!(!is_post_quantum(NamedGroup::secp384r1));
    assert!(!is_post_quantum(NamedGroup::secp256r1));
}
