//! Tile storage: locating `<uuid>/<col>~<row>.{lz4,chunk}` entries in the zip and
//! decompressing them into pixels.

use std::collections::HashMap;
use std::io::Read;

use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Codec {
    /// Apple `compression_stream` LZ4 framing (`bv41` / `bv4-` / `bv4$`).
    Lz4,
    /// LZO1X, used by older Procreate versions.
    Lzo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Method {
    Stored,
    Deflated,
}

/// Where an entry's bytes live inside the in-memory zip.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub name: String,
    pub offset: usize,
    pub compressed_len: usize,
    pub len: usize,
    pub method: Method,
}

impl Entry {
    pub fn read<'a>(&self, zip: &'a [u8]) -> Result<std::borrow::Cow<'a, [u8]>> {
        let raw = zip.get(self.offset..self.offset + self.compressed_len).ok_or_else(|| self.corrupt("entry extends past end of file"))?;
        match self.method {
            Method::Stored => Ok(std::borrow::Cow::Borrowed(raw)),
            Method::Deflated => {
                let mut out = Vec::with_capacity(self.len);
                flate2::read::DeflateDecoder::new(raw).read_to_end(&mut out).map_err(|e| self.corrupt(&e.to_string()))?;
                Ok(std::borrow::Cow::Owned(out))
            }
        }
    }

    fn corrupt(&self, reason: &str) -> Error {
        Error::Tile { path: self.name.clone(), reason: reason.into() }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TileEntry {
    pub entry: Entry,
    pub codec: Codec,
}

/// Tile entries for one layer, keyed by `(col, row)`.
pub(crate) type LayerTiles = HashMap<(u32, u32), TileEntry>;

/// Parses `"<uuid>/<col>~<row>.<ext>"`.
pub(crate) fn parse_tile_path(path: &str) -> Option<(&str, u32, u32, Codec)> {
    let (uuid, file) = path.split_once('/')?;
    if file.contains('/') {
        return None;
    }
    let (stem, ext) = file.rsplit_once('.')?;
    let codec = match ext {
        "lz4" => Codec::Lz4,
        "chunk" => Codec::Lzo,
        _ => return None,
    };
    let (col, row) = stem.split_once('~')?;
    Some((uuid, col.parse().ok()?, row.parse().ok()?, codec))
}

/// Decompresses a tile into exactly `expected` bytes.
pub(crate) fn decompress(tile: &TileEntry, zip: &[u8], expected: usize) -> Result<Vec<u8>> {
    let raw = tile.entry.read(zip)?;
    let out = match tile.codec {
        Codec::Lz4 => decode_apple_lz4(&raw, expected),
        Codec::Lzo => decode_lzo(&raw, expected),
    }
    .map_err(|reason| Error::Tile { path: tile.entry.name.clone(), reason })?;
    if out.len() != expected {
        return Err(Error::Tile { path: tile.entry.name.clone(), reason: format!("decoded {} bytes, expected {expected}", out.len()) });
    }
    Ok(out)
}

fn decode_lzo(input: &[u8], expected: usize) -> Result<Vec<u8>, String> {
    let mut out = vec![0u8; expected];
    let n = lzokay::decompress::decompress(input, &mut out).map_err(|e| format!("LZO: {e:?}"))?;
    out.truncate(n);
    Ok(out)
}

fn read_u32(input: &[u8], at: usize) -> Result<usize, String> {
    input.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")) as usize).ok_or_else(|| "truncated LZ4 block header".to_string())
}

/// Decodes Apple's framed LZ4. Each `bv41` block may reference earlier output, so
/// previously decoded bytes are passed as the dictionary.
pub(crate) fn decode_apple_lz4(input: &[u8], expected: usize) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::with_capacity(expected);
    let mut pos = 0;
    loop {
        let magic = input.get(pos..pos + 4).ok_or("missing LZ4 end marker")?;
        match magic {
            b"bv41" => {
                let decoded = read_u32(input, pos + 4)?;
                let encoded = read_u32(input, pos + 8)?;
                let src = input.get(pos + 12..pos + 12 + encoded).ok_or("truncated LZ4 block")?;
                let start = out.len();
                out.resize(start + decoded, 0);
                let (dict, dst) = out.split_at_mut(start);
                let dict = &dict[dict.len().saturating_sub(64 * 1024)..];
                let n = lz4_flex::block::decompress_into_with_dict(src, dst, dict).map_err(|e| format!("LZ4: {e}"))?;
                if n != decoded {
                    return Err(format!("LZ4 block decoded {n} bytes, header said {decoded}"));
                }
                pos += 12 + encoded;
            }
            b"bv4-" => {
                let len = read_u32(input, pos + 4)?;
                let src = input.get(pos + 8..pos + 8 + len).ok_or("truncated raw block")?;
                out.extend_from_slice(src);
                pos += 8 + len;
            }
            b"bv4$" => return Ok(out),
            other => return Err(format!("unknown LZ4 block magic {:?}", String::from_utf8_lossy(other))),
        }
    }
}

#[cfg(any(test, feature = "test-util"))]
pub(crate) fn encode_apple_lz4(data: &[u8], raw_blocks: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in data.chunks(64 * 1024) {
        if raw_blocks {
            out.extend_from_slice(b"bv4-");
            out.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
            out.extend_from_slice(chunk);
        } else {
            let compressed = lz4_flex::block::compress(chunk);
            out.extend_from_slice(b"bv41");
            out.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
            out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
            out.extend_from_slice(&compressed);
        }
    }
    out.extend_from_slice(b"bv4$");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tile_paths() {
        assert_eq!(parse_tile_path("ABC-1/3~12.lz4"), Some(("ABC-1", 3, 12, Codec::Lz4)));
        assert_eq!(parse_tile_path("ABC-1/0~0.chunk"), Some(("ABC-1", 0, 0, Codec::Lzo)));
        assert_eq!(parse_tile_path("ABC-1/0~0.png"), None);
        assert_eq!(parse_tile_path("QuickLook/Thumbnail.png"), None);
        assert_eq!(parse_tile_path("a/b/0~0.lz4"), None);
    }

    #[test]
    fn apple_lz4_round_trip() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        for raw in [false, true] {
            let encoded = encode_apple_lz4(&data, raw);
            assert_eq!(decode_apple_lz4(&encoded, data.len()).unwrap(), data);
        }
    }

    #[test]
    fn apple_lz4_rejects_garbage() {
        assert!(decode_apple_lz4(b"nope", 4).is_err());
        assert!(decode_apple_lz4(b"bv41\x10\0\0\0", 16).is_err());
    }

    #[test]
    fn lzo_round_trip() {
        let data: Vec<u8> = (0..4096u32).map(|i| (i / 7) as u8).collect();
        let encoded = lzokay::compress::compress(&data).unwrap();
        assert_eq!(decode_lzo(&encoded, data.len()).unwrap(), data);
    }
}
