//! One immutable part is the compression boundary. The binary directory keeps
//! transport frame boundaries and timestamp strings without a JSON projection.
use anyhow::{anyhow, ensure, Context, Result};
use control_plane_contracts::ports::{ClientTrajectoryArchiveFrame, ClientTrajectoryFrameKind};
use flate2::{write::ZlibEncoder, Compression, Decompress, FlushDecompress, Status};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Write;

// CAD1 checksum domain stays at 1 even after sealing. 4 is a segment row.
pub(super) const VERSION: i16 = 1;
pub(super) const ZSTD_VERSION: i16 = 5;

pub(super) fn inline(version: i16) -> bool {
    matches!(version, VERSION | ZSTD_VERSION)
}

// Pin writers to 1 during a rolling reader upgrade. Switching back only affects
// future appends; never remove v5 readers while v5 parts remain.
pub(super) fn write_version() -> Result<i16> {
    static VERSION_SETTING: std::sync::OnceLock<Option<i16>> = std::sync::OnceLock::new();
    VERSION_SETTING
        .get_or_init(
            || match std::env::var("FLOWBASE_CLIENT_ARCHIVE_INLINE_VERSION") {
                Err(std::env::VarError::NotPresent) => Some(ZSTD_VERSION),
                Ok(value) if value == "5" => Some(ZSTD_VERSION),
                Ok(value) if value == "1" => Some(VERSION),
                _ => None,
            },
        )
        .context("FLOWBASE_CLIENT_ARCHIVE_INLINE_VERSION must be 1 or 5")
}

const MAGIC: &[u8; 4] = b"CAD1";

pub(super) struct EncodedPart {
    pub directory: Vec<u8>,
    pub bytes: Vec<u8>,
    pub raw_byte_length: i64,
    pub checksum: Vec<u8>,
}

pub(super) struct Part<'a> {
    pub version: i16,
    pub frames: &'a Value,
    pub directory: Option<&'a [u8]>,
    pub bytes: &'a [u8],
    pub raw_byte_length: Option<i64>,
    pub checksum: Option<&'a [u8]>,
    pub first_sequence: i64,
    pub last_sequence: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Wire,
    LegacyJson,
    LegacyPayloadJson,
}

pub(super) struct DecodedFrame {
    pub frame: ClientTrajectoryArchiveFrame,
    pub format: Format,
}

// Only the level-1 streaming workspace survives on the synchronous worker.
// Output belongs to the append, and no TLS borrow crosses a database await.
fn compress_zstd(frames: &[ClientTrajectoryArchiveFrame]) -> Result<Vec<u8>> {
    use std::cell::RefCell;
    use zstd::stream::raw::{Encoder, Operation, OutBuffer};
    thread_local! {
        static ENCODER: RefCell<Option<Encoder<'static>>> = const { RefCell::new(None) };
    }
    ENCODER.with(|slot| {
        let mut encoder = match slot.take() {
            Some(mut encoder) => {
                encoder.reinit()?;
                encoder
            }
            None => {
                let mut encoder = Encoder::new(1)?;
                // Match DEFLATE's 32 KiB history, not Zstd's much larger
                // default workspace per executor thread. Input is unbounded.
                encoder.set_parameter(zstd::stream::raw::CParameter::WindowLog(15))?;
                encoder
            }
        };
        let length: usize = frames.iter().map(|frame| frame.bytes.len()).sum();
        encoder.set_pledged_src_size(Some(length.try_into()?))?;
        let mut bytes = Vec::new();
        let mut buffer = [0; 8192];
        for frame in frames {
            let mut input = frame.bytes.as_slice();
            while !input.is_empty() {
                let status = encoder.run_on_buffers(input, &mut buffer)?;
                ensure!(
                    status.bytes_read != 0 || status.bytes_written != 0,
                    "archive compression stalled"
                );
                bytes.extend_from_slice(&buffer[..status.bytes_written]);
                input = &input[status.bytes_read..];
            }
        }
        loop {
            let mut output = OutBuffer::around(&mut buffer[..]);
            let remaining = encoder.finish(&mut output, true)?;
            let written = output.pos();
            bytes.extend_from_slice(&buffer[..written]);
            if remaining == 0 {
                break;
            }
            ensure!(written != 0, "archive compression finish stalled");
        }
        slot.replace(Some(encoder));
        Ok(bytes)
    })
}

