//! Delta updates: download only the parts of the new /usr image that this
//! computer does not have yet.
//!
//! The build publishes, next to the whole image, its chunks (xctl-delta,
//! crates/mkdelta): `<image>.chunks`, every different chunk compressed on its
//! own, and `<image>.chunks-index`, the list of the chunks in the order of
//! the image, with the sha256 of each and of the whole image. The index is in
//! the signed SHA256SUMS.
//!
//! Here: cut the running /usr (its dm-verity device, so what is read is
//! checked by the kernel) into chunks the same way; the chunks of the new
//! image found there are copied, the others are downloaded as HTTP ranges
//! of `.chunks` (next to each other ones in one request). The new image is
//! rebuilt as `<image>` (not compressed: systemd-sysupdate takes it as it
//! is) and its sha256 must be the one in the signed index.
//!
//! Whatever goes wrong (no chunks published, a server without ranges, a
//! hash that does not match), the whole image is downloaded as before.
//! `Delta=no` in /etc/xeeonos/update.conf turns delta updates off.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use xctl_delta::{Chunk, Hasher, Index, MAX};
use xctl_fetch::manifest::{
    STALL_LIMITS, STALL_LIMITS_CONFIG, Source, fetch_files, file_hash, manifest_hashes,
    remote_size, verify_signature,
};
use xctl_fetch::{oci, progress};

use crate::config;
use crate::util::{Result, err, output};

const MIB: u64 = 1024 * 1024;

/// Ranges closer than this are downloaded as one (the few chunks between
/// them cost less than another request).
const GAP: u64 = 256 * 1024;
/// The largest range in one request.
const RUN: u64 = 16 * MIB;
/// Ranges asked for with one address of the CDN (it changes every few
/// minutes).
const BATCH: usize = 200;
/// Above this share of the whole image, download the whole image.
const WORTH: f64 = 0.8;

/// The signed manifest of the chunks, apart from SHA256SUMS (builds
/// before delta updates download every file SHA256SUMS lists).
const MANIFEST: &str = "SHA256SUMS.delta";

/// Try to put the new /usr image into `cache` from the chunks. Returns the
/// name of the whole compressed image it replaces (not to be downloaded),
/// or None when the whole image has to be downloaded. `names`: the files
/// of the update (SHA256SUMS).
pub fn rebuild(
    source: &Source,
    cache: &Path,
    names: &[String],
    version: &str,
    keyrings: &[PathBuf],
) -> Option<String> {
    if !enabled() {
        return None;
    }
    let zst = names.iter().find(|n| is_usr_image(n))?;
    let raw = zst.strip_suffix(".zst")?;
    let index_name = format!("{raw}.chunks-index");
    let blob_name = format!("{raw}.chunks");
    let work = cache.join("delta");
    let names = Names {
        zst,
        raw,
        index: &index_name,
        blob: &blob_name,
    };
    let result = running_usr().and_then(|device| {
        try_rebuild(
            source,
            cache,
            &work,
            &device,
            &names,
            version,
            Some(keyrings),
        )
    });
    let _ = fs::remove_dir_all(&work);
    match result {
        Ok(()) => Some(zst.clone()),
        Err(e) => {
            let _ = fs::remove_file(cache.join(raw));
            println!("Delta update not possible ({e}): downloading the whole image.");
            None
        }
    }
}

/// The compressed /usr image of a version (not its verity partition).
fn is_usr_image(name: &str) -> bool {
    name.starts_with("xeeonos_") && name.contains(".usr-x86-64.") && name.ends_with(".raw.zst")
}

/// `Delta=no` in update.conf turns delta updates off.
fn enabled() -> bool {
    !fs::read_to_string(config::UPDATE_CONF)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('='))
        .any(|(k, v)| k.trim() == "Delta" && matches!(v.trim(), "no" | "false" | "0"))
}

/// The files of the /usr image in an update.
#[derive(Clone, Copy)]
struct Names<'a> {
    /// The whole image, compressed.
    zst: &'a str,
    /// The image as rebuilt here.
    raw: &'a str,
    index: &'a str,
    blob: &'a str,
}

