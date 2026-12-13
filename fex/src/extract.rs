//! Unpacks a downloaded fex zip from disk into a directory, one entry at a time, so a transfer of
//! any size (a video, a folder of files) never has to fit in memory.
//!
//! The phone's library writes the zip in streaming mode (flag bit 3: sizes and CRC in a data
//! descriptor after each entry, zeros in the local headers), so entries are found through the
//! central directory, which has the real sizes. Store and Deflate are supported, and Zip64 (sizes
//! or offsets over 4 GiB, more than 65 535 entries). Encryption is not.
//!
//! Entry names are untrusted: each is reduced to a relative path with no `..`, never overwrites an
//! existing file (a numbered name is used instead), and only regular files are created.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

use crate::zip::{CDH_SIG, Crc32, EOCD_SIG, LFH_SIG, METHOD_DEFLATE, METHOD_STORE};

const ZIP64_LOCATOR_SIG: u32 = 0x0706_4b50;
const ZIP64_EOCD_SIG: u32 = 0x0606_4b50;
const MAX_ENTRIES: u64 = 100_000;
/// The central directory is read into memory; this bounds it.
const MAX_CENTRAL_DIRECTORY: u64 = 64 * 1024 * 1024;
const CHUNK: usize = 256 * 1024;

/// A file written by [`extract_to_dir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extracted {
    pub path: PathBuf,
    pub size: u64,
}

struct CdEntry {
    name: String,
    flags: u16,
    method: u16,
    crc: u32,
    csize: u64,
    usize_: u64,
    local: u64,
}

