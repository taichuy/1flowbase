use super::*;

#[test]
fn bundled_approval_requires_verified_provenance_root_and_exact_receipt() {
    let warnings = vec!["bundled_allowlist:bin/core:sha256:abc".to_owned()];
    let receipt = json!({"risk_override":{"reason":"approved", "acknowledged_warnings":warnings}});
    let check = |trust: &str, signature: &str, root: bool, detail: &serde_json::Value| {
        admit_bundled_subprocesses(&warnings, trust, Some(signature), root, detail)
    };
    assert!(check("verified_official", "verified", true, &receipt).is_ok());
    assert!(check("verified_official", "unsigned", true, &receipt).is_err());
    assert!(check("unverified", "verified", true, &receipt).is_err());
    assert!(check("verified_official", "verified", false, &receipt).is_err());
    assert!(check("verified_official", "verified", true, &json!({})).is_err());
    let mut stale = receipt.clone();
    stale["risk_override"]["acknowledged_warnings"][0] =
        json!("bundled_allowlist:bin/core:sha256:old");
    assert!(check("verified_official", "verified", true, &stale).is_err());
    let mut blank = receipt;
    blank["risk_override"]["reason"] = json!(" ");
    assert!(check("verified_official", "verified", true, &blank).is_err());
    assert!(admit_bundled_subprocesses(&[], "unverified", None, false, &json!({})).is_ok());
}