/// `keyrings`: the keys the manifest of the chunks must be signed with
/// (None only in the tests).
fn try_rebuild(
    source: &Source,
    cache: &Path,
    work: &Path,
    device: &Path,
    names: &Names,
    version: &str,
    keyrings: Option<&[PathBuf]>,
) -> Result<()> {
    let Names {
        zst,
        raw,
        index: index_name,
        blob: blob_name,
    } = *names;

    // The manifest of the chunks, and its signature.
    let signed_dir = work.join("manifest");
    fs::create_dir_all(&signed_dir)?;
    let signature = format!("{MANIFEST}.gpg");
    let mut wanted_files = vec![MANIFEST.to_string()];
    if keyrings.is_some() {
        wanted_files.push(signature.clone());
    }
    fetch_files(source, &signed_dir, &wanted_files)
        .map_err(|_| err("no chunks published for this version"))?;
    fs::rename(signed_dir.join(MANIFEST), signed_dir.join("SHA256SUMS"))?;
    if let Some(keyrings) = keyrings {
        fs::rename(
            signed_dir.join(&signature),
            signed_dir.join("SHA256SUMS.gpg"),
        )?;
        verify_signature(&signed_dir, keyrings)?;
    }
    let manifest = fs::read_to_string(signed_dir.join("SHA256SUMS"))?;
    let hashes = manifest_hashes(&manifest);
    let signed = |name: &str| {
        hashes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, h)| h.clone())
    };
    if signed(blob_name).is_none() {
        return Err(err("the chunks are not in their manifest"));
    }
    // The index, checked against it.
    let index_hash = signed(index_name).ok_or_else(|| err("no index of the chunks"))?;
    fetch_files(source, work, &[index_name.to_string()])?;
    if file_hash(&work.join(index_name))? != index_hash {
        return Err(err("the index does not match the signed manifest"));
    }
    let index = Index::parse(&fs::read_to_string(work.join(index_name))?).map_err(err)?;
    // The rebuilt image is written uncompressed, without its runs of zeros
    // (a sparse file): that part must fit, with the downloaded chunks.
    let need = written_size(&index) + 512 * MIB;
    if let Ok(free) = crate::util::free_space(cache)
        && need > free
    {
        return Err(err(format!(
            "not enough free space to rebuild the image ({} MB needed)",
            need / MIB
        )));
    }

    // What this computer already has.
    progress::status("prepare", Some(version), "");
    println!(
        "Comparing XeeonOS {version} with the running /usr ({})...",
        device.display()
    );
    let wanted: HashSet<[u8; 32]> = index.chunks.iter().map(|c| c.hash).collect();
    let have = local_chunks(device, &wanted)?;

    // The different chunks, in the order of .chunks; those to download.
    let mut unique: Vec<&Chunk> = Vec::new();
    let mut seen = HashSet::new();
    for c in &index.chunks {
        if seen.insert(c.hash) {
            unique.push(c);
        }
    }
    unique.sort_by_key(|c| c.blob_offset);
    let missing: Vec<&Chunk> = unique
        .iter()
        .copied()
        .filter(|c| !have.contains_key(&c.hash))
        .collect();
    let runs = runs(&missing);
    let download: u64 = runs.iter().map(|(a, b)| b - a).sum();
    let kept: u64 = index
        .chunks
        .iter()
        .filter(|c| have.contains_key(&c.hash))
        .map(|c| u64::from(c.len))
        .sum();
    let whole = whole_size(source, zst);
    println!(
        "Delta update: {} of {} MiB of /usr already here; {} MiB to download{}.",
        kept / MIB,
        index.image_size / MIB,
        download.div_ceil(MIB),
        whole
            .map(|w| format!(" instead of {} MiB", w / MIB))
            .unwrap_or_default()
    );
    if let Some(w) = whole
        && download as f64 > w as f64 * WORTH
    {
        return Err(err("little to gain over the whole image"));
    }

    // Download the missing chunks, unpack them into one file.
    fs::create_dir_all(work)?;
    let parts = fetch_runs(source, work, blob_name, &runs)?;
    let fetched_path = work.join("fetched");
    let mut fetched = File::create(&fetched_path)?;
    let mut place: HashMap<[u8; 32], u64> = HashMap::new();
    let mut at = 0u64;
    for ((start, end), part) in runs.iter().zip(&parts) {
        // Every chunk whose frame is in the range, in order (also the few
        // that were only downloaded because they sit between two others).
        let from = unique.partition_point(|c| c.blob_offset < *start);
        let to = unique.partition_point(|c| c.blob_offset < *end);
        let inside = &unique[from..to];
        let mut zstd = Command::new("zstd")
            .args(["--decompress", "--stdout", "--quiet", "--"])
            .arg(part)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| err(format!("cannot run zstd: {e}")))?;
        let mut out = zstd.stdout.take().ok_or_else(|| err("zstd: no output"))?;
        let mut buf = vec![0u8; MAX];
        for c in inside {
            let data = &mut buf[..c.len as usize];
            out.read_exact(data)
                .map_err(|e| err(format!("unpacking the chunks: {e}")))?;
            if xctl_delta::sha256(data) != c.hash {
                return Err(err("a downloaded chunk does not match the index"));
            }
            if !have.contains_key(&c.hash) && !place.contains_key(&c.hash) {
                fetched.write_all(data)?;
                place.insert(c.hash, at);
                at += u64::from(c.len);
            }
        }
        drop(out);
        let _ = zstd.wait();
        fs::remove_file(part)?;
    }
    drop(fetched);

    // The new image, in order: from the running /usr or the downloaded
    // chunks. Zeros are left as holes (a sparse file).
    progress::status("verify", Some(version), "");
    let fetched = File::open(&fetched_path)?;
    let local = File::open(device)?;
    let target = cache.join(raw);
    let mut image = File::create(&target)?;
    let mut hasher = Hasher::default();
    let mut buf = vec![0u8; MAX];
    for c in &index.chunks {
        let data = &mut buf[..c.len as usize];
        match (have.get(&c.hash), place.get(&c.hash)) {
            (Some(&offset), _) => local.read_exact_at(data, offset)?,
            (None, Some(&offset)) => fetched.read_exact_at(data, offset)?,
            (None, None) => return Err(err("a chunk is missing")),
        }
        hasher.update(data);
        if data.iter().all(|&b| b == 0) {
            image.seek(SeekFrom::Current(i64::from(c.len)))?;
        } else {
            image.write_all(data)?;
        }
    }
    image.set_len(index.image_size)?;
    image.sync_all()?;
    if hasher.hex() != index.image_hash {
        return Err(err("the rebuilt image does not match the signed index"));
    }
    println!("Delta update: the new /usr image is complete and verified.");
    Ok(())
}