pub(super) struct StagedPart<'a> {
    frames: &'a [ClientTrajectoryArchiveFrame],
    bytes: Vec<u8>,
}

pub(super) fn stage(
    frames: &[ClientTrajectoryArchiveFrame],
    version: i16,
) -> Result<StagedPart<'_>> {
    ensure!(!frames.is_empty(), "client archive empty part");
    let bytes = match version {
        VERSION => {
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
            for frame in frames {
                encoder.write_all(&frame.bytes)?;
            }
            encoder.finish()?
        }
        ZSTD_VERSION => compress_zstd(frames)?,
        _ => anyhow::bail!("unknown client archive inline codec version {version}"),
    };
    Ok(StagedPart { frames, bytes })
}

#[cfg(any(test, feature = "storage-maintenance"))]
pub(super) fn encode(frames: &[ClientTrajectoryArchiveFrame]) -> Result<EncodedPart> {
    stage(frames, VERSION)?.finish(None)
}

impl StagedPart<'_> {
    pub(super) fn assign(self, persisted: i64) -> Result<EncodedPart> {
        self.finish(Some(persisted))
    }

    // Sequence-dependent CAD1 must precede raw bytes in the original SHA-256.
    fn finish(self, persisted: Option<i64>) -> Result<EncodedPart> {
        let frames = self.frames;
        let mut directory = MAGIC.to_vec();
        put_uint(&mut directory, frames.len().try_into()?);
        let mut raw_length: usize = 0;
        let mut previous = 0;
        for (index, frame) in frames.iter().enumerate() {
            let sequence = match persisted {
                Some(base) => base
                    .checked_add(i64::try_from(index)? + 1)
                    .context("client archive sequence exhausted")?,
                None => frame.sequence,
            };
            ensure!(sequence > previous, "archive sequence order invalid");
            put_uint(&mut directory, sequence.try_into()?);
            directory.push(match frame.kind {
                ClientTrajectoryFrameKind::Request => 0,
                ClientTrajectoryFrameKind::ResponseJson => 1,
                ClientTrajectoryFrameKind::ResponseSse => 2,
            });
            put_uint(&mut directory, raw_length.try_into()?);
            put_uint(&mut directory, frame.bytes.len().try_into()?);
            put_uint(&mut directory, frame.observed_at.len().try_into()?);
            directory.extend_from_slice(frame.observed_at.as_bytes());
            raw_length = raw_length
                .checked_add(frame.bytes.len())
                .context("archive raw length overflow")?;
            previous = sequence;
        }
        let mut digest = Sha256::new();
        digest.update(VERSION.to_le_bytes());
        digest.update(&directory);
        for frame in frames {
            digest.update(&frame.bytes);
        }
        Ok(EncodedPart {
            directory,
            bytes: self.bytes,
            raw_byte_length: raw_length.try_into()?,
            checksum: digest.finalize().to_vec(),
        })
    }
}

pub(super) fn decode(part: Part<'_>) -> Result<Vec<DecodedFrame>> {
    let frames = match part.version {
        0 => decode_original(part.frames, part.bytes)?,
        VERSION | ZSTD_VERSION => decode_compressed(&part)?,
        other => anyhow::bail!("unknown client archive codec version {other}"),
    };
    ensure!(!frames.is_empty(), "archive directory empty");
    ensure!(
        frames.first().map(|f| f.frame.sequence) == Some(part.first_sequence)
            && frames.last().map(|f| f.frame.sequence) == Some(part.last_sequence),
        "archive part sequence bounds mismatch"
    );
    let mut previous = 0;
    for frame in &frames {
        ensure!(
            frame.frame.sequence > previous,
            "archive sequence order invalid"
        );
        previous = frame.frame.sequence;
    }
    Ok(frames)
}

fn decode_compressed(part: &Part<'_>) -> Result<Vec<DecodedFrame>> {
    let raw = decompress_raw(part)?;
    decode_raw(part, &raw, i64::MIN, usize::MAX)
}

