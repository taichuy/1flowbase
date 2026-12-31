//! Real process fixture and minimal author example for Root #2007 AC-003/004.
//! Build once with `cargo build -p runtime-extension-sdk --example managed_hook_worker`.
use runtime_extension_sdk::ManagedHookOutcome;
use std::io::{Read, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut raw = Vec::new();
    std::io::stdin()
        .take((extension_contracts::MANAGED_INTERFACE_MAX_REQUEST_BYTES + 1) as u64)
        .read_to_end(&mut raw)?;
    let protocol: serde_json::Value = serde_json::from_slice(&raw)?;
    match protocol["protocol"].as_str() {
        Some(extension_contracts::MANAGED_INTERFACE_PROTOCOL_V1) => serve_interface(&raw),
        Some(extension_contracts::MANAGED_INTERFACE_PROTOCOL_V2) => serve_reference(&raw),
        Some(extension_contracts::MANAGED_HOOK_PROTOCOL_V1) => serve_legacy_veto(&raw),
        _ => Err("unsupported explicit fixture protocol".into()),
    }
}

fn serve_interface(raw: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    use extension_contracts::{
        HookPhase, ManagedInterfaceHostFrame, MANAGED_INTERFACE_PROTOCOL_V1,
    };
    let request: ManagedInterfaceHostFrame = serde_json::from_slice(raw)?;
    let executable = std::env::current_exe()?;
    if request.handler.starts_with("trace.") {
        let mut trace = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(executable.with_extension("trace"))?;
        serde_json::to_writer(&mut trace, &request)?;
        trace.write_all(b"\n")?;
    }
    if let Some(attack) = request.handler.strip_prefix("attack.") {
        let mut response = serde_json::json!({"protocol":MANAGED_INTERFACE_PROTOCOL_V1,
            "call_id":request.call_id,"phase":request.input.phase(),"outcome":{"decision":"observed"}});
        match attack {
            "identity" => response["actor_id"] = serde_json::json!("forged"),
            "patch" | "observed_patch" => {
                response["outcome"]["patch"] = serde_json::json!({"code":"forged"})
            }
            "correlation" => response["call_id"] = serde_json::json!("forged"),
            "observer_deny" => {
                response["outcome"] =
                    serde_json::json!({"decision":"deny","classification":"denied"})
            }
            "flood" => {
                std::io::stdout().write_all(&vec![
                    b'x';
                    extension_contracts::MANAGED_INTERFACE_MAX_FRAME_BYTES
                        + 1
                ])?;
                std::io::stdout().flush()?;
                std::thread::sleep(std::time::Duration::from_secs(30));
                return Ok(());
            }
            "phase" => response["phase"] = serde_json::json!("authorization"),
            _ => return Err("unknown interface fixture attack".into()),
        }
        serde_json::to_writer(std::io::stdout(), &response)?;
        return Ok(());
    }
    runtime_extension_sdk::serve_managed_interface_hook(raw, std::io::stdout().lock(), |frame| {
        let phase = frame
            .handler
            .strip_prefix("trace.")
            .unwrap_or(&frame.handler);
        let mode = std::fs::read_to_string(executable.with_extension("mode")).unwrap_or_default();
        if mode.trim() == format!("deny.{phase}") {
            return ManagedHookOutcome::Deny {
                classification: "fixture.denied".into(),
            };
        }
        if mode.trim() == format!("fail.{phase}") {
            return ManagedHookOutcome::Failed {
                classification: "fixture.failed".into(),
            };
        }
        if frame.handler == "sleep" || mode.trim() == format!("timeout.{phase}") {
            std::fs::write(
                executable.with_extension("pid"),
                std::process::id().to_string(),
            )
            .unwrap();
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
        if mode.trim() == format!("barrier.{phase}") {
            std::fs::write(executable.with_extension("started"), "started").unwrap();
            while !executable.with_extension("release").is_file() {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        if frame.handler == "crash" {
            std::process::exit(7);
        }
        if frame.handler == "verify_context" {
            let context = &frame.context;
            assert_eq!(context.invocation.invocation_id, "invocation-1");
            assert_eq!(context.invocation.registry_fingerprint, "registry-g1");
            assert_eq!(context.invocation.graph_fingerprint, "graph-g1");
            assert_eq!(context.invocation.authority_revision, 7);
            assert_eq!(
                context.execution_identity.workspace_id().as_str(),
                "workspace-1"
            );
            assert_eq!(
                context.execution_identity.installation_id().as_str(),
                "installation-1"
            );
            assert_eq!(
                context.execution_identity.artifact_fingerprint(),
                &extension_contracts::ManagedArtifactFingerprint::from_bytes(b"artifact-1")
            );
            assert_eq!(
                context.execution_identity.binding_fingerprint(),
                &extension_contracts::ManagedBindingFingerprint::from_bytes(b"binding-1")
            );
            assert_eq!(context.actor_id.as_deref(), Some("actor-1"));
            assert!(context.generation.get() > 0);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64;
            assert!(context.deadline_unix_ms > now);
            assert!(frame.call_id.starts_with("hook-"));
        }
        if let extension_contracts::ManagedInterfaceInput::Admission { input } = &frame.input {
            if input.value == "identify" {
                return ManagedHookOutcome::Deny {
                    classification: format!("fixture.{}", frame.handler),
                };
            }
            if input.value == "denied" {
                return ManagedHookOutcome::Deny {
                    classification: "fixture.denied".into(),
                };
            }
            if input.value == "fixture_barrier" {
                std::fs::write(executable.with_extension("started"), "started").unwrap();
                while !executable.with_extension("release").is_file() {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        }
        match frame.input.phase() {
            HookPhase::Authorization | HookPhase::Admission => ManagedHookOutcome::Continue,
            _ => ManagedHookOutcome::Observed,
        }
    })?;
    Ok(())
}

fn serve_reference(raw: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    use extension_contracts::{
        HookPhase, ManagedInterfaceReferenceHostFrame, MANAGED_INTERFACE_PROTOCOL_V2,
    };
    let request: ManagedInterfaceReferenceHostFrame = serde_json::from_slice(raw)?;
    let executable = std::env::current_exe()?;
    if request.handler.starts_with("trace.") {
        let mut trace = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(executable.with_extension("trace"))?;
        serde_json::to_writer(&mut trace, &request)?;
        trace.write_all(b"\n")?;
        let mut pids = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(executable.with_extension("pids"))?;
        writeln!(pids, "{}", std::process::id())?;
    }
    if let Some(attack) = request.handler.strip_prefix("attack.") {
        let mut response = serde_json::json!({"protocol":MANAGED_INTERFACE_PROTOCOL_V2,
            "call_id":request.call_id,"phase":request.input.phase(),"outcome":{"decision":"observed"}});
        match attack {
            "identity" => response["actor_id"] = serde_json::json!("forged"),
            "patch" | "observed_patch" => {
                response["outcome"]["patch"] = serde_json::json!({"code":"forged"})
            }
            "correlation" => response["call_id"] = serde_json::json!("forged"),
            "observer_deny" => {
                response["outcome"] =
                    serde_json::json!({"decision":"deny","classification":"denied"})
            }
            "phase" => response["phase"] = serde_json::json!("authorization"),
            "protocol" => {
                response["protocol"] =
                    serde_json::json!(extension_contracts::MANAGED_INTERFACE_PROTOCOL_V1)
            }
            "fingerprint" => response["schema_fingerprint"] = serde_json::json!("forged"),
            "flood" => {
                std::io::stdout().write_all(&vec![
                    b'x';
                    extension_contracts::MANAGED_INTERFACE_MAX_REPLY_BYTES
                        + 1
                ])?;
                return Ok(());
            }
            _ => return Err("unknown interface fixture attack".into()),
        }
        serde_json::to_writer(std::io::stdout(), &response)?;
        return Ok(());
    }
    runtime_extension_sdk::serve_managed_interface_reference_hook(
        raw,
        std::io::stdout().lock(),
        |frame| {
            let phase = frame
                .handler
                .strip_prefix("trace.")
                .unwrap_or(&frame.handler);
            let mode =
                std::fs::read_to_string(executable.with_extension("mode")).unwrap_or_default();
            if mode.trim() == format!("deny.{phase}") {
                return ManagedHookOutcome::Deny {
                    classification: "fixture.denied".into(),
                };
            }
            if mode.trim() == format!("fail.{phase}") {
                return ManagedHookOutcome::Failed {
                    classification: "fixture.failed".into(),
                };
            }
            if frame.handler == "sleep" || mode.trim() == format!("timeout.{phase}") {
                std::fs::write(
                    executable.with_extension("pid"),
                    std::process::id().to_string(),
                )
                .unwrap();
                std::thread::sleep(std::time::Duration::from_secs(30));
            }
            if mode.trim() == format!("barrier.{phase}") {
                std::fs::write(executable.with_extension("started"), "started").unwrap();
                while !executable.with_extension("release").is_file() {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
            if frame.handler == "crash" {
                std::process::exit(7);
            }
            match frame.input.phase() {
                HookPhase::Authorization | HookPhase::Admission => ManagedHookOutcome::Continue,
                _ => ManagedHookOutcome::Observed,
            }
        },
    )?;
    Ok(())
}

fn serve_legacy_veto(raw: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    use extension_contracts::{
        ManagedCreateHookInput, ManagedHookHostFrame, ManagedHookWorkerFrame,
    };
    let request: ManagedHookHostFrame = serde_json::from_slice(raw)?;
    request.validate()?;
    if request.handler != "veto.before"
        || !matches!(request.input, ManagedCreateHookInput::Before { .. })
    {
        return Err("expected legacy Before invocation".into());
    }
    let response = ManagedHookWorkerFrame {
        protocol: request.protocol.clone(),
        call_id: request.call_id.clone(),
        phase: request.input.phase(),
        outcome: ManagedHookOutcome::Deny {
            classification: "fixture.legacy_veto".into(),
        },
    };
    response.validate_for(&request)?;
    std::fs::write(std::env::current_exe()?.with_extension("trace"), raw)?;
    serde_json::to_writer(std::io::stdout().lock(), &response)?;
    Ok(())
}
