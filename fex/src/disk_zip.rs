//! A zip of files **on disk**, streamed to the receiver without holding them in memory.
//!
//! Entries are Stored (uncompressed), in the phone's own streaming layout: general-purpose flag
//! bit 3 (sizes and CRC in a data descriptor after each entry, zeros in the local headers) with the
//! real values in the central directory. Because nothing is compressed the exact length of the
//! archive is known before the first byte is sent, so `/download` can announce a `Content-Length`.
//! Archives over 4 GiB (or with 65 535+ entries) use Zip64 throughout.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::zip::{CDH_SIG, Crc32, EOCD_SIG, LFH_SIG, METHOD_STORE};

const DD_SIG: u32 = 0x0807_4b50;
const EOCD64_SIG: u32 = 0x0606_4b50;
const LOC64_SIG: u32 = 0x0706_4b50;
const FLAGS: u16 = (1 << 3) | (1 << 11); // data descriptor + UTF-8 names
const DOS_DATE: u16 = (1 << 5) | 1; // 1980-01-01
const U32_MAX: u64 = u32::MAX as u64;
const CHUNK: usize = 256 * 1024;
/// Most files one transfer may hold (a runaway folder shouldn't build a gigantic directory).
pub const MAX_FILES: usize = 100_000;

/// One file in the archive.
#[derive(Debug, Clone)]
pub struct DiskEntry {
    /// Name inside the archive, `/`-separated (`Folder/sub/file.txt`).
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
}

/// The archive's layout, fixed when it is built.
#[derive(Debug)]
pub struct DiskZip {
    entries: Vec<DiskEntry>,
    zip64: bool,
    len: u64,
}

fn lfh_len(e: &DiskEntry, z64: bool) -> u64 {
    30 + e.name.len() as u64 + if z64 { 20 } else { 0 }
}
fn dd_len(z64: bool) -> u64 {
    if z64 { 24 } else { 16 }
}
fn cdh_len(e: &DiskEntry, z64: bool) -> u64 {
    46 + e.name.len() as u64 + if z64 { 28 } else { 0 }
}
fn end_len(z64: bool) -> u64 {
    22 + if z64 { 56 + 20 } else { 0 }
}

impl DiskZip {
    pub fn new(entries: Vec<DiskEntry>) -> Result<Self> {
        Self::build(entries, false)
    }

    fn build(entries: Vec<DiskEntry>, force_zip64: bool) -> Result<Self> {
        if entries.is_empty() {
            bail!("nothing to send");
        }
        if entries.len() > MAX_FILES {
            bail!("too many files ({}; the limit is {MAX_FILES})", entries.len());
        }
        let layout = |z64: bool| -> u64 {
            entries.iter().map(|e| lfh_len(e, z64) + e.size + dd_len(z64) + cdh_len(e, z64)).sum::<u64>() + end_len(z64)
        };
        let zip64 = force_zip64 || entries.len() >= 0xFFFF || layout(false) >= U32_MAX || entries.iter().any(|e| e.size >= U32_MAX);
        Ok(Self { len: layout(zip64), entries, zip64 })
    }

    /// The exact size of the archive in bytes.
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[DiskEntry] {
        &self.entries
    }