/// What the rebuilt image takes on disk: its chunks that are not all zeros
/// (those are skipped, the file is sparse).
fn written_size(index: &Index) -> u64 {
    let mut zero: HashMap<u32, [u8; 32]> = HashMap::new();
    index
        .chunks
        .iter()
        .filter(|c| {
            let z = zero
                .entry(c.len)
                .or_insert_with(|| xctl_delta::sha256(&vec![0u8; c.len as usize]));
            *z != c.hash
        })
        .map(|c| u64::from(c.len))
        .sum()
}

/// The device the running /usr is read from (its dm-verity device).
fn running_usr() -> Result<PathBuf> {
    let dev = output("findmnt", &["--noheadings", "--output", "SOURCE", "/usr"])?;
    // With system extensions merged, an overlay ("sysext") is mounted on top
    // of /usr: the first line is the image itself.
    let dev = dev.lines().next().unwrap_or_default().trim();
    if !dev.starts_with("/dev/") {
        return Err(err("/usr is not on a partition of its own"));
    }
    Ok(PathBuf::from(dev))
}

/// Cut the running /usr into chunks: where each wanted chunk is found.
fn local_chunks(device: &Path, wanted: &HashSet<[u8; 32]>) -> Result<HashMap<[u8; 32], u64>> {
    let file = File::open(device).map_err(|e| err(format!("{}: {e}", device.display())))?;
    let mut have = HashMap::new();
    xctl_delta::chunks(
        std::io::BufReader::with_capacity(4 * MIB as usize, file),
        |offset, data| {
            let hash = xctl_delta::sha256(data);
            if wanted.contains(&hash) {
                have.entry(hash).or_insert(offset);
            }
            Ok(())
        },
    )
    .map_err(|e| err(format!("reading {}: {e}", device.display())))?;
    Ok(have)
}

/// The byte ranges of .chunks to download (end not included): the missing
/// chunks (sorted by place), close ones together.
fn runs(missing: &[&Chunk]) -> Vec<(u64, u64)> {
    let mut runs: Vec<(u64, u64)> = Vec::new();
    for c in missing {
        let (start, end) = (c.blob_offset, c.blob_offset + u64::from(c.blob_len));
        match runs.last_mut() {
            Some(last) if start <= last.1 + GAP && end - last.0 <= RUN => last.1 = last.1.max(end),
            _ => runs.push((start, end)),
        }
    }
    runs
}

