use super::*;

#[test]
fn batch_size_respects_deadband_and_saturation() {
    for (size, ms, expected) in [
        (16, 74, 24),
        (33, 226, 16),
        (100, 75, 100),
        (100, 225, 100),
        (900, 1, 1000),
        (16, 300, 16),
    ] {
        assert_eq!(next_batch_size(size, Duration::from_millis(ms)), expected);
    }
}
