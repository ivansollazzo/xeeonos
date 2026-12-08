//! Delta updates: the /usr image cut into content-defined chunks.
//!
//! The image of a version is cut where its content says so (FastCDC: a
//! rolling "gear" hash over the bytes; a cut where the hash has enough zero
//! bits), so the same files give the same chunks in two versions even when
//! everything around them moved. Chunks are 16 KiB to 256 KiB, 64 KiB on
//! average: the size that measured best on real XeeonOS images (an update
//! within one Arch snapshot needs 8-15% of the image, a new snapshot about a
//! third).
//!
//! For every version the build publishes, next to the whole image
//! (crates/mkdelta, docs/updates.md):
//!
//!   <image>.chunks        every different chunk once, each compressed on its
//!                         own (one zstd frame), one after the other
//!   <image>.chunks-index  the list below, in the signed SHA256SUMS
//!
//! The index, one line per chunk in the order of the image:
//!
//!   xeeonos-chunks 1 <image size> <image sha256>
//!   <chunk sha256> <length> <offset in .chunks> <compressed length>
//!   ...
//!
//! `xctl update` cuts the running /usr the same way, keeps the chunks it
//! already has, downloads only the others (HTTP ranges of .chunks) and
//! rebuilds the image, then checks its sha256 against the signed index.
//! This crate is the part both sides share: the cutting and the index.

use std::io::{self, Read};

use sha2::{Digest, Sha256};

/// Smallest, average and largest chunk.
pub const MIN: usize = 16 * 1024;
pub const AVG: usize = 64 * 1024;
pub const MAX: usize = 256 * 1024;

/// The first line of an index.
const MAGIC: &str = "xeeonos-chunks 1";

/// 256 fixed pseudo-random numbers, one per byte value (the "gear").
/// Always the same: both sides must cut in the same places.
fn gear() -> [u64; 256] {
    let mut t = [0u64; 256];
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    for v in t.iter_mut() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *v = x;
    }
    t
}

/// Where the next chunk of `data` ends. `data` holds at least MAX bytes, or
/// everything that is left.
fn cut(data: &[u8], gear: &[u64; 256]) -> usize {
    if data.len() <= MIN {
        return data.len();
    }
    let bits = AVG.trailing_zeros();
    // Harder to cut before the average size, easier after it ("normalized"
    // chunking): most chunks end up close to the average.
    let mask_small: u64 = ((1u64 << (bits + 2)) - 1) << (64 - bits - 2);
    let mask_large: u64 = ((1u64 << (bits - 2)) - 1) << (64 - bits + 2);
    let end = data.len().min(MAX);
    let mut h: u64 = 0;
    for (i, &byte) in data.iter().enumerate().take(end).skip(MIN) {
        h = (h << 1).wrapping_add(gear[byte as usize]);
        let mask = if i < AVG { mask_small } else { mask_large };
        if h & mask == 0 {
            return i + 1;
        }
    }
    end
}

/// Cut everything `reader` gives into chunks, calling `each(offset, chunk)`
/// in order. Reads a few MB at a time, whatever the size of the image.
pub fn chunks<R: Read>(
    mut reader: R,
    mut each: impl FnMut(u64, &[u8]) -> io::Result<()>,
) -> io::Result<()> {
    let gear = gear();
    let mut buf = vec![0u8; 16 * MAX];
    let (mut start, mut filled) = (0usize, 0usize);
    let mut offset = 0u64;
    let mut eof = false;
    loop {
        if !eof && filled - start < MAX {
            // Move what is left to the front, then fill up.
            buf.copy_within(start..filled, 0);
            filled -= start;
            start = 0;
            while filled < buf.len() {
                match reader.read(&mut buf[filled..]) {
                    Ok(0) => {
                        eof = true;
                        break;
                    }
                    Ok(n) => filled += n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(e),
                }
            }
        }
        if start == filled {
            return Ok(());
        }
        let len = cut(&buf[start..filled], &gear);
        each(offset, &buf[start..start + len])?;
        offset += len as u64;
        start += len;
    }
}

/// The SHA-256 of some bytes.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// A SHA-256 computed piece by piece (the whole image while it is written).
#[derive(Default)]
pub struct Hasher(Sha256);

