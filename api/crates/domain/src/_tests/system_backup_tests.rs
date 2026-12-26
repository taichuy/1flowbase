use std::collections::BTreeSet;

use time::OffsetDateTime;

use crate::{
    strict_backup_compatibility, ApplicationBuild, ArtifactRebuildability,
    BackupCompatibilityTarget, BackupComponent, BackupComponentDisposition, BackupComponentId,
    BackupComponentKind, BackupComponentRestoreTarget, BackupExcludedDomain, BackupIncompatibility,
    BackupJob, BackupJobId, BackupJobState, BackupJobTransitionError, BackupManifest, BackupSetId,
    BackupSourceIdentity, ContentDigest, KeyFingerprint, MigrationHead, RecoveryJob, RecoveryJobId,
    RecoveryJobState, SYSTEM_BACKUP_CHUNK_SIZE_BYTES, SYSTEM_BACKUP_FORMAT_VERSION,
    SYSTEM_BACKUP_MAX_PARALLEL_STREAMS,
};

fn fingerprint(value: char) -> String {
    std::iter::repeat_n(value, 64).collect()
}

fn postgres_component() -> BackupComponent {
    BackupComponent {
        component_id: BackupComponentId::try_from("postgres/main").unwrap(),
        kind: BackupComponentKind::PostgreSql,
        source_identity: BackupSourceIdentity::try_from("postgres/main").unwrap(),
        content_type: "application/vnd.postgresql.custom-dump".to_owned(),
        size_bytes: 42,
        content_digest: ContentDigest::try_from(fingerprint('a')).unwrap(),
        disposition: BackupComponentDisposition::Embedded,
        rebuildability: ArtifactRebuildability::NotApplicable,
        restore_target: BackupComponentRestoreTarget::PostgreSql,
    }
}

fn manifest() -> BackupManifest {
    BackupManifest::try_new_portable(
        BackupSetId::new(),
        OffsetDateTime::UNIX_EPOCH,
        ApplicationBuild::try_from("git.5f906803").unwrap(),
        MigrationHead::try_from("202608110001").unwrap(),
        KeyFingerprint::try_from(fingerprint('b')).unwrap(),
        KeyFingerprint::try_from(fingerprint('c')).unwrap(),
        "c291cmNlLW1hc3Rlci1rZXk=".to_owned(),
        vec![postgres_component()],
        42,
        ContentDigest::try_from(fingerprint('d')).unwrap(),
    )
    .unwrap()
}

#[test]
fn manifest_freezes_streaming_and_exclusion_contract() {
    let manifest = manifest();

    assert_eq!(manifest.format_version(), SYSTEM_BACKUP_FORMAT_VERSION);
    assert_eq!(manifest.chunk_size_bytes(), SYSTEM_BACKUP_CHUNK_SIZE_BYTES);
    assert_eq!(
        manifest.max_parallel_streams(),
        SYSTEM_BACKUP_MAX_PARALLEL_STREAMS
    );
    assert_eq!(
        manifest.excluded_domains(),
        &BackupExcludedDomain::ALL
            .into_iter()
            .collect::<BTreeSet<_>>()
    );
}

#[test]
fn source_identity_preserves_rebuildable_artifact_coordinates() {
    let identity =
        BackupSourceIdentity::try_from("plugin:capability-plugins/taichuy/fixture_provider@0.1.0")
            .unwrap();
    assert_eq!(
        identity.as_str(),
        "plugin:capability-plugins/taichuy/fixture_provider@0.1.0"
    );
}

#[test]
fn manifest_deserialization_rejects_missing_postgres_and_incomplete_exclusions() {
    let manifest_json = serde_json::to_value(manifest()).unwrap();

    let mut missing_postgres = manifest_json.clone();
    missing_postgres["components"] = serde_json::json!([]);
    missing_postgres["total_size_bytes"] = serde_json::json!(0);
    assert!(serde_json::from_value::<BackupManifest>(missing_postgres).is_err());

    let mut incomplete_exclusions = manifest_json;
    incomplete_exclusions["excluded_domains"] = serde_json::json!(["ephemeral_state"]);
    assert!(serde_json::from_value::<BackupManifest>(incomplete_exclusions).is_err());
}

