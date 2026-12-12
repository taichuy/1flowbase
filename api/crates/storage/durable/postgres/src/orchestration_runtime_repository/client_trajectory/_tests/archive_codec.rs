use super::*;
use serde_json::json;

fn originals() -> Vec<ClientTrajectoryArchiveFrame> {
    vec![
        ClientTrajectoryArchiveFrame {
            sequence: 1,
            kind: ClientTrajectoryFrameKind::Request,
            observed_at: " arbitrary timestamp \0 北京 🌍 \n".into(),
            bytes: [vec![0, 255, 128], vec![b'x'; 192 * 1024]].concat(),
        },
        ClientTrajectoryArchiveFrame {
            sequence: 4,
            kind: ClientTrajectoryFrameKind::ResponseJson,
            observed_at: String::new(),
            bytes: b"literal\0NUL \xff".to_vec(),
        },
        ClientTrajectoryArchiveFrame {
            sequence: i64::MAX,
            kind: ClientTrajectoryFrameKind::ResponseSse,
            observed_at: "0000 not-normalized +08:00".into(),
            bytes: Vec::new(),
        },
    ]
}

fn read(encoded: &EncodedPart) -> Result<Vec<DecodedFrame>> {
    decode(Part {
        version: VERSION,
        frames: &Value::Null,
        directory: Some(&encoded.directory),
        bytes: &encoded.bytes,
        raw_byte_length: Some(encoded.raw_byte_length),
        checksum: Some(&encoded.checksum),
        first_sequence: 1,
        last_sequence: i64::MAX,
    })
}

fn assert_error(encoded: &EncodedPart, expected: &str) {
    let error = match read(encoded) {
        Err(error) => error,
        Ok(_) => panic!("corruption was accepted: {expected}"),
    };
    assert!(format!("{error:#}").contains(expected), "{error:#}");
}

#[test]
fn exact_binary_frames_arbitrary_timestamp_strings_empty_frame_and_sequence_gaps() {
    let expected = originals();
    let encoded = encode(&expected).unwrap();
    assert!(encoded.bytes.len() < expected[0].bytes.len());
    let actual = read(&encoded).unwrap();
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert_eq!(actual.frame.sequence, expected.sequence);
        assert_eq!(actual.frame.kind, expected.kind);
        assert_eq!(actual.frame.observed_at, expected.observed_at);
        assert_eq!(actual.frame.bytes, expected.bytes);
        assert!(actual.format == Format::Wire);
    }
}

#[test]
fn rejects_checksum_length_raw_length_unknown_version_and_compressed_truncation() {
    let mut encoded = encode(&originals()).unwrap();
    encoded.checksum[0] ^= 1;
    assert_error(&encoded, "checksum mismatch");
    let mut encoded = encode(&originals()).unwrap();
    encoded.checksum.pop();
    assert_error(&encoded, "checksum length invalid");
    for difference in [-1, 1] {
        let mut encoded = encode(&originals()).unwrap();
        encoded.raw_byte_length += difference;
        assert_error(&encoded, "raw length mismatch");
    }
    let mut encoded = encode(&originals()).unwrap();
    encoded.raw_byte_length = -1;
    assert_error(&encoded, "raw length invalid");
    let mut encoded = encode(&originals()).unwrap();
    encoded.bytes[0] = 0;
    assert_error(&encoded, "compression decode failed");
    let encoded = encode(&originals()).unwrap();
    let result = decode(Part {
        version: 99,
        frames: &Value::Null,
        directory: Some(&encoded.directory),
        bytes: &encoded.bytes,
        raw_byte_length: Some(encoded.raw_byte_length),
        checksum: Some(&encoded.checksum),
        first_sequence: 1,
        last_sequence: i64::MAX,
    });
    assert!(result
        .err()
        .unwrap()
        .to_string()
        .contains("unknown client archive codec version"));
    // In particular a missing final zlib trailer byte must fail even though all
    // uncompressed bytes may already have been produced.
    for removed in [1, 4, 20] {
        let mut encoded = encode(&originals()).unwrap();
        encoded.bytes.truncate(encoded.bytes.len() - removed);
        assert_error(&encoded, "truncated");
    }
    let mut encoded = encode(&originals()).unwrap();
    encoded.bytes.push(0);
    assert_error(&encoded, "trailing");
}