impl Hasher {
    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }
    pub fn hex(self) -> String {
        hex(&self.0.finalize())
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

/// One chunk of the image, and where its compressed copy is in .chunks.
#[derive(Debug, Clone, PartialEq)]
pub struct Chunk {
    pub hash: [u8; 32],
    pub len: u32,
    pub blob_offset: u64,
    pub blob_len: u32,
}

/// The index of an image.
#[derive(Debug, Clone, PartialEq)]
pub struct Index {
    pub image_size: u64,
    /// SHA-256 of the whole image, in hex.
    pub image_hash: String,
    /// In the order of the image.
    pub chunks: Vec<Chunk>,
}

impl Index {
    pub fn to_text(&self) -> String {
        let mut text = format!("{MAGIC} {} {}\n", self.image_size, self.image_hash);
        for c in &self.chunks {
            text.push_str(&format!(
                "{} {} {} {}\n",
                hex(&c.hash),
                c.len,
                c.blob_offset,
                c.blob_len
            ));
        }
        text
    }

    /// Read an index, refusing anything inconsistent (the sizes must add up
    /// to the image, the same chunk is always at the same place in .chunks).
    pub fn parse(text: &str) -> Result<Index, String> {
        let mut lines = text.lines();
        let head = lines.next().unwrap_or_default();
        let rest = head
            .strip_prefix(MAGIC)
            .ok_or("not a XeeonOS chunk index")?;
        let mut words = rest.split_whitespace();
        let image_size: u64 = words
            .next()
            .and_then(|w| w.parse().ok())
            .ok_or("chunk index: no image size")?;
        let image_hash = words
            .next()
            .filter(|h| unhex(h).is_some())
            .ok_or("chunk index: no image hash")?
            .to_string();
        let mut chunks = Vec::new();
        let mut total = 0u64;
        let mut seen = std::collections::HashMap::new();
        for line in lines {
            let w: Vec<&str> = line.split_whitespace().collect();
            let chunk = match w[..] {
                [h, l, o, c] => Chunk {
                    hash: unhex(h).ok_or("chunk index: bad hash")?,
                    len: l.parse().map_err(|_| "chunk index: bad length")?,
                    blob_offset: o.parse().map_err(|_| "chunk index: bad offset")?,
                    blob_len: c.parse().map_err(|_| "chunk index: bad length")?,
                },
                _ => return Err(format!("chunk index: bad line: {line}")),
            };
            if chunk.len == 0 || chunk.len as usize > MAX || chunk.blob_len == 0 {
                return Err(format!("chunk index: bad chunk: {line}"));
            }
            let place = (chunk.blob_offset, chunk.blob_len, chunk.len);
            if *seen.entry(chunk.hash).or_insert(place) != place {
                return Err(format!("chunk index: chunk listed twice: {line}"));
            }
            total += u64::from(chunk.len);
            chunks.push(chunk);
        }
        if total != image_size {
            return Err("chunk index: the chunks do not add up to the image".into());
        }
        Ok(Index {
            image_size,
            image_hash,
            chunks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Some bytes that look random, always the same.
    fn noise(len: usize, seed: u64) -> Vec<u8> {
        let mut x = seed | 1;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect()
    }

    fn cut_all(data: &[u8]) -> Vec<(u64, Vec<u8>)> {
        let mut out = Vec::new();
        chunks(data, |o, c| {
            out.push((o, c.to_vec()));
            Ok(())
        })
        .unwrap();
        out
    }

    #[test]
    fn chunk_sizes() {
        let data = noise(8 << 20, 7);
        let all = cut_all(&data);
        // Everything, in order.
        let joined: Vec<u8> = all.iter().flat_map(|(_, c)| c.clone()).collect();
        assert_eq!(joined, data);
        assert!(all.iter().all(|(_, c)| c.len() <= MAX));
        assert!(all[..all.len() - 1].iter().all(|(_, c)| c.len() >= MIN));
        let avg = data.len() / all.len();
        assert!(avg > AVG / 2 && avg < AVG * 2, "average {avg}");
        assert!(cut_all(&[]).is_empty());
        assert_eq!(cut_all(&[1, 2, 3]).len(), 1);
    }

    #[test]
    fn same_content_same_chunks() {
        // Bytes inserted at the start only change the first chunks.
        let data = noise(4 << 20, 3);
        let mut moved = noise(1000, 9);
        moved.extend_from_slice(&data);
        let a: std::collections::HashSet<[u8; 32]> =
            cut_all(&data).iter().map(|(_, c)| sha256(c)).collect();
        let b = cut_all(&moved);
        let shared = b.iter().filter(|(_, c)| a.contains(&sha256(c))).count();
        assert!(shared + 2 >= b.len(), "{shared} of {}", b.len());
    }

    #[test]
    fn index_text() {
        let index = Index {
            image_size: 70000,
            image_hash: hex(&sha256(b"image")),
            chunks: vec![
                Chunk {
                    hash: sha256(b"a"),
                    len: 65536,
                    blob_offset: 0,
                    blob_len: 100,
                },
                Chunk {
                    hash: sha256(b"b"),
                    len: 4464,
                    blob_offset: 100,
                    blob_len: 50,
                },
            ],
        };
        assert_eq!(Index::parse(&index.to_text()), Ok(index.clone()));
        let mut bad = index.clone();
        bad.image_size = 1;
        assert!(Index::parse(&bad.to_text()).is_err());
        let mut twice = index.clone();
        twice.chunks[1].hash = twice.chunks[0].hash;
        assert!(Index::parse(&twice.to_text()).is_err());
        assert!(Index::parse("something else").is_err());
    }
}
