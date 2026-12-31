use super::*;

#[test]
fn bundled_approval_requires_root_and_exact_receipt() {
    let warnings = vec!["bundled_allowlist:bin/core:sha256:abc".to_owned()];
    let receipt = json!({"risk_override":{"reason":"approved", "acknowledged_warnings":warnings}});
    let check =
        |root, detail: &serde_json::Value| admit_bundled_subprocesses(&warnings, root, detail);
    assert!(check(true, &receipt).is_ok());
    assert!(check(false, &receipt).is_err());
    assert!(check(true, &json!({})).is_err());
    let mut stale = receipt.clone();
    stale["risk_override"]["acknowledged_warnings"][0] =
        json!("bundled_allowlist:bin/core:sha256:old");
    assert!(check(true, &stale).is_err());
    let mut blank = receipt;
    blank["risk_override"]["reason"] = json!(" ");
    assert!(check(true, &blank).is_err());
    assert!(admit_bundled_subprocesses(&[], false, &json!({})).is_ok());
}