#[test]
fn directory_corruption_is_authenticated_and_structural_bounds_remain_enforced() {
    let frames = originals();
    let raw: Vec<_> = frames
        .iter()
        .flat_map(|f| f.bytes.iter().copied())
        .collect();
    let mut encoded = encode(&frames).unwrap();
    encoded.directory[0] ^= 1;
    assert_error(&encoded, "checksum mismatch");
    // Re-sign controlled structural negatives so checks also exercise the
    // parser, rather than passing solely because of checksum authentication.
    encoded.checksum = checksum(&encoded.directory, &raw);
    assert_error(&encoded, "header invalid");
    let mut encoded = encode(&frames).unwrap();
    encoded.directory.pop();
    encoded.checksum = checksum(&encoded.directory, &raw);
    assert_error(&encoded, "truncated");
    let mut encoded = encode(&frames).unwrap();
    encoded.directory.push(0);
    encoded.checksum = checksum(&encoded.directory, &raw);
    assert_error(&encoded, "directory trailing bytes");
    let mut encoded = encode(&frames).unwrap();
    encoded.directory = MAGIC.to_vec();
    encoded.directory.extend_from_slice(&[255; 10]);
    encoded.checksum = checksum(&encoded.directory, &raw);
    assert_error(&encoded, "integer overflow");
    let mut encoded = encode(&frames).unwrap();
    encoded.directory = MAGIC.to_vec();
    put_uint(&mut encoded.directory, 1);
    put_uint(&mut encoded.directory, 1);
    encoded.directory.push(0);
    put_uint(&mut encoded.directory, 0);
    put_uint(
        &mut encoded.directory,
        u64::try_from(raw.len()).unwrap() + 1,
    );
    put_uint(&mut encoded.directory, 0);
    encoded.checksum = checksum(&encoded.directory, &raw);
    assert_error(&encoded, "out of bounds");
}

#[test]
fn rejects_frame_order_invalid_kind_timestamp_and_part_bounds() {
    let mut frames = originals();
    frames[1].sequence = 1;
    assert!(encode(&frames)
        .err()
        .unwrap()
        .to_string()
        .contains("sequence order"));
    let encoded = encode(&originals()).unwrap();
    assert!(decode(Part {
        version: VERSION,
        frames: &Value::Null,
        directory: Some(&encoded.directory),
        bytes: &encoded.bytes,
        raw_byte_length: Some(encoded.raw_byte_length),
        checksum: Some(&encoded.checksum),
        first_sequence: 2,
        last_sequence: i64::MAX,
    })
    .err()
    .unwrap()
    .to_string()
    .contains("sequence bounds"));
    let frames = vec![ClientTrajectoryArchiveFrame {
        sequence: 1,
        kind: ClientTrajectoryFrameKind::Request,
        observed_at: "a".into(),
        bytes: vec![0],
    }];
    for (index, value, expected) in [
        (6, 99, "frame kind invalid"),
        (10, 255, "timestamp encoding invalid"),
    ] {
        let mut encoded = encode(&frames).unwrap();
        encoded.directory[index] = value;
        encoded.checksum = checksum(&encoded.directory, &[0]);
        let result = decode(Part {
            version: VERSION,
            frames: &Value::Null,
            directory: Some(&encoded.directory),
            bytes: &encoded.bytes,
            raw_byte_length: Some(encoded.raw_byte_length),
            checksum: Some(&encoded.checksum),
            first_sequence: 1,
            last_sequence: 1,
        });
        assert!(format!("{:#}", result.err().unwrap()).contains(expected));
    }
}

#[test]
fn original_version_retains_wire_legacy_formats_and_rejects_truncated_spans() {
    let raw = b"\0\xff{}";
    let directory = json!([
        {"sequence":90,"kind":"request","observed_at":" odd \n","offset":0,"length":2,"format":"wire"},
        {"sequence":91,"kind":"response_json","observed_at":"","offset":2,"length":2,"format":"legacy_json"}
    ]);
    let frames = decode(Part {
        version: 0,
        frames: &directory,
        directory: None,
        bytes: raw,
        raw_byte_length: None,
        checksum: None,
        first_sequence: 90,
        last_sequence: 91,
    })
    .unwrap();
    assert_eq!(frames[0].frame.bytes, &[0, 255]);
    assert_eq!(frames[0].frame.observed_at, " odd \n");
    assert!(frames[1].format == Format::LegacyJson);
    assert!(decode(Part {
        version: 0,
        frames: &directory,
        directory: None,
        bytes: &raw[..3],
        raw_byte_length: None,
        checksum: None,
        first_sequence: 90,
        last_sequence: 91,
    })
    .err()
    .unwrap()
    .to_string()
    .contains("out of bounds"));
}

