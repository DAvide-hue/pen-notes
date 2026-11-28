//! Reading ZIP archives: exports from Google Takeout, Notion and other apps, several PDFs sent as
//! one file, Word and OpenDocument files (which are ZIPs inside).
//!
//! Only what such files use: stored and deflated entries, ZIP64 sizes. Nothing is written to disk,
//! so names inside an archive can't point outside it.

use std::io::{Read, Seek, SeekFrom};

/// Largest entry read into memory; a "zip bomb" stops here.
pub const MAX_ENTRY: u64 = 1 << 30;

pub struct Entry {
    /// Path inside the archive, with "/" between folders.
    pub name: String,
    method: u16,
    encrypted: bool,
    compressed: u64,
    pub size: u64,
    offset: u64,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.name.ends_with('/')
    }
}

pub trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}

pub struct Archive {
    r: Box<dyn ReadSeek>,
    pub entries: Vec<Entry>,
}

fn u16le(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32le(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
fn u64le(b: &[u8], i: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[i..i + 8]);
    u64::from_le_bytes(a)
}

fn io(e: std::io::Error) -> String {
    format!("The archive couldn't be read ({e}).")
}

pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06")
}

impl Archive {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        Self::open(Box::new(std::io::Cursor::new(bytes)))
    }

    pub fn open(mut r: Box<dyn ReadSeek>) -> Result<Self, String> {
        let damaged = || "This ZIP file is damaged or incomplete.".to_owned();
        let len = r.seek(SeekFrom::End(0)).map_err(io)?;
        if len < 22 {
            return Err(damaged());
        }
        // The end record is in the last 22 bytes plus an optional comment of up to 64 KB.
        let tail_len = len.min(22 + 65_535 + 20);
        r.seek(SeekFrom::Start(len - tail_len)).map_err(io)?;
        let mut tail = vec![0u8; tail_len as usize];
        r.read_exact(&mut tail).map_err(io)?;
        let pos = (0..=tail.len() - 22).rev().find(|&i| tail[i..i + 4] == [0x50, 0x4B, 0x05, 0x06]).ok_or_else(damaged)?;
        let eocd = &tail[pos..];
        let mut count = u16le(eocd, 10) as u64;
        let mut cd_size = u32le(eocd, 12) as u64;
        let mut cd_off = u32le(eocd, 16) as u64;
        if (count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_off == 0xFFFF_FFFF) && pos >= 20 {
            let loc = &tail[pos - 20..pos];
            if loc[0..4] == [0x50, 0x4B, 0x06, 0x07] {
                r.seek(SeekFrom::Start(u64le(loc, 8))).map_err(io)?;
                let mut z = [0u8; 56];
                r.read_exact(&mut z).map_err(io)?;
                if z[0..4] == [0x50, 0x4B, 0x06, 0x06] {
                    count = u64le(&z, 32);
                    cd_size = u64le(&z, 40);
                    cd_off = u64le(&z, 48);
                }
            }
        }
        if cd_off.saturating_add(cd_size) > len || cd_size > 256 << 20 {
            return Err(damaged());
        }
        r.seek(SeekFrom::Start(cd_off)).map_err(io)?;
        let mut cd = vec![0u8; cd_size as usize];
        r.read_exact(&mut cd).map_err(io)?;
        let mut entries = Vec::new();
        let mut i = 0;
        while i + 46 <= cd.len() && (entries.len() as u64) < count {
            if cd[i..i + 4] != [0x50, 0x4B, 0x01, 0x02] {
                break;
            }
            let flags = u16le(&cd, i + 8);
            let method = u16le(&cd, i + 10);
            let mut compressed = u32le(&cd, i + 20) as u64;
            let mut size = u32le(&cd, i + 24) as u64;
            let name_len = u16le(&cd, i + 28) as usize;
            let extra_len = u16le(&cd, i + 30) as usize;
            let comment_len = u16le(&cd, i + 32) as usize;
            let mut offset = u32le(&cd, i + 42) as u64;
            let name_end = i + 46 + name_len;
            if name_end + extra_len > cd.len() {
                break;
            }
            let name = String::from_utf8_lossy(&cd[i + 46..name_end]).replace('\\', "/");
            // ZIP64 sizes and offset, for entries over 4 GB or far into the archive.
            let extra = &cd[name_end..name_end + extra_len];
            let mut j = 0;
            while j + 4 <= extra.len() {
                let id = u16le(extra, j);
                let sz = u16le(extra, j + 2) as usize;
                let data = &extra[j + 4..(j + 4 + sz).min(extra.len())];
                if id == 1 {
                    let mut k = 0;
                    let mut next = |v: &mut u64| {
                        if *v == 0xFFFF_FFFF && k + 8 <= data.len() {
                            *v = u64le(data, k);
                            k += 8;
                        }
                    };
                    next(&mut size);
                    next(&mut compressed);
                    next(&mut offset);
                }
                j += 4 + sz;
            }
            entries.push(Entry { name, method, encrypted: flags & 1 != 0, compressed, size, offset });
            i = name_end + extra_len + comment_len;
        }
        Ok(Self { r, entries })
    }

    /// The contents of entry `idx`.
    pub fn read(&mut self, idx: usize) -> Result<Vec<u8>, String> {
        let e = self.entries.get(idx).ok_or("No such file in the archive.")?;
        if e.encrypted {
            return Err("It is locked with a password.".into());
        }
        if e.size > MAX_ENTRY || e.compressed > MAX_ENTRY {
            return Err("It is too big to import (over 1 GB).".into());
        }
        let (method, compressed, size) = (e.method, e.compressed, e.size);
        self.r.seek(SeekFrom::Start(e.offset)).map_err(io)?;
        let mut h = [0u8; 30];
        self.r.read_exact(&mut h).map_err(io)?;
        if h[0..4] != [0x50, 0x4B, 0x03, 0x04] {
            return Err("This part of the archive is damaged.".into());
        }
        let skip = u16le(&h, 26) as i64 + u16le(&h, 28) as i64;
        self.r.seek(SeekFrom::Current(skip)).map_err(io)?;
        let mut data = vec![0u8; compressed as usize];
        self.r.read_exact(&mut data).map_err(io)?;
        match method {
            0 => Ok(data),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(&data, (size.max(1) as usize).min(MAX_ENTRY as usize))
                .map_err(|_| "This part of the archive is damaged.".to_owned()),
            m => Err(format!("It is compressed in a way Pen Notes can't read (method {m}).")),
        }
    }

    /// The index of the entry called `name` (case doesn't matter).
    pub fn find(&self, name: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.name.eq_ignore_ascii_case(name))
    }
}

