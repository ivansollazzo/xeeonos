//! mkdelta: the chunks of a /usr image, for delta updates.
//!
//!   mkdelta <image.raw> <output dir>
//!
//! writes <output dir>/<image>.chunks (every different chunk once, each a
//! zstd frame of its own, in the order they first appear) and
//! <output dir>/<image>.chunks-index (see xctl/crates/xctl-delta).

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;

use xctl_delta::{Chunk, Index, chunks, hex, sha256};

/// zstd level: slow to compress (once, in the build), fast to decompress.
const LEVEL: i32 = 19;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, image, out] = &args[..] else {
        eprintln!("usage: mkdelta <image.raw> <output dir>");
        std::process::exit(2);
    };
    if let Err(e) = run(Path::new(image), Path::new(out)) {
        eprintln!("mkdelta: {e}");
        std::process::exit(1);
    }
}

fn run(image: &Path, out: &Path) -> std::io::Result<()> {
    let data = fs::read(image)?;
    let name = image.file_name().unwrap().to_string_lossy().into_owned();

    // The chunks, in the order of the image, and the different ones.
    let mut order: Vec<([u8; 32], usize, usize)> = Vec::new();
    let mut unique: Vec<(usize, usize)> = Vec::new();
    let mut slot: HashMap<[u8; 32], usize> = HashMap::new();
    chunks(&data[..], |offset, chunk| {
        let hash = sha256(chunk);
        let start = offset as usize;
        slot.entry(hash).or_insert_with(|| {
            unique.push((start, chunk.len()));
            unique.len() - 1
        });
        order.push((hash, start, chunk.len()));
        Ok(())
    })?;

    // Compress the different chunks, on every processor.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let per = unique.len().div_ceil(threads).max(1);
    let frames: Vec<Vec<u8>> = std::thread::scope(|s| {
        let parts: Vec<_> = unique
            .chunks(per)
            .map(|part| {
                let data = &data;
                s.spawn(move || {
                    part.iter()
                        .map(|&(start, len)| {
                            zstd::bulk::compress(&data[start..start + len], LEVEL)
                                .expect("zstd failed")
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        parts
            .into_iter()
            .flat_map(|p| p.join().expect("compression thread failed"))
            .collect()
    });

    // .chunks: the frames one after the other; where each one starts.
    let mut blob = std::io::BufWriter::new(fs::File::create(out.join(format!("{name}.chunks")))?);
    let mut places = Vec::with_capacity(frames.len());
    let mut at = 0u64;
    for frame in &frames {
        blob.write_all(frame)?;
        places.push((at, frame.len() as u32));
        at += frame.len() as u64;
    }
    blob.flush()?;

    let index = Index {
        image_size: data.len() as u64,
        image_hash: hex(&sha256(&data)),
        chunks: order
            .iter()
            .map(|(hash, _, len)| {
                let (blob_offset, blob_len) = places[slot[hash]];
                Chunk {
                    hash: *hash,
                    len: *len as u32,
                    blob_offset,
                    blob_len,
                }
            })
            .collect(),
    };
    fs::write(out.join(format!("{name}.chunks-index")), index.to_text())?;
    println!(
        "{name}: {} MiB in {} chunks, {} different, {} MiB compressed",
        data.len() >> 20,
        order.len(),
        unique.len(),
        at >> 20
    );
    Ok(())
}
