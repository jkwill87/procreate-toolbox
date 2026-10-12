use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Arc;

use image::RgbaImage;

use crate::archive::KeyedArchive;
use crate::model::{Layer, Metadata, Node, decode_document};
use crate::tiles::{self, Entry, LayerTiles, Method, TileEntry};
use crate::{Error, Result};

/// Procreate stores tile rows bottom-up (OpenGL convention): tile row 0 and pixel
/// row 0 of each tile sit at the bottom of the canvas.
const STORED_BOTTOM_UP: bool = true;

/// A parsed `.procreate` document.
///
/// The layer tree and metadata are plain data and may be edited (for example to
/// toggle visibility) before compositing or exporting. Pixel data is decoded on
/// demand from the shared, immutable zip buffer, so cloning is cheap.
#[derive(Clone)]
pub struct Document {
    pub meta: Metadata,
    /// Top-most layer first, as in Procreate's layer panel.
    pub layers: Vec<Node>,
    /// Procreate's own flattened rendering, if present.
    pub composite: Option<Layer>,
    source: Arc<Source>,
}

struct Source {
    zip: Vec<u8>,
    tiles: HashMap<String, LayerTiles>,
    thumbnail: Option<Entry>,
    video_segments: usize,
}

/// A pixel rectangle, top-down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Document {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|source| Error::File { path: path.to_owned(), source })?;
        Self::from_bytes(bytes)
    }

    pub fn from_bytes(zip: Vec<u8>) -> Result<Self> {
        let mut archive = zip::ZipArchive::new(Cursor::new(zip.as_slice()))?;

        let mut doc_bytes = Vec::new();
        archive
            .by_name("Document.archive")
            .map_err(|_| Error::Archive("Document.archive not found; this is not a Procreate file".into()))?
            .read_to_end(&mut doc_bytes)?;

        let mut tile_map: HashMap<String, LayerTiles> = HashMap::new();
        let mut thumbnail = None;
        let mut video_segments = 0;
        for i in 0..archive.len() {
            let file = archive.by_index_raw(i)?;
            let name = file.name()?.into_owned();
            if name.starts_with("video/segments/") && name.ends_with(".mp4") {
                video_segments += 1;
                continue;
            }
            let is_thumbnail = name == "QuickLook/Thumbnail.png";
            let parsed = tiles::parse_tile_path(&name).map(|(uuid, col, row, codec)| (uuid.to_owned(), col, row, codec));
            if !is_thumbnail && parsed.is_none() {
                continue;
            }
            let method = match file.compression() {
                zip::CompressionMethod::Stored => Method::Stored,
                zip::CompressionMethod::Deflated => Method::Deflated,
                other => return Err(Error::Unsupported(format!("{name}: unsupported zip compression {other:?}"))),
            };
            let offset = file.data_start().ok_or_else(|| Error::Archive(format!("{name}: missing data offset")))?;
            let entry = Entry { name, offset: offset as usize, compressed_len: file.compressed_size() as usize, len: file.size() as usize, method };
            match parsed {
                Some((uuid, col, row, codec)) => {
                    tile_map.entry(uuid).or_default().insert((col, row), TileEntry { entry, codec });
                }
                None => thumbnail = Some(entry),
            }
        }
        drop(archive);

        let keyed = KeyedArchive::from_bytes(&doc_bytes)?;
        let decoded = decode_document(keyed.root()?)?;

        Ok(Document {
            meta: decoded.meta,
            layers: decoded.layers,
            composite: decoded.composite,
            source: Arc::new(Source { zip, tiles: tile_map, thumbnail, video_segments }),
        })
    }

    /// Number of tile columns and rows in the canvas grid.
    pub fn grid(&self) -> (u32, u32) {
        let ts = self.meta.tile_size;
        (self.meta.width.div_ceil(ts), self.meta.height.div_ceil(ts))
    }

    pub fn tile_rect(&self, col: u32, row: u32) -> Rect {
        let ts = self.meta.tile_size;
        let width = ts.min(self.meta.width - col * ts);
        let height = ts.min(self.meta.height - row * ts);
        let y = if STORED_BOTTOM_UP { self.meta.height - row * ts - height } else { row * ts };
        Rect { x: col * ts, y, width, height }
    }

    /// Number of stored (non-empty) tiles for a layer.
    pub fn tile_count(&self, layer: &Layer) -> usize {
        self.source.tiles.get(&layer.uuid).map_or(0, |t| t.len())
    }

    pub(crate) fn has_tile(&self, layer: &Layer, col: u32, row: u32) -> bool {
        self.source.tiles.get(&layer.uuid).is_some_and(|t| t.contains_key(&(col, row)))
    }

    /// Decodes one tile as `channels`-byte pixels (4 for premultiplied RGBA, 1 for
    /// masks), rows ordered top-down to match [`Document::tile_rect`].
    pub(crate) fn read_tile(&self, layer: &Layer, col: u32, row: u32, channels: usize) -> Result<Option<Vec<u8>>> {
        let Some(tile) = self.source.tiles.get(&layer.uuid).and_then(|t| t.get(&(col, row))) else {
            return Ok(None);
        };
        if col >= self.grid().0 || row >= self.grid().1 {
            return Ok(None);
        }
        let rect = self.tile_rect(col, row);
        let stride = rect.width as usize * channels;
        let mut data = tiles::decompress(tile, &self.source.zip, stride * rect.height as usize)?;
        if STORED_BOTTOM_UP {
            flip_rows(&mut data, stride);
        }
        Ok(Some(data))
    }

    /// The `QuickLook/Thumbnail.png` preview Procreate embeds, if any.
    pub fn thumbnail(&self) -> Result<Option<RgbaImage>> {
        let Some(entry) = &self.source.thumbnail else { return Ok(None) };
        let bytes = entry.read(&self.source.zip)?;
        Ok(Some(image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)?.to_rgba8()))
    }

    pub fn has_thumbnail(&self) -> bool {
        self.source.thumbnail.is_some()
    }

    /// Number of timelapse video segments recorded in the file.
    pub fn video_segments(&self) -> usize {
        self.source.video_segments
    }

    #[cfg(feature = "timelapse")]
    pub(crate) fn zip_bytes(&self) -> &[u8] {
        &self.source.zip
    }

    /// Size of the underlying `.procreate` file in bytes.
    pub fn file_size(&self) -> usize {
        self.source.zip.len()
    }
}

fn flip_rows(data: &mut [u8], stride: usize) {
    let rows = data.len() / stride;
    for y in 0..rows / 2 {
        let (top, bottom) = data.split_at_mut((rows - 1 - y) * stride);
        top[y * stride..(y + 1) * stride].swap_with_slice(&mut bottom[..stride]);
    }
}

/// Cheap check for whether `path` looks like a Procreate document: a zip that
/// contains `Document.archive`.
pub fn is_procreate_file(path: impl AsRef<Path>) -> bool {
    let Ok(file) = std::fs::File::open(path) else { return false };
    let Ok(mut archive) = zip::ZipArchive::new(std::io::BufReader::new(file)) else { return false };
    archive.by_name("Document.archive").is_ok()
}

#[cfg(test)]
mod tests {
    use super::flip_rows;

    #[test]
    fn flips_rows() {
        let mut data = vec![1, 1, 2, 2, 3, 3];
        flip_rows(&mut data, 2);
        assert_eq!(data, vec![3, 3, 2, 2, 1, 1]);
    }
}