/// The size of the whole compressed image, if the source says.
fn whole_size(source: &Source, name: &str) -> Option<u64> {
    match source {
        Source::Oci(reference) => oci::Artifact::open(reference).ok()?.size(name),
        Source::Http(base) => remote_size(&format!("{base}/{name}")),
        Source::Dir(dir) => fs::metadata(dir.join(name)).ok().map(|m| m.len()),
    }
}

/// Download the ranges of .chunks, one file each (part-00000, ...).
fn fetch_runs(
    source: &Source,
    work: &Path,
    blob: &str,
    runs: &[(u64, u64)],
) -> Result<Vec<PathBuf>> {
    let parts: Vec<PathBuf> = (0..runs.len())
        .map(|i| work.join(format!("part-{i:05}")))
        .collect();
    let total: u64 = runs.iter().map(|(a, b)| b - a).sum();
    progress::downloads_begin(total);
    // Where to ask for the ranges: the file's address and its headers.
    let address = || -> Result<(String, Vec<String>)> {
        match source {
            Source::Http(base) => Ok((format!("{base}/{blob}"), Vec::new())),
            Source::Oci(reference) => {
                let artifact = oci::Artifact::open(reference)?;
                let (url, headers) = artifact
                    .url(blob)
                    .ok_or_else(|| err("the chunks are not in the update"))?;
                // The registry sends the file from another address (a CDN,
                // for a few minutes): ask where, then ask there directly.
                Ok(match redirect(&url, &headers) {
                    Some(cdn) => (cdn, Vec::new()),
                    None => (url, headers),
                })
            }
            Source::Dir(_) => Err(err("not a download")),
        }
    };
    if let Source::Dir(dir) = source {
        let file = File::open(dir.join(blob))?;
        for ((start, end), part) in runs.iter().zip(&parts) {
            let mut data = vec![0u8; (end - start) as usize];
            file.read_exact_at(&mut data, *start)?;
            fs::write(part, data)?;
        }
        return Ok(parts);
    }

    // The first range alone: the server must answer with just that part
    // (206), not the whole file.
    let (url, headers) = address()?;
    let first = ranged_args(&url, &headers, runs[0], &parts[0]);
    let code = output(
        "curl",
        &first.iter().map(String::as_str).collect::<Vec<_>>(),
    )?;
    if code.trim() != "206" {
        return Err(err(format!(
            "the server does not send parts of files (HTTP {})",
            code.trim()
        )));
    }
    // All the others with one curl (one connection) per batch, with a
    // progress line; the address is asked again for every batch.
    let first_len = runs[0].1 - runs[0].0;
    let mut done_before = first_len;
    let rest: Vec<((u64, u64), &PathBuf)> = runs.iter().copied().zip(&parts).skip(1).collect();
    for batch in rest.chunks(BATCH) {
        let (url, headers) = address()?;
        let mut config = String::new();
        for (i, (run, part)) in batch.iter().enumerate() {
            // `next` starts the options of another transfer.
            if i > 0 {
                config.push_str("next\n");
            }
            for line in config_lines(&url, &headers, *run, part) {
                config.push_str(&line);
                config.push('\n');
            }
        }
        let config_path = work.join("curl.conf");
        fs::write(&config_path, config)?;
        let mut cmd = Command::new("curl");
        cmd.arg("--config").arg(&config_path);
        let files: Vec<&PathBuf> = batch.iter().map(|(_, p)| *p).collect();
        progress::downloads_begin(total);
        progress::watch(cmd, || done_before + arrived(&files), "chunks", Some(total))?;
        done_before += arrived(&files);
    }
    for ((start, end), part) in runs.iter().zip(&parts) {
        if fs::metadata(part).map(|m| m.len()).ok() != Some(end - start) {
            return Err(err("a part of the chunks did not arrive whole"));
        }
    }
    Ok(parts)
}