fn le16(b: &[u8], at: usize) -> Result<u16> {
    let s = b.get(at..at + 2).context("zip: truncated")?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn le32(b: &[u8], at: usize) -> Result<u32> {
    let s = b.get(at..at + 4).context("zip: truncated")?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn le64(b: &[u8], at: usize) -> Result<u64> {
    let s = b.get(at..at + 8).context("zip: truncated")?;
    Ok(u64::from_le_bytes(s.try_into().expect("8 bytes")))
}

/// Writes every file in the zip at `archive` below `dir` and returns what it wrote. A failure
/// removes the entry being written; entries finished before it stay.
pub fn extract_to_dir(archive: &Path, dir: &Path) -> Result<Vec<Extracted>> {
    let mut file = File::open(archive).with_context(|| format!("opening {}", archive.display()))?;
    let len = file.metadata()?.len();
    let entries = read_central_directory(&mut file, len)?;
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut done = Vec::new();
    for entry in entries.iter().filter(|e| !e.name.ends_with('/')) {
        done.push(extract_entry(&mut file, entry, dir)?);
    }
    Ok(done)
}

fn read_central_directory(f: &mut File, len: u64) -> Result<Vec<CdEntry>> {
    if len < 22 {
        bail!("zip: too short");
    }
    let tail_len = len.min(22 + 0xFFFF);
    f.seek(SeekFrom::Start(len - tail_len))?;
    let mut tail = vec![0u8; tail_len as usize];
    f.read_exact(&mut tail)?;
    let eocd = (0..=tail.len() - 22)
        .rev()
        .find(|&i| le32(&tail, i).ok() == Some(EOCD_SIG))
        .context("zip: no end-of-central-directory record")?;
    let mut count = le16(&tail, eocd + 10)? as u64;
    let mut cd_size = le32(&tail, eocd + 12)? as u64;
    let mut cd_offset = le32(&tail, eocd + 16)? as u64;
    if count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        let eocd_at = len - tail_len + eocd as u64;
        if eocd_at < 20 {
            bail!("zip: Zip64 archive without a locator");
        }
        f.seek(SeekFrom::Start(eocd_at - 20))?;
        let mut loc = [0u8; 20];
        f.read_exact(&mut loc)?;
        if le32(&loc, 0)? != ZIP64_LOCATOR_SIG {
            bail!("zip: Zip64 archive without a locator");
        }
        f.seek(SeekFrom::Start(le64(&loc, 8)?))?;
        let mut rec = [0u8; 56];
        f.read_exact(&mut rec)?;
        if le32(&rec, 0)? != ZIP64_EOCD_SIG {
            bail!("zip: bad Zip64 end-of-central-directory record");
        }
        count = le64(&rec, 32)?;
        cd_size = le64(&rec, 40)?;
        cd_offset = le64(&rec, 48)?;
    }
    if count > MAX_ENTRIES {
        bail!("zip: too many entries ({count})");
    }
    if cd_size > MAX_CENTRAL_DIRECTORY || cd_offset.checked_add(cd_size).is_none_or(|end| end > len) {
        bail!("zip: bad central directory");
    }
    f.seek(SeekFrom::Start(cd_offset))?;
    let mut cd = vec![0u8; cd_size as usize];
    f.read_exact(&mut cd)?;

    let mut out = Vec::with_capacity(count as usize);
    let mut at = 0usize;
    for _ in 0..count {
        if le32(&cd, at)? != CDH_SIG {
            bail!("zip: bad central directory header");
        }
        let flags = le16(&cd, at + 8)?;
        let method = le16(&cd, at + 10)?;
        let crc = le32(&cd, at + 16)?;
        let mut csize = le32(&cd, at + 20)? as u64;
        let mut usize_ = le32(&cd, at + 24)? as u64;
        let name_len = le16(&cd, at + 28)? as usize;
        let extra_len = le16(&cd, at + 30)? as usize;
        let comment_len = le16(&cd, at + 32)? as usize;
        let mut local = le32(&cd, at + 42)? as u64;
        let name = String::from_utf8_lossy(cd.get(at + 46..at + 46 + name_len).context("zip: truncated name")?).into_owned();
        let extra = cd.get(at + 46 + name_len..at + 46 + name_len + extra_len).context("zip: truncated extra field")?;
        if usize_ == 0xFFFF_FFFF || csize == 0xFFFF_FFFF || local == 0xFFFF_FFFF {
            // Zip64 extra field (id 1): only the values that overflowed, in this order.
            let mut i = 0;
            while i + 4 <= extra.len() {
                let (id, size) = (le16(extra, i)?, le16(extra, i + 2)? as usize);
                if id == 1 {
                    let mut p = i + 4;
                    let mut take = |want: bool| -> Result<Option<u64>> {
                        if !want {
                            return Ok(None);
                        }
                        let v = le64(extra, p)?;
                        p += 8;
                        Ok(Some(v))
                    };
                    if let Some(v) = take(usize_ == 0xFFFF_FFFF)? {
                        usize_ = v;
                    }
                    if let Some(v) = take(csize == 0xFFFF_FFFF)? {
                        csize = v;
                    }
                    if let Some(v) = take(local == 0xFFFF_FFFF)? {
                        local = v;
                    }
                    break;
                }
                i += 4 + size;
            }
        }
        at += 46 + name_len + extra_len + comment_len;
        out.push(CdEntry { name, flags, method, crc, csize, usize_, local });
    }
    Ok(out)
}

fn extract_entry(f: &mut File, e: &CdEntry, dir: &Path) -> Result<Extracted> {
    if e.flags & 1 != 0 {
        bail!("zip: {} is encrypted", e.name);
    }
    let rel = sanitize(&e.name).with_context(|| format!("zip: unusable entry name {:?}", e.name))?;
    f.seek(SeekFrom::Start(e.local))?;
    let mut lh = [0u8; 30];
    f.read_exact(&mut lh)?;
    if le32(&lh, 0)? != LFH_SIG {
        bail!("zip: bad local header for {}", e.name);
    }
    let start = e.local + 30 + le16(&lh, 26)? as u64 + le16(&lh, 28)? as u64;
    f.seek(SeekFrom::Start(start))?;

    let (mut out, path) = create_unique(dir, &rel)?;
    let result = match e.method {
        METHOD_STORE => copy_stored(f, &mut out, e),
        METHOD_DEFLATE => inflate_entry(f, &mut out, e),
        m => Err(anyhow::anyhow!("zip: {} uses unsupported compression method {m}", e.name)),
    };
    match result {
        Ok(size) => {
            out.flush()?;
            Ok(Extracted { path, size })
        }
        Err(err) => {
            drop(out);
            let _ = fs::remove_file(&path);
            Err(err)
        }
    }
}

fn copy_stored(f: &mut File, out: &mut File, e: &CdEntry) -> Result<u64> {
    if e.csize != e.usize_ {
        bail!("zip: stored entry {} has mismatched sizes", e.name);
    }
    let mut buf = vec![0u8; CHUNK];
    let mut crc = Crc32::new();
    let mut left = e.csize;
    while left > 0 {
        let n = f.read(&mut buf[..left.min(CHUNK as u64) as usize])?;
        if n == 0 {
            bail!("zip: {} runs past the end", e.name);
        }
        crc.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        left -= n as u64;
    }
    if crc.finish() != e.crc {
        bail!("zip: CRC mismatch in {}", e.name);
    }
    Ok(e.usize_)
}

fn inflate_entry(f: &mut File, out: &mut File, e: &CdEntry) -> Result<u64> {
    let mut state = InflateState::new_boxed(DataFormat::Raw);
    let mut input = vec![0u8; 64 * 1024];
    let mut output = vec![0u8; CHUNK];
    let (mut in_pos, mut in_len) = (0usize, 0usize);
    let mut left = e.csize;
    let (mut crc, mut written) = (Crc32::new(), 0u64);
    loop {
        if in_pos == in_len && left > 0 {
            let want = left.min(input.len() as u64) as usize;
            let n = f.read(&mut input[..want])?;
            if n == 0 {
                bail!("zip: {} runs past the end", e.name);
            }
            left -= n as u64;
            (in_pos, in_len) = (0, n);
        }
        let r = inflate(&mut state, &input[in_pos..in_len], &mut output, MZFlush::None);
        in_pos += r.bytes_consumed;
        if r.bytes_written > 0 {
            crc.update(&output[..r.bytes_written]);
            out.write_all(&output[..r.bytes_written])?;
            written += r.bytes_written as u64;
            if written > e.usize_ {
                bail!("zip: {} is larger than its header says", e.name);
            }
        }
        match r.status {
            Ok(MZStatus::StreamEnd) => break,
            Ok(_) | Err(MZError::Buf) => {
                if r.bytes_consumed == 0 && r.bytes_written == 0 && in_pos == in_len && left == 0 {
                    bail!("zip: {} ends early", e.name);
                }
            }
            Err(err) => bail!("zip: inflating {}: {err:?}", e.name),
        }
    }
    if written != e.usize_ {
        bail!("zip: {} is {written} bytes, expected {}", e.name, e.usize_);
    }
    if crc.finish() != e.crc {
        bail!("zip: CRC mismatch in {}", e.name);
    }
    Ok(written)
}

/// An entry name as a relative path: separators of either kind split it, empty and `.` parts are
/// dropped, control characters become `_`, each part is capped at 200 bytes, and `..` refuses the
/// whole name.
pub fn sanitize(name: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in name.split(['/', '\\']) {
        let part = part.trim();
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return None;
        }
        let mut clean: String = part.chars().map(|c| if c.is_control() { '_' } else { c }).collect();
        while clean.len() > 200 {
            clean.pop();
        }
        path.push(clean);
    }
    (path.components().count() > 0).then_some(path)
}

