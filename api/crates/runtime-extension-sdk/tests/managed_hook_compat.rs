//! v0.6.16/17 plugin source and wire contract, independent of SDK-private modules.
use runtime_extension_sdk::{
    serve_managed_hook, ManagedCreateHookInput, ManagedCreateView, ManagedHookHostFrame,
    ManagedHookOutcome, ManagedHookTerminal,
};
use serde_json::{json, Value};

fn plugin(frame: &ManagedHookHostFrame) -> ManagedHookOutcome {
    match &frame.input {
        ManagedCreateHookInput::Before { create } => {
            let ManagedCreateView {
                code,
                template_provider,
                template_code,
                template_version,
            } = create;
            assert_eq!(
                (
                    code.as_str(),
                    template_provider.as_str(),
                    template_code.as_str(),
                    template_version.as_str()
                ),
                ("model", "provider", "template", "1")
            );
            ManagedHookOutcome::Deny {
                classification: "plugin.denied".into(),
            }
        }
        ManagedCreateHookInput::Completion {
            terminal: ManagedHookTerminal::Succeeded,
        } => ManagedHookOutcome::Observed,
        _ => panic!("unexpected input"),
    }
}

fn host() -> Value {
    json!({
        "protocol":"1flowbase.managed-hook/v1", "call_id":"create-7", "handler":"veto.before",
        "context": {
            "invocation":{"invocation_id":"call", "registry_fingerprint":"registry", "graph_fingerprint":"graph", "authority_revision":2},
            "execution_identity": {
                "subject":{"installation_id":"installation", "workspace_id":"workspace", "contribution_id":"veto"},
                "artifact_fingerprint":format!("sha256:{}", "a".repeat(64)),
                "binding_fingerprint":format!("sha256:{}", "b".repeat(64))
            },
            "generation":1, "deadline_unix_ms":10, "actor_id":null
        },
        "input":{"phase":"before", "create":{"code":"model", "template_provider":"provider", "template_code":"template", "template_version":"1"}}
    })
}

#[test]
fn create_v1_correlates_at_frame_limit_and_rejects_one_more_byte() {
    let mut raw = serde_json::to_vec(&host()).unwrap();
    raw.resize(65_536, b' ');
    let mut output = Vec::new();
    serve_managed_hook(raw.as_slice(), &mut output, plugin).unwrap();
    assert!(output.ends_with(b"\n"));
    assert_eq!(
        serde_json::from_slice::<Value>(&output).unwrap(),
        json!({
            "protocol":"1flowbase.managed-hook/v1", "call_id":"create-7", "phase":"before",
            "outcome":{"decision":"deny", "classification":"plugin.denied"}
        })
    );
    raw.push(b' ');
    output.clear();
    assert!(serve_managed_hook(raw.as_slice(), &mut output, |_| panic!("oversized")).is_err());
    assert!(output.is_empty());
}

#[test]
fn completion_only_observes_and_invalid_context_never_reaches_plugin() {
    let mut frame = host();
    frame["handler"] = json!("completion");
    frame["call_id"] = json!("done-9");
    frame["input"] = json!({"phase":"completion", "terminal":"succeeded"});
    let raw = serde_json::to_vec(&frame).unwrap();
    let mut output = Vec::new();
    serve_managed_hook(raw.as_slice(), &mut output, plugin).unwrap();
    let response: extension_contracts::ManagedHookWorkerFrame =
        serde_json::from_slice(&output).unwrap();
    response
        .validate_for(&serde_json::from_slice(&raw).unwrap())
        .unwrap();
    assert_eq!(response.outcome, ManagedHookOutcome::Observed);
    output.clear();
    assert!(serve_managed_hook(raw.as_slice(), &mut output, |_| {
        ManagedHookOutcome::Continue
    })
    .is_err());
    assert!(output.is_empty());
    frame["context"]["deadline_unix_ms"] = json!(0);
    assert!(
        serve_managed_hook(frame.to_string().as_bytes(), &mut output, |_| panic!(
            "invalid context"
        ))
        .is_err()
    );
    assert!(output.is_empty());
}
