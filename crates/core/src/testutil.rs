//! Builds synthetic `.procreate` files in memory for tests.

use std::io::{Cursor, Write};

use image::RgbaImage;
use plist::{Dictionary, Uid, Value};
use zip::write::SimpleFileOptions;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileCodec {
    Lz4,
    Lz4Raw,
    Lzo,
}

pub struct LayerSpec {
    pub name: String,
    pub uuid: String,
    pub opacity: f64,
    pub blend: u32,
    pub hidden: bool,
    pub clipped: bool,
    /// Premultiplied RGBA covering the whole canvas, top-down.
    pub pixels: RgbaImage,
    /// Optional grayscale mask covering the whole canvas, top-down.
    pub mask: Option<image::GrayImage>,
}

impl LayerSpec {
    pub fn new(name: &str, pixels: RgbaImage) -> Self {
        Self {
            name: name.into(),
            uuid: format!("{:08X}-0000-4000-8000-{:012X}", name.len(), fxhash(name)),
            opacity: 1.0,
            blend: 0,
            hidden: false,
            clipped: false,
            pixels,
            mask: None,
        }
    }
}

pub enum NodeSpec {
    Layer(LayerSpec),
    Group { name: String, hidden: bool, opacity: Option<f64>, children: Vec<NodeSpec> },
}

pub struct DocSpec {
    pub width: u32,
    pub height: u32,
    pub tile_size: u32,
    pub background: [f32; 4],
    pub background_hidden: bool,
    pub orientation: i64,
    pub flipped_horizontally: bool,
    pub flipped_vertically: bool,
    pub codec: TileCodec,
    pub deflate_tiles: bool,
    /// Top-most first.
    pub layers: Vec<NodeSpec>,
}

impl DocSpec {
    pub fn new(width: u32, height: u32, tile_size: u32) -> Self {
        Self {
            width,
            height,
            tile_size,
            background: [1.0, 1.0, 1.0, 1.0],
            background_hidden: false,
            orientation: 1,
            flipped_horizontally: false,
            flipped_vertically: false,
            codec: TileCodec::Lz4,
            deflate_tiles: false,
            layers: Vec::new(),
        }
    }
}

/// A solid premultiplied fill over `rect = (x, y, w, h)`, transparent elsewhere.
pub fn rect_layer(width: u32, height: u32, rect: (u32, u32, u32, u32), rgba: [u8; 4]) -> RgbaImage {
    let a = rgba[3] as u32;
    let premul = [(rgba[0] as u32 * a / 255) as u8, (rgba[1] as u32 * a / 255) as u8, (rgba[2] as u32 * a / 255) as u8, rgba[3]];
    RgbaImage::from_fn(width, height, |x, y| {
        let inside = x >= rect.0 && x < rect.0 + rect.2 && y >= rect.1 && y < rect.1 + rect.3;
        image::Rgba(if inside { premul } else { [0; 4] })
    })
}

fn fxhash(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)) & 0xFFFF_FFFF_FFFF
}

struct Objects(Vec<Value>);

impl Objects {
    fn push(&mut self, v: Value) -> Value {
        self.0.push(v);
        Value::Uid(Uid::new(self.0.len() as u64 - 1))
    }

    fn class(&mut self, name: &str) -> Value {
        let mut d = Dictionary::new();
        d.insert("$classname".into(), Value::String(name.into()));
        d.insert("$classes".into(), Value::Array(vec![Value::String(name.into()), Value::String("NSObject".into())]));
        self.push(Value::Dictionary(d))
    }

    fn string(&mut self, s: &str) -> Value {
        self.push(Value::String(s.into()))
    }

    fn array(&mut self, items: Vec<Value>) -> Value {
        let mut d = Dictionary::new();
        d.insert("NS.objects".into(), Value::Array(items));
        d.insert("$class".into(), self.class("NSArray"));
        self.push(Value::Dictionary(d))
    }
}

fn null() -> Value {
    Value::Uid(Uid::new(0))
}