/// Creates `dir/rel` (and its parent folders) as a new file; when the name is taken, `name (1).ext`,
/// `name (2).ext` and so on. Never overwrites.
fn create_unique(dir: &Path, rel: &Path) -> Result<(File, PathBuf)> {
    let full = dir.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let stem = full.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = full.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for n in 0u32..10_000 {
        let candidate = if n == 0 { full.clone() } else { full.with_file_name(format!("{stem} ({n}){ext}")) };
        match OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(file) => return Ok((file, candidate)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("creating {}", candidate.display())),
        }
    }
    bail!("no free name for {}", full.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip::tests::build_zip;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("smartconnect-extract-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn names_are_made_safe() {
        assert_eq!(sanitize("a/b.txt"), Some(PathBuf::from("a/b.txt")));
        assert_eq!(sanitize("/etc/passwd"), Some(PathBuf::from("etc/passwd")));
        assert_eq!(sanitize("..\\x"), None);
        assert_eq!(sanitize("a/../b"), None);
        assert_eq!(sanitize("./a//b/"), Some(PathBuf::from("a/b")));
        assert_eq!(sanitize("bad\nname"), Some(PathBuf::from("bad_name")));
        assert_eq!(sanitize("/"), None);
        assert_eq!(sanitize(""), None);
        assert!(sanitize(&"x".repeat(500)).unwrap().to_string_lossy().len() <= 200);
    }

    #[test]
    fn stored_entries_are_written_and_never_overwrite() {
        let dir = tmp("stored");
        let zip = build_zip(&[("photo.jpg", b"jpeg bytes"), ("notes/readme.txt", b"hello")], false);
        let archive = dir.join("a.zip");
        fs::write(&archive, &zip).unwrap();
        let out = dir.join("out");
        let first = extract_to_dir(&archive, &out).unwrap();
        assert_eq!(first.len(), 2);
        assert_eq!(fs::read(out.join("photo.jpg")).unwrap(), b"jpeg bytes");
        assert_eq!(fs::read(out.join("notes/readme.txt")).unwrap(), b"hello");
        let second = extract_to_dir(&archive, &out).unwrap();
        assert_eq!(second[0].path, out.join("photo (1).jpg"));
        assert_eq!(fs::read(out.join("photo.jpg")).unwrap(), b"jpeg bytes");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_traversal_name_is_refused_and_nothing_escapes() {
        let dir = tmp("slip");
        let zip = build_zip(&[("../evil.txt", b"x")], false);
        let archive = dir.join("a.zip");
        fs::write(&archive, &zip).unwrap();
        let out = dir.join("out");
        assert!(extract_to_dir(&archive, &out).is_err());
        assert!(!dir.join("evil.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_entry_is_removed() {
        let dir = tmp("crc");
        let mut zip = build_zip(&[("a.bin", b"payload payload")], false);
        // Flip a data byte: the CRC no longer matches.
        let at = zip.windows(7).position(|w| w == b"payload").unwrap();
        zip[at] ^= 0xFF;
        let archive = dir.join("a.zip");
        fs::write(&archive, &zip).unwrap();
        let out = dir.join("out");
        assert!(extract_to_dir(&archive, &out).is_err());
        assert!(!out.join("a.bin").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn deflated_entries_stream_out_larger_than_the_buffers() {
        let dir = tmp("deflate");
        // 3 MB of compressible-but-not-trivial data: several output buffers' worth.
        let data: Vec<u8> = (0..3_000_000u32).map(|i| ((i / 7) ^ (i >> 9)) as u8).collect();
        let archive = dir.join("a.zip");
        fs::write(&archive, build_zip(&[("big.bin", &data)], true)).unwrap();
        let out = dir.join("out");
        let done = extract_to_dir(&archive, &out).unwrap();
        assert_eq!(done[0].size, data.len() as u64);
        assert_eq!(fs::read(out.join("big.bin")).unwrap(), data);
        let _ = fs::remove_dir_all(&dir);
    }
}