/// curl options to download one range into `part`, printing the HTTP code.
fn ranged_args(url: &str, headers: &[String], run: (u64, u64), part: &Path) -> Vec<String> {
    let mut args: Vec<String> = [
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--retry",
        "5",
        "--retry-connrefused",
        "--retry-delay",
        "3",
        "--write-out",
        "%{http_code}",
        "--max-filesize",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    args.push((run.1 - run.0).to_string());
    args.extend(STALL_LIMITS.iter().map(|s| s.to_string()));
    for h in headers {
        args.push("--header".into());
        args.push(h.clone());
    }
    args.push("--range".into());
    args.push(format!("{}-{}", run.0, run.1 - 1));
    args.push("--output".into());
    args.push(part.to_string_lossy().into_owned());
    args.push(url.to_string());
    args
}

/// The same, as lines of a curl config file (one transfer).
fn config_lines(url: &str, headers: &[String], run: (u64, u64), part: &Path) -> Vec<String> {
    let mut lines: Vec<String> = [
        "fail",
        "silent",
        "show-error",
        "location",
        "retry = 5",
        "retry-connrefused",
        "retry-delay = 3",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    lines.push(format!("max-filesize = {}", run.1 - run.0));
    lines.extend(STALL_LIMITS_CONFIG.iter().map(|s| s.to_string()));
    for h in headers {
        lines.push(format!("header = {}", quote(h)));
    }
    lines.push(format!("range = {}-{}", run.0, run.1 - 1));
    lines.push(format!("output = {}", quote(&part.to_string_lossy())));
    lines.push(format!("url = {}", quote(url)));
    lines
}

/// A value of a curl config file, in double quotes.
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Where the registry redirects a download to, if it does.
fn redirect(url: &str, headers: &[String]) -> Option<String> {
    let mut args = vec![
        "--silent",
        "--output",
        "/dev/null",
        "--range",
        "0-0",
        "--write-out",
        "%{redirect_url}",
        "--connect-timeout",
        "20",
        "--max-time",
        "60",
    ];
    for h in headers {
        args.push("--header");
        args.push(h);
    }
    args.push(url);
    let to = output("curl", &args).ok()?;
    let to = to.trim();
    to.starts_with("https://").then(|| to.to_string())
}

/// How much of the parts has arrived.
fn arrived(parts: &[&PathBuf]) -> u64 {
    parts
        .iter()
        .filter_map(|p| fs::metadata(p).ok())
        .map(|m| m.len())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zeros_take_no_room() {
        let chunk = |data: &[u8]| Chunk {
            hash: xctl_delta::sha256(data),
            len: data.len() as u32,
            blob_offset: 0,
            blob_len: 0,
        };
        let index = Index {
            image_size: 7000,
            image_hash: String::new(),
            chunks: vec![
                chunk(&[1; 1000]),
                chunk(&[0; 4000]),
                chunk(&[0, 2]),
                chunk(&[0; 1998]),
            ],
        };
        assert_eq!(written_size(&index), 1002);
    }

    fn chunk(blob_offset: u64, blob_len: u32) -> Chunk {
        Chunk {
            hash: [0; 32],
            len: 1,
            blob_offset,
            blob_len,
        }
    }

    #[test]
    fn ranges() {
        let a = chunk(0, 1000);
        let b = chunk(1000 + GAP, 1000); // close enough: together
        let c = chunk(10 * MIB, 1000); // far: on its own
        assert_eq!(
            runs(&[&a, &b, &c]),
            vec![(0, 2000 + GAP), (10 * MIB, 10 * MIB + 1000)]
        );
        // No range grows past RUN.
        let many: Vec<Chunk> = (0..40).map(|i| chunk(i * MIB, MIB as u32)).collect();
        let refs: Vec<&Chunk> = many.iter().collect();
        assert!(runs(&refs).iter().all(|(s, e)| e - s <= RUN));
        assert_eq!(
            runs(&refs).iter().map(|(s, e)| e - s).sum::<u64>(),
            40 * MIB
        );
    }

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

    /// What crates/mkdelta publishes, with the zstd program.
    fn publish(image: &[u8], dir: &Path, raw: &str) {
        let mut blob = Vec::new();
        let mut places: HashMap<[u8; 32], (u64, u32)> = HashMap::new();
        let mut chunks = Vec::new();
        xctl_delta::chunks(image, |_, data| {
            let hash = xctl_delta::sha256(data);
            let (blob_offset, blob_len) = *places.entry(hash).or_insert_with(|| {
                let mut z = Command::new("zstd")
                    .args(["-q", "-c"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap();
                z.stdin.take().unwrap().write_all(data).unwrap();
                let frame = z.wait_with_output().unwrap().stdout;
                let place = (blob.len() as u64, frame.len() as u32);
                blob.extend_from_slice(&frame);
                place
            });
            chunks.push(Chunk {
                hash,
                len: data.len() as u32,
                blob_offset,
                blob_len,
            });
            Ok(())
        })
        .unwrap();
        let index = Index {
            image_size: image.len() as u64,
            image_hash: xctl_delta::hex(&xctl_delta::sha256(image)),
            chunks,
        };
        fs::write(dir.join(format!("{raw}.chunks")), blob).unwrap();
        let index_name = format!("{raw}.chunks-index");
        fs::write(dir.join(&index_name), index.to_text()).unwrap();
        let hash = xctl_delta::hex(&xctl_delta::sha256(index.to_text().as_bytes()));
        let blob_hash = xctl_delta::hex(&xctl_delta::sha256(
            &fs::read(dir.join(format!("{raw}.chunks"))).unwrap(),
        ));
        fs::write(
            dir.join(MANIFEST),
            format!("{blob_hash}  {raw}.chunks\n{hash}  {index_name}\n"),
        )
        .unwrap();
    }

    /// Rebuild a new image from an old one and the published chunks (from
    /// a directory, or from $XCTL_TEST_HTTP serving that directory).
    #[test]
    fn rebuild_from_chunks() {
        // $XCTL_TEST_HTTP: a web server (tools/ci/http-server.py) serving
        // $XCTL_TEST_DIR/src.
        let base = std::env::var_os("XCTL_TEST_DIR").map_or_else(
            || std::env::temp_dir().join(format!("xctl-delta-test-{}", std::process::id())),
            PathBuf::from,
        );
        let (src, cache) = (base.join("src"), base.join("cache"));
        fs::create_dir_all(&src).unwrap();
        let old = noise(6 << 20, 5);
        // The new image: a changed part, a new part, zeros, the old end.
        let mut new = old[..2 << 20].to_vec();
        new.extend(noise(300_000, 8));
        new.extend(vec![0u8; 1 << 20]);
        new.extend_from_slice(&old[3 << 20..5 << 20]);
        // Another change far from the first: two ranges to download.
        new.extend(noise(200_000, 11));
        new.extend_from_slice(&old[5 << 20..]);
        fs::write(base.join("old"), &old).unwrap();
        let raw = "xeeonos_2.usr-x86-64.abcd.raw";
        publish(&new, &src, raw);
        let names = Names {
            zst: "xeeonos_2.usr-x86-64.abcd.raw.zst",
            raw,
            index: &format!("{raw}.chunks-index"),
            blob: &format!("{raw}.chunks"),
        };
        let mut sources = vec![Source::Dir(src.clone())];
        if let Ok(url) = std::env::var("XCTL_TEST_HTTP") {
            sources.push(Source::parse(&url));
        }
        for source in sources {
            let _ = fs::remove_dir_all(&cache);
            fs::create_dir_all(&cache).unwrap();
            try_rebuild(
                &source,
                &cache,
                &cache.join("delta"),
                &base.join("old"),
                &names,
                "2",
                None,
            )
            .unwrap();
            assert!(fs::read(cache.join(raw)).unwrap() == new, "{source:?}");
        }
        // Damaged chunks are noticed.
        let blob = src.join(names.blob);
        let damaged: Vec<u8> = fs::read(&blob).unwrap().iter().map(|b| b ^ 0x55).collect();
        fs::write(&blob, damaged).unwrap();
        let _ = fs::remove_dir_all(&cache);
        fs::create_dir_all(&cache).unwrap();
        let source = Source::Dir(src.clone());
        assert!(
            try_rebuild(
                &source,
                &cache,
                &cache.join("delta"),
                &base.join("old"),
                &names,
                "2",
                None,
            )
            .is_err()
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn names() {
        assert!(is_usr_image("xeeonos_26.12.1.usr-x86-64.0123abcd.raw.zst"));
        assert!(!is_usr_image(
            "xeeonos_26.12.1.usr-x86-64-verity.0123abcd.raw.zst"
        ));
        assert!(!is_usr_image("xeeonos_26.12.1.efi"));
        assert_eq!(quote(r#"a "b" \c"#), r#""a \"b\" \\c""#);
    }
}