/// Builds a complete `.procreate` zip.
pub fn build(spec: &DocSpec) -> Vec<u8> {
    let mut objects = Objects(vec![Value::String("$null".into())]);
    let mut tiles: Vec<(String, Vec<u8>)> = Vec::new();

    let layers: Vec<Value> = spec.layers.iter().map(|n| encode_node(spec, n, &mut objects, &mut tiles)).collect();
    let unwrapped = objects.array(layers);

    let mut root = Dictionary::new();
    root.insert("size".into(), objects.string(&format!("{{{}, {}}}", spec.width, spec.height)));
    root.insert("tileSize".into(), Value::Integer(spec.tile_size.into()));
    root.insert("orientation".into(), Value::Integer(spec.orientation.into()));
    root.insert("flippedHorizontally".into(), Value::Boolean(spec.flipped_horizontally));
    root.insert("flippedVertically".into(), Value::Boolean(spec.flipped_vertically));
    root.insert("backgroundHidden".into(), Value::Boolean(spec.background_hidden));
    let bg: Vec<u8> = spec.background.iter().flat_map(|c| c.to_le_bytes()).collect();
    root.insert("backgroundColor".into(), objects.push(Value::Data(bg)));
    root.insert("unwrappedLayers".into(), unwrapped);
    root.insert("name".into(), objects.string("Synthetic"));
    root.insert("authorName".into(), null());
    root.insert("strokeCount".into(), Value::Integer(42.into()));
    root.insert("SilicaDocumentArchiveDPIKey".into(), Value::Real(132.0));
    root.insert("$class".into(), objects.class("SilicaDocument"));
    let root = objects.push(Value::Dictionary(root));

    let mut top = Dictionary::new();
    top.insert("root".into(), root);
    let mut archive = Dictionary::new();
    archive.insert("$version".into(), Value::Integer(100000.into()));
    archive.insert("$archiver".into(), Value::String("NSKeyedArchiver".into()));
    archive.insert("$top".into(), Value::Dictionary(top));
    archive.insert("$objects".into(), Value::Array(objects.0));
    let mut plist_bytes = Vec::new();
    Value::Dictionary(archive).to_writer_binary(&mut plist_bytes).expect("plist encodes");

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let deflated = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("Document.archive", deflated).unwrap();
    zip.write_all(&plist_bytes).unwrap();
    for (name, data) in tiles {
        zip.start_file(name, if spec.deflate_tiles { deflated } else { stored }).unwrap();
        zip.write_all(&data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn encode_node(spec: &DocSpec, node: &NodeSpec, objects: &mut Objects, tiles: &mut Vec<(String, Vec<u8>)>) -> Value {
    match node {
        NodeSpec::Layer(layer) => encode_layer(spec, layer, objects, tiles),
        NodeSpec::Group { name, hidden, opacity, children } => {
            let children: Vec<Value> = children.iter().map(|c| encode_node(spec, c, objects, tiles)).collect();
            let mut d = Dictionary::new();
            d.insert("name".into(), objects.string(name));
            d.insert("isHidden".into(), Value::Boolean(*hidden));
            if let Some(opacity) = opacity {
                d.insert("opacity".into(), Value::Real(*opacity));
            }
            d.insert("children".into(), objects.array(children));
            d.insert("$class".into(), objects.class("SilicaGroup"));
            objects.push(Value::Dictionary(d))
        }
    }
}

fn encode_layer(spec: &DocSpec, layer: &LayerSpec, objects: &mut Objects, tiles: &mut Vec<(String, Vec<u8>)>) -> Value {
    write_tiles(spec, &layer.uuid, layer.pixels.as_raw(), 4, tiles);
    let mask = match &layer.mask {
        Some(mask) => {
            let uuid = format!("{}-MASK", layer.uuid);
            write_tiles(spec, &uuid, mask.as_raw(), 1, tiles);
            let mut d = Dictionary::new();
            d.insert("UUID".into(), objects.string(&uuid));
            d.insert("hidden".into(), Value::Boolean(false));
            d.insert("opacity".into(), Value::Real(1.0));
            d.insert("$class".into(), objects.class("SilicaLayer"));
            objects.push(Value::Dictionary(d))
        }
        None => null(),
    };
    let mut d = Dictionary::new();
    d.insert("UUID".into(), objects.string(&layer.uuid));
    d.insert("name".into(), objects.string(&layer.name));
    d.insert("opacity".into(), Value::Real(layer.opacity));
    d.insert("blend".into(), Value::Integer(layer.blend.min(17).into()));
    d.insert("extendedBlend".into(), Value::Integer(layer.blend.into()));
    d.insert("hidden".into(), Value::Boolean(layer.hidden));
    d.insert("clipped".into(), Value::Boolean(layer.clipped));
    d.insert("mask".into(), mask);
    d.insert("$class".into(), objects.class("SilicaLayer"));
    objects.push(Value::Dictionary(d))
}

/// Splits a top-down canvas buffer into bottom-up Procreate tiles, skipping empty ones.
fn write_tiles(spec: &DocSpec, uuid: &str, canvas: &[u8], channels: usize, tiles: &mut Vec<(String, Vec<u8>)>) {
    let ts = spec.tile_size;
    let (cols, rows) = (spec.width.div_ceil(ts), spec.height.div_ceil(ts));
    for row in 0..rows {
        for col in 0..cols {
            let w = ts.min(spec.width - col * ts) as usize;
            let h = ts.min(spec.height - row * ts);
            let top = spec.height - row * ts - h;
            let mut data = Vec::with_capacity(w * h as usize * channels);
            for y in (top..top + h).rev() {
                let start = (y as usize * spec.width as usize + (col * ts) as usize) * channels;
                data.extend_from_slice(&canvas[start..start + w * channels]);
            }
            // Missing mask tiles mean "fully revealed", so only colour tiles may be skipped.
            if channels == 4 && data.iter().all(|&b| b == 0) {
                continue;
            }
            let (ext, encoded) = match spec.codec {
                TileCodec::Lz4 => ("lz4", crate::tiles::encode_apple_lz4(&data, false)),
                TileCodec::Lz4Raw => ("lz4", crate::tiles::encode_apple_lz4(&data, true)),
                TileCodec::Lzo => ("chunk", lzokay::compress::compress(&data).expect("lzo compresses")),
            };
            tiles.push((format!("{uuid}/{col}~{row}.{ext}"), encoded));
        }
    }
}

/// A synthetic MP4 for sample-table tests; payloads are not intended for decoding.
#[cfg(feature = "timelapse")]
pub fn timelapse_segment(hevc: bool, edits: Vec<mp4_track::Edit>) -> Vec<u8> {
    use mp4_track::{AvcConfig, Codec, FourCc, HevcConfig, Mp4Writer, SampleInput, TrackConfig, TrackKind, WriterConfig};
    let codec = if hevc {
        let mut raw = vec![0; 23];
        raw[0] = 1;
        raw[21] = 0xff;
        Codec::H265 { entry: FourCc(*b"hvc1"), config: HevcConfig { raw, nal_length_size: 4, arrays: vec![], sidecars: vec![] } }
    } else {
        Codec::H264 {
            entry: FourCc(*b"avc1"),
            config: AvcConfig {
                raw: vec![1, 66, 0, 30, 255, 225, 0, 4, 0x67, 66, 0, 30, 1, 0, 2, 0x68, 0],
                profile: 66,
                profile_compat: 0,
                level: 30,
                nal_length_size: 4,
                sps: vec![vec![0x67, 66, 0, 30]],
                pps: vec![vec![0x68, 0]],
                sidecars: vec![],
            },
        }
    };
    let mut writer = Mp4Writer::new(Cursor::new(vec![]), WriterConfig::default()).unwrap();
    let id = writer
        .add_track(TrackConfig {
            kind: TrackKind::Video,
            timescale: 1000,
            language: "und".into(),
            handler_name: "video".into(),
            codec,
            width: 16.0,
            height: 16.0,
            edit_list: edits,
        })
        .unwrap();
    for (cts, is_sync, data) in [(20, true, &[0, 0, 0, 2, 0x65, 1][..]), (-10, false, &[0, 0, 0, 2, 0x41, 2][..])] {
        writer.write_sample(id, &SampleInput { data, duration: 100, cts_offset: cts, is_sync }).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// Add arbitrary entries to a synthetic document archive.
pub fn with_entries(bytes: Vec<u8>, entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new_append(Cursor::new(bytes)).unwrap();
    for (name, bytes) in entries {
        writer.start_file(*name, SimpleFileOptions::default()).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}