#[test]
fn non_rebuildable_artifact_must_be_embedded() {
    let mut artifact = postgres_component();
    artifact.component_id = BackupComponentId::try_from("extension/uploaded.demo").unwrap();
    artifact.kind = BackupComponentKind::ExtensionArtifact;
    artifact.restore_target = BackupComponentRestoreTarget::Artifact {
        category: "capability-plugins".to_string(),
        organization: "acme".to_string(),
        artifact_id: "demo".to_string(),
        version: "1.0.0".to_string(),
    };
    artifact.source_identity = BackupSourceIdentity::try_from("extension/uploaded.demo").unwrap();
    artifact.disposition = BackupComponentDisposition::IdentityOnly;
    artifact.rebuildability = ArtifactRebuildability::NonRebuildable;

    assert!(BackupManifest::try_new(
        BackupSetId::new(),
        OffsetDateTime::UNIX_EPOCH,
        ApplicationBuild::try_from("git.5f906803").unwrap(),
        MigrationHead::try_from("202608110001").unwrap(),
        KeyFingerprint::try_from(fingerprint('b')).unwrap(),
        KeyFingerprint::try_from(fingerprint('c')).unwrap(),
        vec![postgres_component(), artifact],
        84,
        ContentDigest::try_from(fingerprint('d')).unwrap(),
    )
    .is_err());
}

#[test]
fn empty_business_object_is_valid_but_empty_postgres_is_not() {
    let mut empty_object = postgres_component();
    empty_object.component_id = BackupComponentId::try_from("object/empty").unwrap();
    empty_object.kind = BackupComponentKind::BusinessObject;
    empty_object.restore_target = BackupComponentRestoreTarget::BusinessObject {
        storage_id: uuid::Uuid::now_v7(),
        object_path: "empty".to_string(),
    };
    empty_object.source_identity = BackupSourceIdentity::try_from("object/empty").unwrap();
    empty_object.size_bytes = 0;
    let valid = BackupManifest::try_new(
        BackupSetId::new(),
        OffsetDateTime::UNIX_EPOCH,
        ApplicationBuild::try_from("git.5f906803").unwrap(),
        MigrationHead::try_from("202608110001").unwrap(),
        KeyFingerprint::try_from(fingerprint('b')).unwrap(),
        KeyFingerprint::try_from(fingerprint('c')).unwrap(),
        vec![postgres_component(), empty_object],
        42,
        ContentDigest::try_from(fingerprint('d')).unwrap(),
    );
    assert!(valid.is_ok());

    let mut empty_postgres = postgres_component();
    empty_postgres.size_bytes = 0;
    assert!(BackupManifest::try_new(
        BackupSetId::new(),
        OffsetDateTime::UNIX_EPOCH,
        ApplicationBuild::try_from("git.5f906803").unwrap(),
        MigrationHead::try_from("202608110001").unwrap(),
        KeyFingerprint::try_from(fingerprint('b')).unwrap(),
        KeyFingerprint::try_from(fingerprint('c')).unwrap(),
        vec![empty_postgres],
        0,
        ContentDigest::try_from(fingerprint('d')).unwrap(),
    )
    .is_err());
}

#[test]
fn backup_job_rejects_skipped_and_post_terminal_transitions() {
    let now = OffsetDateTime::UNIX_EPOCH;
    let mut job = BackupJob::new(BackupJobId::new(), BackupSetId::new(), now);

    assert_eq!(
        job.transition(BackupJobState::Capturing, now, None),
        Err(BackupJobTransitionError::InvalidTransition)
    );
    job.transition(
        BackupJobState::Failed,
        now,
        Some("capture_failed".to_owned()),
    )
    .unwrap();
    assert_eq!(
        job.transition(BackupJobState::Fencing, now, None),
        Err(BackupJobTransitionError::InvalidTransition)
    );
}