#[test]
fn selective_materialization_validates_unselected_directory_and_anchor_checksum() {
    let frames = originals();
    let encoded = encode(&frames).unwrap();
    let part = Part {
        version: 2,
        frames: &Value::Null,
        directory: Some(&encoded.directory),
        bytes: &[],
        raw_byte_length: Some(encoded.raw_byte_length),
        checksum: Some(&encoded.checksum),
        first_sequence: 1,
        last_sequence: i64::MAX,
    };
    let raw: Vec<u8> = frames
        .iter()
        .flat_map(|frame| frame.bytes.iter().copied())
        .collect();
    let selected = decode_raw(&part, &raw, 1, 1).unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].frame.sequence, 4);
    assert_eq!(selected[0].frame.bytes, frames[1].bytes);
    assert!(decode_raw(&part, &raw, i64::MAX, 0).unwrap().is_empty());
    let mut damaged = encoded.directory.clone();
    damaged.push(0);
    let signed = checksum(&damaged, &raw);
    let bad = Part {
        directory: Some(&damaged),
        checksum: Some(&signed),
        ..part
    };
    assert!(decode_raw(&bad, &raw, 0, 1)
        .err()
        .unwrap()
        .to_string()
        .contains("trailing"));
    let mut raw = raw;
    raw[0] ^= 1;
    assert!(decode_raw(&bad, &raw, i64::MAX, 0)
        .err()
        .unwrap()
        .to_string()
        .contains("checksum"));
}

#[test]
fn assigned_borrowed_encoding_matches_original_sequence_assignment() {
    let frames = originals();
    let assigned = stage(&frames, VERSION).unwrap().assign(81).unwrap();
    let owned: Vec<_> = frames
        .into_iter()
        .enumerate()
        .map(|(i, frame)| ClientTrajectoryArchiveFrame {
            sequence: 82 + i as i64,
            ..frame
        })
        .collect();
    let expected = encode(&owned).unwrap();
    assert_eq!(assigned.directory, expected.directory);
    assert_eq!(assigned.bytes, expected.bytes);
    assert_eq!(assigned.raw_byte_length, expected.raw_byte_length);
    assert_eq!(assigned.checksum, expected.checksum);
}

#[test]
fn reusable_inline_stream_preserves_cad1_across_size_boundaries() {
    for size in [
        0,
        1,
        8191,
        8192,
        8193,
        131071,
        131072,
        131073,
        1024 * 1024,
        0,
    ] {
        let mut frames = originals();
        // Incompressible input forces repeated output-buffer drains, including finish.
        let mut state = 0x5eed_u32;
        frames[0].bytes = (0..size)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state as u8
            })
            .collect();
        frames[1].bytes.clear();
        for (index, frame) in frames.iter_mut().enumerate() {
            frame.sequence = index as i64 + 127;
        }
        let old = encode(&frames).unwrap();
        let staged = stage(&frames, ZSTD_VERSION).unwrap().assign(126).unwrap();
        assert_eq!(old.directory, staged.directory);
        assert_eq!(old.checksum, staged.checksum);
        let part = Part {
            version: ZSTD_VERSION,
            frames: &Value::Null,
            directory: Some(&staged.directory),
            bytes: &staged.bytes,
            raw_byte_length: Some(staged.raw_byte_length),
            checksum: Some(&staged.checksum),
            first_sequence: 127,
            last_sequence: 129,
        };
        assert_eq!(decompress_raw(&part).unwrap(), frames[0].bytes);
        if size == 0 {
            let skippable = Part {
                bytes: &[0x50, 0x2a, 0x4d, 0x18, 0, 0, 0, 0],
                ..part
            };
            assert!(decompress_raw(&skippable).is_err());
        }
        assert_eq!(decode(part).unwrap().len(), 3);
    }
}

#[test]
fn compression_history_is_not_a_frame_or_batch_limit() {
    let mut frames = originals();
    for (i, size) in [32 * 1024 + 1, 1024 * 1024 + 17, 2 * 1024 * 1024 + 3]
        .into_iter()
        .enumerate()
    {
        frames[i].sequence = i as i64 + 1;
        frames[i].bytes = (0..size).map(|j| ((j * 13 + i) % 251) as u8).collect();
    }
    let part = stage(&frames, ZSTD_VERSION).unwrap().assign(0).unwrap();
    let decoded = decode(Part {
        version: ZSTD_VERSION,
        frames: &Value::Null,
        directory: Some(&part.directory),
        bytes: &part.bytes,
        raw_byte_length: Some(part.raw_byte_length),
        checksum: Some(&part.checksum),
        first_sequence: 1,
        last_sequence: 3,
    })
    .unwrap();
    assert_eq!(decoded.len(), frames.len());
    for (actual, original) in decoded.into_iter().zip(frames) {
        assert_eq!(actual.frame.sequence, original.sequence);
        assert_eq!(actual.frame.kind, original.kind);
        assert_eq!(actual.frame.observed_at, original.observed_at);
        assert_eq!(actual.frame.bytes, original.bytes);
    }
}