/// A ZIP archive in memory, for tests: entries are deflated (or stored when `store` is true).
#[cfg(test)]
pub fn write_zip(files: &[(&str, &[u8])], store: bool) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let (method, body) = if store { (0u16, data.to_vec()) } else { (8u16, miniz_oxide::deflate::compress_to_vec(data, 6)) };
        let offset = out.len() as u32;
        let crc = crc32(data);
        let mut local = Vec::new();
        local.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04, 20, 0, 0, 0]);
        local.extend_from_slice(&method.to_le_bytes());
        local.extend_from_slice(&[0, 0, 0, 0]);
        local.extend_from_slice(&crc.to_le_bytes());
        local.extend_from_slice(&(body.len() as u32).to_le_bytes());
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(name.len() as u16).to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&local);
        out.extend_from_slice(&body);
        central.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02, 20, 0, 20, 0, 0, 0]);
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&[0, 0, 0, 0]);
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(body.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0u8; 12]);
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_off = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06, 0, 0, 0, 0]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_stored_and_deflated_entries() {
        let text = "hello ".repeat(500);
        for store in [true, false] {
            let z = write_zip(&[("Takeout/Keep/a.json", br#"{"title":"A"}"#), ("Takeout/Keep/b.txt", text.as_bytes())], store);
            assert!(is_zip(&z));
            let mut a = Archive::from_bytes(z).unwrap();
            assert_eq!(a.entries.len(), 2);
            let i = a.find("takeout/keep/B.TXT").unwrap();
            assert_eq!(a.read(i).unwrap(), text.as_bytes());
            assert_eq!(a.read(0).unwrap(), br#"{"title":"A"}"#);
        }
        assert!(Archive::from_bytes(b"not a zip at all, just some text".to_vec()).is_err());
    }
}