#[test]
fn recovery_job_requires_safety_backup_before_restoring_path() {
    let now = OffsetDateTime::UNIX_EPOCH;
    let mut job = RecoveryJob::new(RecoveryJobId::new(), BackupSetId::new(), now);

    job.transition(RecoveryJobState::AwaitingConfirmation, now, None)
        .unwrap();
    job.transition(RecoveryJobState::SafetyBackup, now, None)
        .unwrap();
    assert!(job
        .transition(RecoveryJobState::Fencing, now, None)
        .is_err());
    assert!(job.safety_backup_set_id().is_none());
    job.record_safety_backup(BackupSetId::new()).unwrap();
    job.transition(RecoveryJobState::Fencing, now, None)
        .unwrap();
}

#[test]
fn compatibility_allows_a_different_source_build_on_a_supported_migration_path() {
    let manifest = manifest();
    let result = strict_backup_compatibility(
        &manifest,
        &BackupCompatibilityTarget {
            format_version: SYSTEM_BACKUP_FORMAT_VERSION,
            application_build: ApplicationBuild::try_from("git.other").unwrap(),
            migration_head: MigrationHead::try_from("202608120001").unwrap(),
            supported_source_migration_heads: [manifest.migration_head().clone()]
                .into_iter()
                .collect(),
            master_key_fingerprint: manifest.master_key_fingerprint().clone(),
        },
    );

    assert_eq!(result, Ok(()));
}

#[test]
fn portable_backup_compatibility_ignores_a_different_target_master_key() {
    let manifest = manifest();
    let result = strict_backup_compatibility(
        &manifest,
        &BackupCompatibilityTarget {
            format_version: SYSTEM_BACKUP_FORMAT_VERSION,
            application_build: ApplicationBuild::try_from("v99.0.0").unwrap(),
            migration_head: MigrationHead::try_from("202608120001").unwrap(),
            supported_source_migration_heads: [manifest.migration_head().clone()]
                .into_iter()
                .collect(),
            master_key_fingerprint: KeyFingerprint::try_from(fingerprint('e')).unwrap(),
        },
    );

    assert_eq!(result, Ok(()));
}

#[test]
fn compatibility_rejects_an_unknown_source_migration_path() {
    let manifest = manifest();
    let result = strict_backup_compatibility(
        &manifest,
        &BackupCompatibilityTarget {
            format_version: SYSTEM_BACKUP_FORMAT_VERSION,
            application_build: ApplicationBuild::try_from("git.other").unwrap(),
            migration_head: MigrationHead::try_from("202608120001").unwrap(),
            supported_source_migration_heads: [MigrationHead::try_from("other.path").unwrap()]
                .into_iter()
                .collect(),
            master_key_fingerprint: manifest.master_key_fingerprint().clone(),
        },
    );

    assert_eq!(result, Err(vec![BackupIncompatibility::MigrationHead]));
}

#[test]
fn backup_strings_parse_like_try_from_for_each_validator() {
    use crate::ManifestAuthenticationTag;

    for value in ["postgres/main", "db@host:5432", "0123456789abcdef", ""] {
        assert_eq!(
            value.parse::<BackupComponentId>(),
            BackupComponentId::try_from(value)
        );
        assert_eq!(
            value.parse::<BackupSourceIdentity>(),
            BackupSourceIdentity::try_from(value)
        );
        assert_eq!(
            value.parse::<ApplicationBuild>(),
            ApplicationBuild::try_from(value)
        );
        assert_eq!(
            value.parse::<MigrationHead>(),
            MigrationHead::try_from(value)
        );
        assert_eq!(
            value.parse::<ContentDigest>(),
            ContentDigest::try_from(value)
        );
        assert_eq!(
            value.parse::<KeyFingerprint>(),
            KeyFingerprint::try_from(value)
        );
        assert_eq!(
            value.parse::<ManifestAuthenticationTag>(),
            ManifestAuthenticationTag::try_from(value)
        );
    }
}
