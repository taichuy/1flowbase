use super::*;

pub(super) async fn mint(
    app: &axum::Router,
    cookie: &str,
    csrf: &str,
    body: Value,
) -> axum::response::Response {
    app.clone()
        .oneshot(
            Request::post(
                "/api/console/files/upload-links?origin=http%3A%2F%2Fuploads.example%3A8000",
            )
            .header("cookie", cookie)
            .header("x-csrf-token", csrf)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        )
        .await
        .unwrap()
}
const DATA: &[u8] = b"\0\xffbinary\r\n";
pub(super) async fn send(
    app: &axum::Router,
    path: &str,
    table: Option<&str>,
) -> axum::response::Response {
    let body = match table {
        Some(id) => {
            build_file_upload_body("ticket", id, "raw.bin", "application/octet-stream", DATA)
        }
        None => {
            build_default_file_upload_body("ticket", "raw.bin", "application/octet-stream", DATA)
        }
    };
    app.clone()
        .oneshot(
            Request::post(path)
                .header("content-type", "multipart/form-data; boundary=ticket")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap()
}
#[tokio::test]
async fn upload_links_pin_table_claim_once_and_revalidate_user() {
    let (app, db) = test_app_with_database_url().await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    for (session, token, expected) in [
        ("", csrf.as_str(), StatusCode::UNAUTHORIZED),
        (cookie.as_str(), "invalid-csrf", StatusCode::FORBIDDEN),
    ] {
        assert_eq!(
            mint(&app, session, token, json!({})).await.status(),
            expected
        );
    }
    for seconds in [0, -1, i64::MAX] {
        assert_eq!(
            mint(&app, &cookie, &csrf, json!({"expires_in_seconds":seconds}))
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        send(&app, "/api/public/files/upload?token=bad", None)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let mut table = Value::Null;
    for _ in 0..2 {
        let res = mint(&app, &cookie, &csrf, json!({"file_table_id":table})).await;
        assert_eq!(res.status(), StatusCode::CREATED);
        assert_eq!(res.headers()["cache-control"], "no-store");
        let link = &response_json(res).await["data"];
        let path = link["upload_path"].as_str().unwrap();
        assert_eq!(
            link["upload_url"],
            format!("http://uploads.example:8000{path}")
        );
        assert_eq!(
            app.clone()
                .oneshot(
                    Request::get(path.replace("/upload?", "/content?"))
                        .body(Body::empty())
                        .unwrap()
                )
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            send(&app, path, Some(&Uuid::nil().to_string()))
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );
        let missing = app
            .clone()
            .oneshot(
                Request::post(path)
                    .header("content-type", "multipart/form-data; boundary=ticket")
                    .body(Body::from("--ticket--\r\n"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
        let (a, b) = tokio::join!(
            send(&app, path, table.as_str()),
            send(&app, path, table.as_str())
        );
        let (ok, failed) = if a.status() == StatusCode::CREATED {
            (a, b)
        } else {
            (b, a)
        };
        assert_eq!(failed.status(), StatusCode::FORBIDDEN);
        assert_eq!(ok.status(), StatusCode::CREATED);
        assert_eq!(send(&app, path, None).await.status(), StatusCode::FORBIDDEN);
        assert_eq!(ok.headers()["cache-control"], "no-store");
        let data = &response_json(ok).await["data"];
        table = link["file_table_id"].clone();
        assert_eq!(data["file_table_id"], table);
        assert!(data["storage_id"].is_string());
        let base = format!(
            "/api/console/files/{}/records/{}",
            table.as_str().unwrap(),
            data["record"]["id"].as_str().unwrap()
        );
        assert_eq!(data["record"]["url"], format!("{base}/content"));
        let read = app
            .clone()
            .oneshot(
                Request::get(format!("{base}/content"))
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            to_bytes(read.into_body(), usize::MAX)
                .await
                .unwrap()
                .as_ref(),
            DATA
        );
        let share = app
            .clone()
            .oneshot(
                Request::post(format!("{base}/access-links"))
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"expires_in_seconds":60}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let url = response_json(share).await["data"]["url"]
            .as_str()
            .unwrap()
            .replace("/content?", "/upload?");
        assert_eq!(send(&app, &url, None).await.status(), StatusCode::FORBIDDEN);
    }
    let ticket =
        response_json(mint(&app, &cookie, &csrf, json!({"expires_in_seconds":1})).await).await;
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(
        send(&app, ticket["data"]["upload_path"].as_str().unwrap(), None)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let ticket = response_json(mint(&app, &cookie, &csrf, json!({})).await).await;
    sqlx::query("update users set session_version=session_version+1")
        .execute(&sqlx::PgPool::connect(&db).await.unwrap())
        .await
        .unwrap();
    assert_eq!(
        send(&app, ticket["data"]["upload_path"].as_str().unwrap(), None)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn direct_upload_link_requires_origin_and_defaults_to_five_minutes() {
    let app = test_app().await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    for query in [
        "",
        "?origin=",
        "?origin=https://host/path",
        "?origin=http://a&origin=http://b",
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/console/files/upload-links{query}"))
                    .header("host", "uploads.example:8000")
                    .header("x-forwarded-proto", "http")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        let error = response_json(res).await;
        assert_eq!(error["code"], "upload_origin_required");
        assert!(error["message"].as_str().unwrap().contains("?origin="));
    }
    let before = time::OffsetDateTime::now_utc();
    let res = mint(&app, &cookie, &csrf, json!({})).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let link = &response_json(res).await["data"];
    assert_eq!(
        link["upload_url"],
        format!(
            "http://uploads.example:8000{}",
            link["upload_path"].as_str().unwrap()
        )
    );
    let expiry = time::OffsetDateTime::parse(
        link["expires_at"].as_str().unwrap(),
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    assert!((before..=time::OffsetDateTime::now_utc())
        .contains(&(expiry - time::Duration::seconds(300))));
}
