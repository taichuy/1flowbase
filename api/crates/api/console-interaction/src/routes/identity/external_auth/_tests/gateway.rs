use super::*;
#[test]
fn redirects_validate_before_header_construction() {
    for ok in [
        "/",
        "/me/security?ok=true",
        "https://id.example/authorize",
        "http://localhost:9000",
        "http://127.0.0.1/",
        "http://[::1]/",
    ] {
        assert!(location(ok.into()).is_ok(), "{ok}");
    }
    for bad in [
        "//foreign.example",
        "/\\foreign.example",
        "/x\r\n",
        "javascript:void(0)",
        "https://user@id.example/",
        "http://remote.example/",
    ] {
        assert!(location(bad.into()).is_err(), "{bad}");
    }
}
#[test]
fn cookies_are_instance_scoped_and_host_credentials_never_enter_input() {
    let id = Uuid::new_v4();
    let name = "flowbase_ext_auth_nonce";
    let headers = [(
        header::COOKIE,
        header::HeaderValue::from_static(
            "session=secret; flowbase_ext_auth_nonce=test; csrf=token",
        ),
    )]
    .into_iter()
    .collect();
    assert_eq!(
        plugin_cookies(&headers),
        [(name.into(), "test".into())].into()
    );
    let cookie = |name: &str, value: &str| AuthenticationCookie {
        name: name.into(),
        value: value.into(),
        secure: false,
        max_age_seconds: Some(60),
    };
    for bad in ["host_session", "flowbase_ext_auth_bad name"] {
        assert!(cookies(id, true, vec![cookie(bad, "test")]).is_err());
    }
    assert!(cookies(id, true, vec![cookie(name, "a;path=/")]).is_err());
    for (value, age) in [("test", 60), ("", 0)] {
        let jar = cookies(id, true, vec![cookie(name, value)]).unwrap();
        let c = jar.get(name).unwrap();
        assert_eq!(c.http_only(), Some(true));
        assert_eq!(c.secure(), Some(true));
        assert_eq!(c.same_site(), Some(SameSite::Lax));
        assert_eq!(c.path().unwrap(), format!("/api/public/auth/entries/{id}"));
        assert_eq!(c.max_age().unwrap().whole_seconds(), age);
    }
}
