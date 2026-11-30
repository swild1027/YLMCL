//! Match contiguous runs of raw ZIP records even when a rebuild only
//! changed their local-header DOS timestamps. Never decompress or re-sign.
use super::*;
use std::io::{BufReader, Seek, SeekFrom};
use ylmcl_core::material_map::ZipClockMap;

pub(super) fn apply_clocks(bytes: &mut [u8], part: &MaterialChunk) -> bool {
    let Some(map) = &part.zip else {
        return false;
    };
    for &(at, clock) in &map.clocks {
        let at = at as usize;
        if bytes.get(at..at + 4) != Some(b"PK\x03\x04") {
            return false;
        }
        let Some(field) = bytes.get_mut(at + 10..at + 14) else {
            return false;
        };
        field.copy_from_slice(&clock.to_le_bytes());
    }
    true
}
pub(super) fn fingerprint(path: &Path) -> io::Result<Option<Entry>> {
    let f = fs::File::open(path)?;
    let size = f.metadata()?.len();
    let mut reader = BufReader::new(f);
    let mut signature = [0; 4];
    if size < 30 || reader.read_exact(&mut signature).is_err() || signature != *b"PK\x03\x04" {
        return Ok(None);
    }
    reader.rewind()?;
    let Ok(mut archive) = zip::ZipArchive::new(reader) else {
        return Ok(None);
    };
    if archive.is_empty() || archive.len() > 100_000 {
        return Ok(None);
    }
    let central = archive.central_directory_start();
    let mut headers = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let Ok(entry) = archive.by_index_raw(i) else {
            return Ok(None);
        };
        let key = entry.name_raw().iter().fold(2166136261u32, |v, &c| {
            (v ^ u32::from(c)).wrapping_mul(16777619)
        });
        headers.push((entry.header_start(), key));
    }
    headers.sort_unstable();
    if headers[0].0 != 0
        || central > size
        || headers.last().unwrap().0.saturating_add(30) > central
        || headers
            .windows(2)
            .any(|w| w[0].0.saturating_add(30) > w[1].0)
    {
        return Ok(None);
    }
    let mut reader = archive.into_inner();
    reader.seek(SeekFrom::Start(0))?;
    // Name-derived anchors resynchronise at unchanged record names after insertion.
    let mut cuts = vec![0];
    for &(at, key) in &headers {
        let seen = at - cuts.last().unwrap();
        if seen >= BLOCK_BYTES as u64 || (seen >= BLOCK_BYTES as u64 / 4 && key % 32 == 0) {
            cuts.push(at);
        }
    }
    cuts.push(central);
    cuts.push(size);
    let mut whole = Sha1::new();
    let mut blocks = Vec::new();
    let mut buf = vec![0; MAX_BLOCK_BYTES];
    let mut cursor = 0;
    for pair in cuts.windows(2) {
        let mut start = pair[0];
        while start < pair[1] {
            let n = (pair[1] - start).min(MAX_BLOCK_BYTES as u64) as usize;
            let bytes = &mut buf[..n];
            reader.read_exact(bytes)?;
            whole.update(&*bytes);
            let sha1 = sha1_hex(bytes);
            let end = start + n as u64;
            let mut clocks = Vec::new();
            while cursor < headers.len() && headers[cursor].0 < end {
                let at = (headers[cursor].0 - start) as usize;
                cursor += 1;
                if at + 30 > n {
                    continue;
                }
                if bytes.get(at..at + 4) != Some(b"PK\x03\x04") {
                    return Ok(None);
                }
                let field = &mut bytes[at + 10..at + 14];
                let clock = u32::from_le_bytes(field.try_into().unwrap());
                clocks.push((at as u32, clock));
                field.fill(0);
            }
            let zip = (!clocks.is_empty()).then(|| ZipClockMap {
                normalized_sha1: sha1_hex(bytes),
                clocks,
            });
            blocks.push(MaterialChunk {
                sha1,
                size: n as u32,
                zip,
            });
            start = end;
        }
    }
    if reader.read(&mut buf[..1])? != 0 {
        return Err(io::Error::other("ZIP changed during indexing"));
    }
    Ok(Some(Entry {
        path: path.into(),
        size,
        sha1: hex::encode(whole.finalize()),
        blocks,
    }))
}
