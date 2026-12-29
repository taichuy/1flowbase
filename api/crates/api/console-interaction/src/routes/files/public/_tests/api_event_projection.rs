use super::*;
#[test]
fn temporary_access_key_is_omitted_from_safe_query_and_response_remains_binary() {
    let op = ApiOperationContext {
        interface_id: "public.files.temporary.read".into(),
        method: "GET".into(),
        path: "/api/public/files/content".into(),
    };
    let key = control_plane::file_management::FileAccessKey::from_token(&"A".repeat(43)).unwrap();
    assert_eq!(
        TemporaryFileInput(key, true)
            .project_document_input(&op)
            .unwrap(),
        json!({"query":{"preview":true}})
    );
    let schema = TemporaryFileInput::document_input_schema(&op)
        .unwrap()
        .to_string();
    assert!(!schema.contains("token"));
    assert_eq!(
        TemporaryFileOutput::document_output_unavailable(&op),
        Some(domain::event_center::ApiEventUnavailableReason::BinaryResponse)
    );
}
#[test]
fn temporary_upload_projects_only_size_and_marks_request_binary() {
    let op = ApiOperationContext {
        interface_id: UPLOAD_ID.into(),
        method: "POST".into(),
        path: "/api/public/files/upload".into(),
    };
    let input = TemporaryUploadInput(
        control_plane::file_management::FileUploadKey::from_token(&"A".repeat(43)).unwrap(),
        super::super::super::super::MultipartFile {
            file_table_id: None,
            original_filename: "secret".into(),
            content_type: None,
            bytes: vec![0, 255],
        },
    );
    assert_eq!(
        TemporaryUploadInput::document_input_unavailable(&op),
        Some(domain::event_center::ApiEventUnavailableReason::BinaryRequest)
    );
    assert!(input.project_document_input(&op).is_err());
    assert_eq!(
        input.project_for_managed_hook().unwrap(),
        json!({"byte_count":2})
    );
}