    /// Writes the whole archive to `w`, reading each file once. `progress` is told how many bytes
    /// of the archive have gone out. Fails (and the caller must drop the connection) if a file
    /// changed size or could not be read, since the announced length would no longer hold.
    pub async fn write_to<W: AsyncWrite + Unpin>(&self, w: &mut W, mut progress: impl FnMut(u64)) -> Result<()> {
        let z64 = self.zip64;
        let mut sent = 0u64;
        let mut central: Vec<u8> = Vec::new();
        let mut buf = vec![0u8; CHUNK];
        for e in &self.entries {
            let offset = sent;
            let mut lfh = Vec::with_capacity(lfh_len(e, z64) as usize);
            lfh.extend_from_slice(&LFH_SIG.to_le_bytes());
            lfh.extend_from_slice(&(if z64 { 45u16 } else { 20 }).to_le_bytes());
            lfh.extend_from_slice(&FLAGS.to_le_bytes());
            lfh.extend_from_slice(&METHOD_STORE.to_le_bytes());
            lfh.extend_from_slice(&0u16.to_le_bytes()); // time
            lfh.extend_from_slice(&DOS_DATE.to_le_bytes());
            lfh.extend_from_slice(&0u32.to_le_bytes()); // crc (in the descriptor)
            let sizes = if z64 { u32::MAX } else { 0 };
            lfh.extend_from_slice(&sizes.to_le_bytes());
            lfh.extend_from_slice(&sizes.to_le_bytes());
            lfh.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
            lfh.extend_from_slice(&(if z64 { 20u16 } else { 0 }).to_le_bytes());
            lfh.extend_from_slice(e.name.as_bytes());
            if z64 {
                lfh.extend_from_slice(&1u16.to_le_bytes());
                lfh.extend_from_slice(&16u16.to_le_bytes());
                lfh.extend_from_slice(&[0u8; 16]);
            }
            w.write_all(&lfh).await?;
            sent += lfh.len() as u64;
            progress(sent);

            let mut file = tokio::fs::File::open(&e.path).await.with_context(|| "opening a file to send")?;
            let (mut crc, mut done) = (Crc32::new(), 0u64);
            loop {
                let n = file.read(&mut buf).await.with_context(|| "reading a file to send")?;
                if n == 0 {
                    break;
                }
                done += n as u64;
                if done > e.size {
                    bail!("a file grew while it was being sent");
                }
                crc.update(&buf[..n]);
                w.write_all(&buf[..n]).await?;
                sent += n as u64;
                progress(sent);
            }
            if done != e.size {
                bail!("a file shrank while it was being sent");
            }
            let crc = crc.finish();

            let mut dd = Vec::with_capacity(24);
            dd.extend_from_slice(&DD_SIG.to_le_bytes());
            dd.extend_from_slice(&crc.to_le_bytes());
            if z64 {
                dd.extend_from_slice(&e.size.to_le_bytes());
                dd.extend_from_slice(&e.size.to_le_bytes());
            } else {
                dd.extend_from_slice(&(e.size as u32).to_le_bytes());
                dd.extend_from_slice(&(e.size as u32).to_le_bytes());
            }
            w.write_all(&dd).await?;
            sent += dd.len() as u64;

            central.extend_from_slice(&CDH_SIG.to_le_bytes());
            central.extend_from_slice(&(if z64 { 45u16 } else { 20 }).to_le_bytes()); // made by
            central.extend_from_slice(&(if z64 { 45u16 } else { 20 }).to_le_bytes()); // needed
            central.extend_from_slice(&FLAGS.to_le_bytes());
            central.extend_from_slice(&METHOD_STORE.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&DOS_DATE.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            let small = if z64 { u32::MAX } else { e.size as u32 };
            central.extend_from_slice(&small.to_le_bytes());
            central.extend_from_slice(&small.to_le_bytes());
            central.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
            central.extend_from_slice(&(if z64 { 28u16 } else { 0 }).to_le_bytes());
            central.extend_from_slice(&[0u8; 6]); // comment length, disk, internal attributes
            central.extend_from_slice(&0u32.to_le_bytes()); // external attributes
            central.extend_from_slice(&(if z64 { u32::MAX } else { offset as u32 }).to_le_bytes());
            central.extend_from_slice(e.name.as_bytes());
            if z64 {
                central.extend_from_slice(&1u16.to_le_bytes());
                central.extend_from_slice(&24u16.to_le_bytes());
                central.extend_from_slice(&e.size.to_le_bytes()); // uncompressed
                central.extend_from_slice(&e.size.to_le_bytes()); // compressed
                central.extend_from_slice(&offset.to_le_bytes());
            }
        }
        let cd_offset = sent;
        let count = self.entries.len() as u64;
        let mut end = Vec::new();
        if z64 {
            end.extend_from_slice(&EOCD64_SIG.to_le_bytes());
            end.extend_from_slice(&44u64.to_le_bytes());
            end.extend_from_slice(&45u16.to_le_bytes());
            end.extend_from_slice(&45u16.to_le_bytes());
            end.extend_from_slice(&[0u8; 8]); // disk numbers
            end.extend_from_slice(&count.to_le_bytes());
            end.extend_from_slice(&count.to_le_bytes());
            end.extend_from_slice(&(central.len() as u64).to_le_bytes());
            end.extend_from_slice(&cd_offset.to_le_bytes());
            end.extend_from_slice(&LOC64_SIG.to_le_bytes());
            end.extend_from_slice(&0u32.to_le_bytes());
            end.extend_from_slice(&(cd_offset + central.len() as u64).to_le_bytes());
            end.extend_from_slice(&1u32.to_le_bytes());
        }
        end.extend_from_slice(&EOCD_SIG.to_le_bytes());
        end.extend_from_slice(&[0u8; 4]);
        if z64 {
            end.extend_from_slice(&[0xFF; 4]); // entry counts
            end.extend_from_slice(&[0xFF; 8]); // cd size, cd offset
        } else {
            end.extend_from_slice(&(count as u16).to_le_bytes());
            end.extend_from_slice(&(count as u16).to_le_bytes());
            end.extend_from_slice(&(central.len() as u32).to_le_bytes());
            end.extend_from_slice(&(cd_offset as u32).to_le_bytes());
        }
        end.extend_from_slice(&0u16.to_le_bytes());
        w.write_all(&central).await?;
        w.write_all(&end).await?;
        w.flush().await?;
        sent += (central.len() + end.len()) as u64;
        progress(sent);
        if sent != self.len {
            bail!("wrote {sent} bytes, announced {}", self.len);
        }
        Ok(())
    }
}

/// What to send: files and folders chosen by the user.
#[derive(Debug)]
pub struct Selection {
    pub entries: Vec<DiskEntry>,
    /// One line per chosen top-level item: (name, size of everything under it, is a folder).
    pub items: Vec<(String, u64, bool)>,
}

/// Expands `paths` (files and folders; folders recursively, symlinks and special files skipped)
/// into archive entries named relative to each path's parent.
pub fn select(paths: &[PathBuf]) -> Result<Selection> {
    let mut entries = Vec::new();
    let mut items = Vec::new();
    for p in paths {
        let meta = std::fs::symlink_metadata(p).with_context(|| format!("can't read {}", p.display()))?;
        let top = p.file_name().map(|n| n.to_string_lossy().into_owned()).with_context(|| format!("{} has no name", p.display()))?;
        let before = entries.len();
        if meta.is_file() {
            entries.push(DiskEntry { name: top.clone(), path: p.clone(), size: meta.len() });
        } else if meta.is_dir() {
            walk(p, &top, &mut entries)?;
        } else {
            bail!("{} is not a regular file or folder", p.display());
        }
        let size = entries[before..].iter().map(|e| e.size).sum();
        items.push((top, size, meta.is_dir()));
    }
    if entries.is_empty() {
        bail!("those folders hold no files");
    }
    Ok(Selection { entries, items })
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<DiskEntry>) -> Result<()> {
    let mut children: Vec<_> = std::fs::read_dir(dir)?.filter_map(Result::ok).collect();
    children.sort_by_key(|c| c.file_name());
    for c in children {
        let name = format!("{prefix}/{}", c.file_name().to_string_lossy());
        let Ok(meta) = std::fs::symlink_metadata(c.path()) else { continue };
        if meta.is_file() {
            out.push(DiskEntry { name, path: c.path(), size: meta.len() });
        } else if meta.is_dir() {
            walk(&c.path(), &name, out)?;
        }
        if out.len() > MAX_FILES {
            bail!("too many files (over {MAX_FILES})");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sc-diskzip-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    async fn render(z: &DiskZip) -> Vec<u8> {
        let mut out = Vec::new();
        z.write_to(&mut out, |_| {}).await.unwrap();
        assert_eq!(out.len() as u64, z.len(), "the announced length is exact");
        out
    }

    fn sample(dir: &Path) -> Vec<DiskEntry> {
        std::fs::create_dir_all(dir.join("Trip/sub")).unwrap();
        std::fs::write(dir.join("a.pdf"), b"%PDF fake").unwrap();
        std::fs::write(dir.join("Trip/one.txt"), b"hello").unwrap();
        std::fs::write(dir.join("Trip/sub/two.bin"), vec![7u8; 700_000]).unwrap();
        std::fs::write(dir.join("empty"), b"").unwrap();
        select(&[dir.join("a.pdf"), dir.join("Trip"), dir.join("empty")]).unwrap().entries
    }

    #[test]
    fn selection_names_folders_relative_to_their_parent() {
        let d = tmp("sel");
        let entries = sample(&d);
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["a.pdf", "Trip/one.txt", "Trip/sub/two.bin", "empty"]);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[tokio::test]
    async fn the_zip_reads_back_with_our_own_parser() {
        let d = tmp("rt");
        let z = DiskZip::new(sample(&d)).unwrap();
        let bytes = render(&z).await;
        let back = crate::zip::read_all(&bytes).unwrap();
        assert_eq!(back.len(), 4);
        assert_eq!(back[1].name, "Trip/one.txt");
        assert_eq!(back[1].data, b"hello");
        assert_eq!(back[2].data.len(), 700_000);
        assert_eq!(back[3].data, b"");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[tokio::test]
    async fn zip64_layout_extracts_to_disk() {
        let d = tmp("z64");
        let z = DiskZip::build(sample(&d), true).unwrap();
        let bytes = render(&z).await;
        let archive = d.join("x.zip");
        std::fs::write(&archive, &bytes).unwrap();
        let out = d.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let got = crate::extract::extract_to_dir(&archive, &out).unwrap();
        assert_eq!(got.len(), 4);
        assert_eq!(std::fs::read(out.join("Trip/sub/two.bin")).unwrap().len(), 700_000);
        assert_eq!(std::fs::read(out.join("Trip/one.txt")).unwrap(), b"hello");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[tokio::test]
    async fn classic_layout_extracts_to_disk() {
        let d = tmp("cls");
        let z = DiskZip::new(sample(&d)).unwrap();
        assert!(!z.zip64);
        let bytes = render(&z).await;
        let archive = d.join("x.zip");
        std::fs::write(&archive, &bytes).unwrap();
        let out = d.join("out");
        std::fs::create_dir_all(&out).unwrap();
        crate::extract::extract_to_dir(&archive, &out).unwrap();
        assert_eq!(std::fs::read(out.join("a.pdf")).unwrap(), b"%PDF fake");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[tokio::test]
    async fn a_file_that_changes_size_aborts() {
        let d = tmp("chg");
        let mut entries = sample(&d);
        entries[0].size += 5; // claims more than the file holds
        let z = DiskZip::new(entries).unwrap();
        let mut sink = Vec::new();
        assert!(z.write_to(&mut sink, |_| {}).await.is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn big_files_switch_to_zip64() {
        let big = DiskEntry { name: "v.mp4".into(), path: "/nonexistent".into(), size: 5 * 1024 * 1024 * 1024 };
        assert!(DiskZip::new(vec![big]).unwrap().zip64);
        let small = DiskEntry { name: "a".into(), path: "/nonexistent".into(), size: 10 };
        assert!(!DiskZip::new(vec![small]).unwrap().zip64);
    }
}