pub(super) fn decompress_raw(part: &Part<'_>) -> Result<Vec<u8>> {
    ensure!(
        inline(part.version),
        "unknown client archive inline codec version {}",
        part.version
    );
    let raw_length: usize = part
        .raw_byte_length
        .context("archive raw length missing")?
        .try_into()
        .context("archive raw length invalid")?;
    if part.version == ZSTD_VERSION {
        // A skippable Zstd frame must not pass for an empty original.
        ensure!(
            part.bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]),
            "archive Zstd frame truncated or invalid"
        );
        return super::archive_block::decompress_zstd(part.bytes, raw_length, &[]);
    }
    // Bound decompression by the recorded original length, never by a task-wide
    // capacity policy. Require StreamEnd so a truncated zlib trailer cannot
    // masquerade as a successful read of the correct number of original bytes.
    let mut decoder = Decompress::new(true);
    let mut raw = Vec::new();
    loop {
        let mut buffer = [0; 8192];
        let before_in = decoder.total_in();
        let before_out = decoder.total_out();
        let input_offset = usize::try_from(before_in)?;
        let status = decoder
            .decompress(
                &part.bytes[input_offset..],
                &mut buffer,
                FlushDecompress::None,
            )
            .context("archive compression decode failed")?;
        let written = usize::try_from(decoder.total_out() - before_out)?;
        raw.extend_from_slice(&buffer[..written]);
        ensure!(raw.len() <= raw_length, "archive raw length mismatch");
        if status == Status::StreamEnd {
            break;
        }
        ensure!(
            decoder.total_in() > before_in || written > 0,
            "archive compressed bytes truncated"
        );
    }
    ensure!(raw.len() == raw_length, "archive raw length mismatch");
    ensure!(
        decoder.total_in() == u64::try_from(part.bytes.len())?,
        "archive compressed bytes truncated or trailing"
    );
    Ok(raw)
}

/// Authenticate and validate the entire original anchor even when only a page
/// subset is materialized. Versions 2/3 retain the version-1 CAD1 checksum.
pub(super) fn decode_raw(
    part: &Part<'_>,
    raw: &[u8],
    cursor: i64,
    limit: usize,
) -> Result<Vec<DecodedFrame>> {
    decode_raw_with_count(part, raw, cursor, limit).map(|(frames, _)| frames)
}

pub(super) fn decode_raw_with_count(
    part: &Part<'_>,
    raw: &[u8],
    cursor: i64,
    limit: usize,
) -> Result<(Vec<DecodedFrame>, usize)> {
    ensure!(
        matches!(part.version, VERSION | 2 | 3 | ZSTD_VERSION),
        "unknown client archive codec version {}",
        part.version
    );
    let directory = part.directory.context("archive directory missing")?;
    let raw_length: usize = part
        .raw_byte_length
        .context("archive raw length missing")?
        .try_into()
        .context("archive raw length invalid")?;
    ensure!(raw.len() == raw_length, "archive raw length mismatch");
    let expected_checksum = part.checksum.context("archive checksum missing")?;
    ensure!(
        expected_checksum.len() == 32,
        "archive checksum length invalid"
    );
    ensure!(
        checksum(directory, raw) == expected_checksum,
        "archive checksum mismatch"
    );
    let mut reader = DirectoryReader {
        bytes: directory,
        offset: 0,
    };
    ensure!(
        reader.take(MAGIC.len())? == MAGIC,
        "archive directory header invalid"
    );
    let count = reader.size()?;
    // Every entry requires at least sequence, kind, offset, length and time
    // length. Reject impossible counts before reserving or iterating them.
    ensure!(
        count > 0 && count <= reader.remaining() / 5,
        "archive directory count invalid"
    );
    let mut frames = Vec::new();
    let mut previous_end = 0;
    let mut previous_sequence = 0;
    let mut first_sequence = None;
    for _ in 0..count {
        let sequence = i64::try_from(reader.uint()?).context("archive sequence invalid")?;
        let kind = match reader.take(1)?[0] {
            0 => ClientTrajectoryFrameKind::Request,
            1 => ClientTrajectoryFrameKind::ResponseJson,
            2 => ClientTrajectoryFrameKind::ResponseSse,
            _ => anyhow::bail!("archive frame kind invalid"),
        };
        let offset = reader.size()?;
        let length = reader.size()?;
        let time_length = reader.size()?;
        let observed_at = std::str::from_utf8(reader.take(time_length)?)
            .context("archive timestamp encoding invalid")?;
        ensure!(offset == previous_end, "archive frame offset invalid");
        let end = offset
            .checked_add(length)
            .context("archive frame bounds overflow")?;
        let bytes = raw
            .get(offset..end)
            .context("archive frame out of bounds")?;
        ensure!(
            sequence > previous_sequence,
            "archive sequence order invalid"
        );
        first_sequence.get_or_insert(sequence);
        previous_sequence = sequence;
        if sequence > cursor && frames.len() < limit {
            frames.push(DecodedFrame {
                frame: ClientTrajectoryArchiveFrame {
                    sequence,
                    kind,
                    observed_at: observed_at.to_owned(),
                    bytes: bytes.to_vec(),
                },
                format: Format::Wire,
            });
        }
        previous_end = end;
    }
    ensure!(reader.remaining() == 0, "archive directory trailing bytes");
    ensure!(
        previous_end == raw.len(),
        "archive directory raw length mismatch"
    );
    ensure!(
        first_sequence == Some(part.first_sequence) && previous_sequence == part.last_sequence,
        "archive part sequence bounds mismatch"
    );
    Ok((frames, count))
}