// One codec and workload per process so external CPU and peak RSS are attributable.
#[test]
#[ignore = "manual inline archive benchmark; set BENCH_VERSION, BENCH_CASE, BENCH_THREADS, BENCH_SAMPLES"]
fn bench_inline_stage_assign() {
    use std::{env, hint::black_box, num::NonZeroUsize, sync::Barrier, thread, time::Instant};
    use ClientTrajectoryFrameKind::{Request, ResponseJson, ResponseSse};

    let count = |key: &str| {
        env::var(key)
            .unwrap()
            .parse::<NonZeroUsize>()
            .unwrap()
            .get()
    };
    let threads = count("BENCH_THREADS");
    let samples = count("BENCH_SAMPLES"); // per worker
    let version = match env::var("BENCH_VERSION").unwrap().as_str() {
        "1" => VERSION,
        "5" => ZSTD_VERSION,
        _ => panic!("BENCH_VERSION must be 1 or 5"),
    };
    let case = env::var("BENCH_CASE").unwrap();
    let large = match case.as_str() {
        "small_sse" => false,
        "large_mixed" => true,
        _ => panic!("BENCH_CASE must be small_sse or large_mixed"),
    };
    let mut frames = Vec::new();
    let mut push = |kind, bytes| {
        frames.push(ClientTrajectoryArchiveFrame {
            sequence: 0, // assigned against the persisted head, not the caller's sequence
            kind,
            observed_at: "2026-01-01T00:00:00.000Z".into(),
            bytes,
        });
    };
    if large {
        let mut seed = 0x5eed_u32;
        let binary = (0..256 * 1024).map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as u8
        });
        push(Request, binary.collect());
        let text = "synthetic answer 北京 🌍 ".repeat(32768);
        push(
            ResponseJson,
            format!(r#"{{"answer":"{text}"}}"#).into_bytes(),
        );
    }
    for i in 0..if large { 1024 } else { 8 } {
        push(
            ResponseSse,
            format!("data: {{\"delta\":\"token {i}\"}}\n\n").into_bytes(),
        );
    }

    const HEAD: i64 = 126;
    let encoded = stage(&frames, version).unwrap().assign(HEAD).unwrap();
    let decoded = decode(Part {
        version,
        frames: &Value::Null,
        directory: Some(&encoded.directory),
        bytes: &encoded.bytes,
        raw_byte_length: Some(encoded.raw_byte_length),
        checksum: Some(&encoded.checksum),
        first_sequence: HEAD + 1,
        last_sequence: HEAD + frames.len() as i64,
    })
    .unwrap();
    assert_eq!(decoded.len(), frames.len());
    for (i, (actual, expected)) in decoded.iter().zip(&frames).enumerate() {
        assert!(actual.format == Format::Wire);
        assert_eq!(actual.frame.sequence, HEAD + 1 + i as i64);
        assert_eq!(actual.frame.kind, expected.kind);
        assert_eq!(actual.frame.observed_at, expected.observed_at);
        assert_eq!(actual.frame.bytes, expected.bytes);
    }
    drop(decoded);
    println!("version={version} case={case} threads={threads} samples_per_thread={samples} frames={} raw_bytes={} compressed_bytes={} directory_bytes={} checksum_bytes={}",
        frames.len(), encoded.raw_byte_length, encoded.bytes.len(), encoded.directory.len(), encoded.checksum.len());
    drop(encoded);

    let ready = Barrier::new(threads);
    let worker = || {
        let mut timings = Vec::with_capacity(samples);
        for _ in 0..8 {
            black_box(stage(&frames, version).unwrap().assign(HEAD).unwrap());
        }
        ready.wait();
        let start = Instant::now();
        for _ in 0..samples {
            let before = Instant::now();
            let staged = stage(black_box(&frames), version).unwrap();
            let middle = Instant::now();
            let part = staged.assign(black_box(HEAD)).unwrap();
            black_box(&part);
            let end = Instant::now();
            timings.push((middle - before, end - middle));
        }
        (start, Instant::now(), timings)
    };
    let runs = thread::scope(|scope| {
        let handles: Vec<_> = (0..threads).map(|_| scope.spawn(&worker)).collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    let start = runs.iter().map(|r| r.0).min().unwrap();
    let end = runs.iter().map(|r| r.1).max().unwrap();
    println!(
        "operations={} wall_ns={}",
        threads * samples,
        (end - start).as_nanos()
    );
    for name in ["stage", "assign"] {
        let mut ns: Vec<_> = runs
            .iter()
            .flat_map(|r| &r.2)
            .map(|&(stage, assign)| (if name == "stage" { stage } else { assign }).as_nanos())
            .collect();
        ns.sort_unstable();
        let percentile = |p: usize| ns[(ns.len() * p).div_ceil(100) - 1];
        println!(
            "phase={name} mean_ns={} p50_ns={} p95_ns={} p99_ns={}",
            ns.iter().sum::<u128>() / ns.len() as u128,
            percentile(50),
            percentile(95),
            percentile(99)
        );
    }
}
