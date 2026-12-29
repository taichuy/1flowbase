use extension_package_runtime::{parse_plugin_manifest, PluginManifestV1};
use serde_json::{json, Value};

const MANIFEST: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../test-fixtures/conformance-echo/manifest.json"
));

#[test]
fn manifest_rejects_unknown_fields_at_each_boundary() {
    parse_plugin_manifest(MANIFEST).unwrap();
    for path in [
        "",
        "/permissions",
        "/runtime",
        "/managed/module/contributions/0",
        "/managed/execution_bindings/0",
    ] {
        let mut value: Value = serde_json::from_str(MANIFEST).unwrap();
        value.pointer_mut(path).unwrap()["unexpected_authority"] = json!(true);
        let error = serde_json::from_value::<PluginManifestV1>(value.clone()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("unknown field `unexpected_authority`"),
            "{path}: {error}"
        );
        assert!(parse_plugin_manifest(&value.to_string()).is_err(), "{path}");
    }
}

#[cfg(unix)]
mod worker {
    use super::*;
    use crate::managed_worker::{LoadedManagedBinding, ManagedWorkers};
    use extension_contracts::extension_bus::*;
    use runtime_core::runtime_backend::{
        RuntimeExecutionPrincipal, RuntimeManagedCapabilityRequest,
    };
    use std::{fs, path::PathBuf, time::Duration};

