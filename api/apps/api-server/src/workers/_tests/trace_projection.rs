use super::*;
#[test]
fn trace_projection_drains_either_queue_without_masking_sibling_failure() {
    for (settled, refreshed, worked) in [
        (Ok(false), Ok(false), false),
        (Ok(true), Ok(false), true),
        (Ok(false), Ok(true), true),
        (Err(anyhow::anyhow!("settle")), Ok(true), true),
        (Ok(true), Err(anyhow::anyhow!("refresh")), true),
    ] {
        assert_eq!(projection_progress(settled, refreshed), worked);
    }
}
