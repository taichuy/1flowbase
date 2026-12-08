use super::*;
use PluginArtifactInstanceStatus as A;
use PluginDesiredState as D;
use PluginFaultDomain as F;
use PluginQuarantineReasonCode as R;
use PluginRuntimeStatus as S;

#[test]
fn canonical_faults_round_trip_and_obey_state_precedence() {
    let diagnosis = PluginFaultDiagnosis {
        fault_domain: F::Graph,
        reason_code: R::DependencyMissing,
        detail: Some("provider:例".into()),
    };
    let encoded = diagnosis.encode_last_error();
    assert_eq!(encoded, "plugin_fault:graph:dependency_missing:provider:例");
    for (desired, artifact, runtime, expected) in [
        (
            D::ActiveRequested,
            A::Missing,
            S::LoadFailed,
            Some(diagnosis.clone()),
        ),
        (D::Disabled, A::Missing, S::LoadFailed, None),
        (D::ActiveRequested, A::Ready, S::Active, None),
    ] {
        assert_eq!(
            PluginFaultDiagnosis::from_artifact_state(desired, artifact, runtime, Some(&encoded)),
            expected
        );
    }
}

#[test]
fn legacy_tokens_are_exact_and_precede_status_fallback() {
    for (token, domain, reason) in [
        ("artifact_missing", F::Node, R::ArtifactMissing),
        ("artifact_marker_missing", F::Node, R::ArtifactMissing),
        ("local_version_outdated", F::Node, R::ArtifactOutdated),
        ("plugin_id_mismatch", F::Contract, R::ArtifactMismatched),
        ("manifest_invalid", F::Contract, R::ManifestIncompatible),
        ("manifest_missing", F::Node, R::ArtifactCorrupted),
        ("artifact_marker_corrupted", F::Node, R::ArtifactCorrupted),
        ("checksum_mismatch", F::Node, R::ArtifactCorrupted),
        ("checksum_missing", F::Node, R::ArtifactCorrupted),
        (
            "manifest_fingerprint_mismatch",
            F::Node,
            R::ArtifactCorrupted,
        ),
        ("not_manifest_invalid", F::Node, R::RuntimeActivationFailed),
    ] {
        let d = PluginFaultDiagnosis::from_artifact_state(
            D::ActiveRequested,
            A::Ready,
            S::LoadFailed,
            Some(token),
        )
        .unwrap();
        assert_eq!((d.fault_domain, d.reason_code), (domain, reason), "{token}");
    }
    assert!(PluginFaultDiagnosis::from_artifact_state(
        D::PendingRestart,
        A::Ready,
        S::Inactive,
        None
    )
    .is_none());
    assert!(PluginFaultDiagnosis::from_artifact_state(
        D::ActiveRequested,
        A::Ready,
        S::Active,
        Some("checksum_missing")
    )
    .is_some());
}

#[test]
fn status_only_and_unknown_errors_do_not_invent_a_manifest_fault() {
    for (artifact, domain, reason) in [
        (A::Missing, F::Node, R::ArtifactMissing),
        (A::Outdated, F::Node, R::ArtifactOutdated),
        (A::Mismatched, F::Contract, R::ArtifactMismatched),
        (A::Corrupted, F::Node, R::ArtifactCorrupted),
        (A::LoadFailed, F::Node, R::RuntimeActivationFailed),
    ] {
        for error in [None, Some("plugin_fault:typo:manifest_incompatible")] {
            let diagnosis = PluginFaultDiagnosis::from_artifact_state(
                D::ActiveRequested,
                artifact,
                S::Inactive,
                error,
            )
            .unwrap();
            assert_eq!(
                (diagnosis.fault_domain, diagnosis.reason_code),
                (domain, reason)
            );
        }
    }
}
