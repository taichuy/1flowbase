use super::*;

#[test]
fn large_log_identity_fields_remain_queryable() -> Result<()> {
    let value = "identity".repeat(200);
    let context = json!({"thread_id":value,"turn_id":value,"protocol":value});
    assert_eq!(
        PgControlPlaneStore::run_query_projection("log_context", &context)?,
        context
    );
    Ok(())
}
