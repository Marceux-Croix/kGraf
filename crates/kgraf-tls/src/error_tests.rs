use super::*;
use kgraf_diag::DiagCode;

/// Every code the enum names is a glossary entry of this crate.
#[test]
fn every_tls_error_code_is_a_glossary_entry_of_kgraf_tls() {
    assert_eq!(
        kgraf_diag::unlisted_codes(TlsError::DIAG_CODES, "kgraf-tls"),
        Vec::<String>::new()
    );
}

#[test]
fn each_refusal_has_its_own_code() {
    let err = TlsError::GroupNotApproved {
        group: "secp256r1".into(),
    };
    assert_eq!(err.diag_code(), "KG-2102");
    assert_eq!(err.diag_component(), "kgraf-tls");
}
