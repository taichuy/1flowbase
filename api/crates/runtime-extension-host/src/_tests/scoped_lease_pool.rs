use super::ScopedLeasePool;
use std::sync::Arc;

#[test]
fn late_retirement_cannot_revoke_a_replacement_even_with_equal_contents() {
    let mut pool = ScopedLeasePool::default();
    let old = Arc::new(1);
    let next = Arc::new(1);
    pool.insert("actor", old.clone());
    pool.insert("actor", next.clone());
    assert!(pool.remove_if(&"actor", |v| Arc::ptr_eq(v, &old)).is_none());
    assert!(pool
        .remove_if(&"actor", |v| Arc::ptr_eq(v, &next))
        .is_some());
    assert!(pool.is_empty());
}
