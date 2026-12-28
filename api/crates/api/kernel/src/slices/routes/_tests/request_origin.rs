use super::*;

#[test]
fn explicit_origins_require_one_http_authority() {
    for origin in [
        "http://192.168.1.50:8000",
        "https://public.example:8443",
        "http://[::1]",
    ] {
        assert_eq!(
            explicit_origin(&format!("{origin}/"))
                .unwrap()
                .origin()
                .ascii_serialization(),
            origin
        );
    }
    for bad in [
        "",
        "https://",
        "https://@host",
        "https://host:99999",
        "https://a,b",
        "http://user@host",
        "https://host/a",
        "https://host?x",
        "https://host#x",
        "ftp://host",
    ] {
        assert!(explicit_origin(bad).is_none());
    }
}