fn decode_original(directory: &Value, raw: &[u8]) -> Result<Vec<DecodedFrame>> {
    let entries = directory
        .as_array()
        .context("archive original directory invalid")?;
    let mut frames = Vec::new();
    let mut previous_end = 0;
    for entry in entries {
        let offset: usize = entry["offset"]
            .as_u64()
            .context("archive frame offset missing")?
            .try_into()?;
        let length: usize = entry["length"]
            .as_u64()
            .context("archive frame length missing")?
            .try_into()?;
        ensure!(offset == previous_end, "archive frame offset invalid");
        let end = offset
            .checked_add(length)
            .context("archive frame bounds overflow")?;
        let bytes = raw
            .get(offset..end)
            .context("archive frame out of bounds")?
            .to_vec();
        let format = match entry["format"].as_str() {
            None | Some("wire") => Format::Wire,
            Some("legacy_json") => Format::LegacyJson,
            Some("legacy_payload_json") => Format::LegacyPayloadJson,
            Some(_) => anyhow::bail!("archive original frame format unknown"),
        };
        frames.push(DecodedFrame {
            frame: ClientTrajectoryArchiveFrame {
                sequence: entry["sequence"]
                    .as_i64()
                    .context("archive sequence missing")?,
                kind: serde_json::from_value(entry["kind"].clone())?,
                observed_at: entry["observed_at"].as_str().unwrap_or_default().to_owned(),
                bytes,
            },
            format,
        });
        previous_end = end;
    }
    ensure!(
        previous_end == raw.len(),
        "archive directory raw length mismatch"
    );
    Ok(frames)
}

fn checksum(directory: &[u8], raw: &[u8]) -> Vec<u8> {
    let mut digest = Sha256::new();
    digest.update(VERSION.to_le_bytes());
    digest.update(directory);
    digest.update(raw);
    digest.finalize().to_vec()
}

fn put_uint(bytes: &mut Vec<u8>, mut value: u64) {
    while value >= 128 {
        bytes.push((value as u8 & 127) | 128);
        value >>= 7;
    }
    bytes.push(value as u8);
}

struct DirectoryReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}
impl<'a> DirectoryReader<'a> {
    fn remaining(&self) -> usize {
        self.bytes.len() - self.offset
    }
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self
            .offset
            .checked_add(count)
            .context("archive directory bounds overflow")?;
        let bytes = self
            .bytes
            .get(self.offset..end)
            .context("archive directory truncated")?;
        self.offset = end;
        Ok(bytes)
    }
    fn uint(&mut self) -> Result<u64> {
        let mut value = 0;
        for index in 0..10 {
            let byte = self.take(1)?[0];
            ensure!(index < 9 || byte <= 1, "archive directory integer overflow");
            value |= u64::from(byte & 127) << (index * 7);
            if byte & 128 == 0 {
                ensure!(
                    index == 0 || byte != 0,
                    "archive directory integer noncanonical"
                );
                return Ok(value);
            }
        }
        Err(anyhow!("archive directory integer overflow"))
    }
    fn size(&mut self) -> Result<usize> {
        self.uint()?
            .try_into()
            .context("archive directory length overflow")
    }
}

#[cfg(test)]
#[path = "_tests/archive_codec.rs"]
mod tests;
