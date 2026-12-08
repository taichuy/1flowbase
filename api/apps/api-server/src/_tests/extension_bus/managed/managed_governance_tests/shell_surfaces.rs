//! Binaryless package through installation, hot publication, authenticated HTTP and deactivation.
use super::*;
use sha2::{Digest, Sha256};
const LIST: &str = "/api/console/shell-surfaces";
const JS: &str = "export default function render() {}";
const TYPES: &str = "export default function render(): void;";
const SOURCE: &str = "export default function Overlay() { return null; }";
fn digest(s: &str) -> String {
    format!("{:x}", base16ct::HexDisplay(&Sha256::digest(s.as_bytes())))
}
fn archive() -> Vec<u8> {
    let mut m: Value = serde_yaml::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../plugins/fixtures/acme.shell-surface/manifest.yaml"
    )))
    .unwrap();
    let module = json!({"source":"@fixture/module","version":"1.0.0","exports":["default"],"binding":"fetched","type_declarations_file":"ui/module.d.ts","assets":[{"path":"ui/module.js","role":"browser_module","sha256":digest(JS),"media_type":"text/javascript; charset=utf-8"}]});
    let template = m["shell_surfaces"][0].clone();
    let contribution = m["managed"]["module"]["contributions"][0].clone();
    let binding = m["managed"]["execution_bindings"][0].clone();
    let mut surfaces = vec![];
    let mut contributions = vec![];
    let mut bindings = vec![];
    for (code, roles, permissions) in [
        ("admin", json!(["admin"]), json!([])),
        ("member", json!(["member"]), json!([])),
        (
            "restricted",
            json!([]),
            json!(["shell.fixture.read", "shell.fixture.denied"]),
        ),
    ] {
        let mut surface = template.clone();
        surface["contribution_code"] = code.into();
        surface["required_roles"] = roles;
        surface["required_permissions"] = permissions;
        surface["code_modules"] = json!([module]);
        surfaces.push(surface);
        let id = format!("acme.shell-surface.{code}");
        let mut c = contribution.clone();
        c["contribution_id"] = json!(id);
        contributions.push(c);
        let mut b = binding.clone();
        b["contribution_id"] = json!(id);
        b["payload"]["contribution_code"] = code.into();
        bindings.push(b);
    }
    m["shell_surfaces"] = json!(surfaces);
    m["managed"]["module"]["contributions"] = json!(contributions);
    m["managed"]["execution_bindings"] = json!(bindings);
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::default(),
    ));
    let manifest = serde_yaml::to_string(&m).unwrap();
    for (path, text) in [
        ("manifest.yaml", manifest.as_str()),
        ("ui/overlay.tsx", SOURCE),
        ("ui/module.d.ts", TYPES),
        ("ui/module.js", JS),
    ] {
        let mut h = tar::Header::new_gnu();
        h.set_size(text.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        tar.append_data(&mut h, path, text.as_bytes()).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}
async fn get(app: &axum::Router, path: &str, cookie: &str, expected: StatusCode) -> Value {
    let (status, v) = request(app, cookie, "", "GET", path, Value::Null).await;
    assert_eq!(status, expected, "{path}: {v}");
    v["data"].clone()
}
#[tokio::test]
async fn shell_surfaces_hot_visibility_roles_permissions_document_asset_and_deactivation() {
    let (initial, _) = test_api_state_with_database_url().await;
    let runtime = RuntimeFixture::new(&initial);
    let mut state = (*initial).clone();
    state.store = runtime.store.clone();
    state.provider_runtime = runtime.services.clone();
    let state = Arc::new(state);
    let publisher = crate::managed_publication::ManagedGenerationPublisher::new(
        &state,
        test_config(),
        vec![],
        crate::app_with_state(state.clone()),
    )
    .unwrap();
    runtime
        .composition
        .attach_generation_publisher(Arc::downgrade(&publisher))
        .unwrap();
    let app = publisher.ingress();
    let (root, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    create_member(&app, &root, &csrf, "surface-reader", "fixture-password").await;
    let (member, _) = login_and_capture_cookie(&app, "surface-reader", "fixture-password").await;
    let actor = sqlx::query_scalar("select id from users where account='root'")
        .fetch_one(state.store.pool())
        .await
        .unwrap();
    let management = PluginManagementService::new(
        state.store.clone(),
        crate::provider_runtime::ApiProviderRuntime::new(runtime.services.clone()),
        state.official_plugin_source.clone(),
        &state.provider_install_root,
    )
    .with_node_id(&state.api_node_id)
    .with_managed_activation();
    let installed = management
        .stage_uploaded_plugin_for_test(InstallUploadedPluginCommand {
            actor_user_id: actor,
            file_name: "surface.1flowbasepkg".into(),
            package_bytes: archive(),
        })
        .await
        .unwrap()
        .installation
        .id;
    let base = format!("/api/console/settings/extension-center/installed/{installed}");
    let doc = |code: &str| format!("{LIST}/document?surface_id=acme.shell-surface:{code}");
    let asset = |code: &str, version: &str, sha: &str| {
        format!("{LIST}/module-asset?surface_id=acme.shell-surface:{code}&plugin_version={version}&sha256={sha}")
    };
    let uri = asset("admin", "1.0.0", &digest(JS));
    for path in [LIST, &doc("admin"), &uri] {
        get(&app, path, "", StatusCode::UNAUTHORIZED).await;
    }
    assert_eq!(
        get(&app, LIST, &root, StatusCode::OK).await["items"],
        json!([])
    );
    let (status, result) = request(
        &app,
        &root,
        &csrf,
        "POST",
        &format!("{base}/enable"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["data"]["status"], "succeeded");
    // A root principal can retain root authority with another display role.
    let published = publisher.current_state().unwrap();
    let admin_surface = published
        .console_surface_registry
        .shell_surfaces()
        .iter()
        .find(|s| s.contribution_code == "admin")
        .unwrap();
    let alternate_display =
        domain::ActorContext::root(actor, state.bootstrap_workspace_id, "member");
    assert!(admin_surface
        .is_available_to(&state.store, &alternate_display)
        .await
        .unwrap());
    let restricted = published
        .console_surface_registry
        .shell_surfaces()
        .iter()
        .find(|s| s.contribution_code == "restricted")
        .unwrap();
    let mut partially_granted = domain::ActorContext::scoped(
        actor,
        state.bootstrap_workspace_id,
        "member",
        ["shell.fixture.read".to_owned()],
    );
    assert!(!restricted.allows_actor(&partially_granted));
    partially_granted
        .permissions
        .insert("shell.fixture.denied".into());
    assert!(restricted.allows_actor(&partially_granted));
    let root_list = get(&app, LIST, &root, StatusCode::OK).await;
    let summaries = root_list["items"].as_array().unwrap();
    assert_eq!(summaries.len(), 2);
    let summary = summaries
        .iter()
        .find(|s| s["contribution_code"] == "admin")
        .unwrap();
    assert_eq!(
        summary,
        &json!({"surface_id":"acme.shell-surface:admin","plugin_code":"acme.shell-surface","plugin_version":"1.0.0","contribution_code":"admin","slot":"global_overlay","title":"Overlay","title_zh":null,"menu_entry":{"slot":"account_menu","label":"Overlay","label_zh":null,"icon":"compass"},"source_sha256":digest(SOURCE)})
    );
    let allowed = get(&app, LIST, &member, StatusCode::OK).await;
    assert_eq!(allowed["items"].as_array().unwrap().len(), 1);
    assert_eq!(allowed["items"][0]["contribution_code"], "member");
    let document = get(&app, &doc("admin"), &root, StatusCode::OK).await;
    for (k, v) in summary.as_object().unwrap() {
        assert_eq!(&document[k], v);
    }
    assert_eq!(document["source"], SOURCE);
    assert_eq!(document["language"], "tsx");
    assert_eq!(
        document["code_modules"][0],
        json!({"source":"@fixture/module","version":"1.0.0","exports":["default"],"binding":"fetched","type_declarations":TYPES,"assets":[{"path":"ui/module.js","role":"browser_module","sha256":digest(JS),"media_type":"text/javascript; charset=utf-8"}]})
    );
    for code in ["admin", "restricted"] {
        get(&app, &doc(code), &member, StatusCode::NOT_FOUND).await;
        get(
            &app,
            &asset(code, "1.0.0", &digest(JS)),
            &member,
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&uri)
                .header("cookie", &root)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()["content-type"],
        "text/javascript; charset=utf-8"
    );
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(
        &to_bytes(response.into_body(), 1024).await.unwrap()[..],
        JS.as_bytes()
    );
    get(
        &app,
        &asset("admin", "2.0.0", &digest(JS)),
        &root,
        StatusCode::CONFLICT,
    )
    .await;
    get(
        &app,
        &asset("admin", "1.0.0", &digest("undeclared")),
        &root,
        StatusCode::NOT_FOUND,
    )
    .await;
    // Keep the published generation unchanged: every endpoint must consult durable state.
    sqlx::query("update extension_installations set desired_state='disabled' where id=$1")
        .bind(installed)
        .execute(state.store.pool())
        .await
        .unwrap();
    assert_eq!(
        get(&app, LIST, &root, StatusCode::OK).await["items"],
        json!([])
    );
    for path in [&doc("admin"), &uri] {
        get(&app, path, &root, StatusCode::NOT_FOUND).await;
    }
    sqlx::query("update extension_installations set desired_state='active_requested' where id=$1")
        .bind(installed)
        .execute(state.store.pool())
        .await
        .unwrap();
    let (status, result) = request(
        &app,
        &root,
        &csrf,
        "POST",
        &format!("{base}/disable"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["data"]["status"], "succeeded");
    assert_eq!(
        get(&app, LIST, &root, StatusCode::OK).await["items"],
        json!([])
    );
    assert!(publisher
        .current_state()
        .unwrap()
        .console_surface_registry
        .shell_surfaces()
        .is_empty());
}