    const ECHO: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-fixtures/conformance-echo/echo.py"
    ));
    struct Package(PathBuf);
    impl Drop for Package {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    impl Package {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "conformance-echo-{}-{}",
                std::process::id(),
                time::OffsetDateTime::now_utc().unix_timestamp_nanos()
            ));
            fs::create_dir(&dir).unwrap();
            let package = Self(dir);
            crate::_tests::write_executable_fixture(&package.0.join("echo.py"), ECHO, 0o700);
            package
        }
        fn mount(&self, workers: &mut ManagedWorkers, raw: &str) -> ManagedExecutionHandle {
            let manifest = parse_plugin_manifest(raw).unwrap();
            let managed = manifest.managed.as_ref().unwrap();
            let op = &managed.execution_bindings[0];
            let identity = ManagedExecutionIdentity::new(
                ManagedInstallationId::new(manifest.plugin_code().unwrap()).unwrap(),
                ManagedWorkspaceId::new("system").unwrap(),
                op.contribution_id.clone(),
                ManagedArtifactFingerprint::from_bytes(raw.as_bytes()),
                managed
                    .execution_binding_fingerprint(&op.contribution_id)
                    .unwrap(),
            );
            workers
                .mount(
                    identity,
                    LoadedManagedBinding {
                        plugin_id: manifest.versioned_plugin_id().unwrap(),
                        plugin_code: manifest.plugin_code().unwrap().to_owned(),
                        publisher_namespace: manifest.publisher_namespace,
                        plugin_version: manifest.version,
                        protocol: op.runtime.protocol.clone(),
                        runtime_executable: self.0.join(&op.runtime.entry),
                        executable_fingerprint: ManagedArtifactFingerprint::from_bytes(ECHO),
                        execution_mode: op.execution_mode,
                        limits: op.runtime.limits.clone(),
                        handler: op.handler.clone(),
                        worker_idle_timeout_ms: None,
                        worker_retention: false,
                        actor_workspace_scope: false,
                        interface_protocol: None,
                        contribution: managed.module.contributions[0].clone(),
                    },
                )
                .unwrap()
        }
    }
    fn request(handle: &ManagedExecutionHandle) -> RuntimeManagedCapabilityRequest {
        RuntimeManagedCapabilityRequest {
            handle: handle.clone(),
            principal: RuntimeExecutionPrincipal {
                authentication_exchange: None,
                record_permissions: None,
                caller: None,
                workspace_id: "system".into(),
                actor_id: None,
                deadline_unix_ms: (time::OffsetDateTime::now_utc().unix_timestamp_nanos()
                    / 1_000_000) as i64
                    + 10000,
            },
            config_payload: json!({}),
            input_payload: json!({"message":"round-trip"}),
            duplex: None,
        }
    }
    #[tokio::test]
    async fn identity_substitution_preserves_echo() {
        let package = Package::new();
        let mut workers = ManagedWorkers::default();
        let renamed = MANIFEST
            .replace("conformance-echo", "renamed-echo")
            .replace("acme", "independent");
        for raw in [MANIFEST, &renamed] {
            let handle = package.mount(&mut workers, raw);
            let output = workers.execute(request(&handle)).unwrap().await.unwrap();
            assert_eq!(output, json!({"message":"round-trip", "present":[]}));
        }
    }
    #[tokio::test]
    async fn canaries_are_absent_in_child() {
        const KEYS: [&str; 3] = [
            "FLOWBASE_CANARY_SECRET",
            "DATABASE_URL",
            "API_PROVIDER_SECRET_MASTER_KEY",
        ];
        // Isolate the parent environment from parallel tests. An empty test selection must fail.
        const MARKER: &str = "FLOWBASE_CONFORMANCE_ECHO_PARENT";
        if std::env::var_os(MARKER).is_none() {
            let (_, module) = module_path!().split_once("::").unwrap();
            let name = format!("{module}::canaries_are_absent_in_child");
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &name, "--nocapture"])
                .env(MARKER, "yes")
                .envs(KEYS.map(|key| (key, "canary")))
                .output()
                .unwrap();
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("echo-isolated"),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        for key in KEYS {
            assert!(std::env::var(key).as_deref() == Ok("canary"), "{key}");
        }
        let package = Package::new();
        let mut workers = ManagedWorkers::default();
        let handle = package.mount(&mut workers, MANIFEST);
        let output = workers.execute(request(&handle)).unwrap().await.unwrap();
        assert_eq!(output, json!({"message":"round-trip", "present":[]}));
        println!("echo-isolated");
    }
    #[tokio::test]
    async fn cancellation_disable_uninstall_and_remount_fence_old_handle() {
        let package = Package::new();
        let mut workers = ManagedWorkers::default();
        let old = package.mount(&mut workers, MANIFEST);
        let (_input, receiver) = tokio::sync::mpsc::channel(1);
        let (events, mut output) = tokio::sync::mpsc::channel(1);
        let mut live = request(&old);
        live.input_payload = json!({"message":"hold-until-cancel"});
        live.duplex = Some(runtime_core::runtime_backend::RuntimeManagedDuplex {
            input: std::sync::Arc::new(tokio::sync::Mutex::new(receiver)),
            events,
        });
        let stream = tokio::spawn(workers.execute(live).unwrap());
        // Keep the first event unacknowledged: drain must cancel even a blocked worker.
        let event = tokio::time::timeout(Duration::from_secs(5), output.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(!stream.is_finished());
        let drain = workers.drain(std::slice::from_ref(&old)).unwrap();
        assert!(workers.execute(request(&old)).is_err());
        tokio::time::timeout(Duration::from_secs(5), drain.wait_drained())
            .await
            .unwrap()
            .unwrap();
        assert!(stream.await.unwrap().is_err());
        drop(event);
        let scope = workers.unmount(&old).unwrap();
        drop(drain);
        assert!(workers.execute(request(&old)).is_err());
        scope.dispose().await.unwrap();
        workers.finish_unmount(&old);
        assert!(!workers.has_identity(old.identity()));
        assert!(workers.execute(request(&old)).is_err());
        let new = package.mount(&mut workers, MANIFEST);
        assert_ne!(old.generation(), new.generation());
        assert!(workers.execute(request(&old)).is_err());
        assert_eq!(
            workers.execute(request(&new)).unwrap().await.unwrap()["message"],
            "round-trip"
        );
    }
}
