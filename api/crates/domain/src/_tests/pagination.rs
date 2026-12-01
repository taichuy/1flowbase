use super::*;

#[test]
fn bounds_and_arithmetic() {
    assert_eq!(PageRequest::new(0, 1, 2), Err(PaginationError::InvalidPage));
    for size in [0, 3] {
        assert_eq!(
            PageRequest::new(1, size, 2),
            Err(PaginationError::InvalidPageSize)
        );
    }
    let first = PageRequest::clamped(Some(0), Some(0), 10, 20);
    assert_eq!(
        (first.page, first.page_size, first.offset_i64()),
        (1, 1, Ok(0))
    );
    assert_eq!(PageRequest::clamped(None, None, 50, 20).page_size, 20);
    let max = PageRequest::new(u32::MAX, u32::MAX, u32::MAX).unwrap();
    assert_eq!(max.offset_i64(), Err(PaginationError::OffsetOverflow));
    assert_eq!(
        max.offset_u64(),
        Ok((u64::from(u32::MAX) - 1) * u64::from(u32::MAX))
    );
    assert_eq!(max.lookahead_limit_i64(), Ok(1i64 << 32));
    let cursor = CursorRequest::clamped(Some(80), Some("opaque"), 20, 50);
    assert_eq!(
        (
            cursor.limit_i64(),
            cursor.lookahead_limit_i64(),
            cursor.cursor
        ),
        (50, Ok(51), Some("opaque"))
    );
}

#[test]
fn lookahead_retains_only_deliverable_rows() {
    let req = PageRequest::new(1, 2, 2).unwrap();
    for n in 0..=3 {
        let rows: Vec<_> = (0..n).collect();
        let slice = PageSlice::from_lookahead(rows.clone(), req);
        assert_eq!(slice.items, &rows[..n.min(2)]);
        assert_eq!(slice.has_more, n > 2);
        let cursor = CursorPage::from_lookahead(rows, 2, |last| {
            assert_eq!(n, 3);
            last.to_string()
        });
        assert_eq!(cursor.items, slice.items);
        assert_eq!(cursor.has_more, slice.has_more);
        assert_eq!(cursor.next_cursor.as_deref(), (n > 2).then_some("1"));
    }
}

#[test]
fn counted_page_uses_offset_and_actual_length() {
    let req = PageRequest::new(2, 2, 2).unwrap();
    assert!(CountedPage {
        items: vec![0],
        total: 4
    }
    .has_more(req));
    assert!(!CountedPage {
        items: vec![0, 1],
        total: 4
    }
    .has_more(req));
    assert!(!CountedPage::<()> {
        items: vec![],
        total: 1
    }
    .has_more(req));
}
