//! A small layered PSD writer: 8-bit RGB, one raster layer per Procreate layer,
//! groups as section dividers, PackBits-compressed channels and a merged image.

use std::io::Write;

use image::RgbaImage;

use super::ExportOptions;
use crate::{BlendMode, CompositeOptions, Document, Error, Node, Rect, Result};

const MAX_PSD_DIMENSION: u32 = 30_000;

struct Record {
    name: String,
    rect: Rect,
    /// Alpha (-1), then red, green, blue; each already PackBits-encoded.
    channels: Vec<(i16, Vec<u8>)>,
    blend: [u8; 4],
    opacity: u8,
    clipped: bool,
    hidden: bool,
    section: Option<Section>,
}

#[derive(Clone, Copy)]
enum Section {
    OpenFolder { blend: [u8; 4] },
    End,
}

pub(super) fn write_psd(doc: &Document, out: &mut impl Write, opts: &ExportOptions) -> Result<()> {
    let (width, height) = doc.meta.oriented_size();
    if width > MAX_PSD_DIMENSION || height > MAX_PSD_DIMENSION {
        return Err(Error::Unsupported(format!("{width}x{height} is larger than PSD's {MAX_PSD_DIMENSION}px limit")));
    }

    let mut records = Vec::new();
    if !opts.transparent {
        records.push(background_record(doc, width, height));
    }
    collect_records(doc, &doc.layers, &mut records)?;

    let merged = doc.composite(&CompositeOptions { background: !opts.transparent, orient: true })?;
    let merged_alpha = merged.pixels().any(|p| p[3] != 255);

    let mut buf = Vec::new();
    // Header.
    buf.extend_from_slice(b"8BPS");
    put_u16(&mut buf, 1);
    buf.extend_from_slice(&[0; 6]);
    put_u16(&mut buf, if merged_alpha { 4 } else { 3 });
    put_u32(&mut buf, height);
    put_u32(&mut buf, width);
    put_u16(&mut buf, 8);
    put_u16(&mut buf, 3);
    // Colour mode data.
    put_u32(&mut buf, 0);
    // Image resources.
    let resources = image_resources(doc);
    put_u32(&mut buf, resources.len() as u32);
    buf.extend_from_slice(&resources);
    out.write_all(&buf)?;
    buf.clear();

    // Layer and mask information.
    let layer_info = layer_info(&records, merged_alpha);
    put_u32(&mut buf, (layer_info.len() + 8) as u32);
    put_u32(&mut buf, layer_info.len() as u32);
    out.write_all(&buf)?;
    out.write_all(&layer_info)?;
    out.write_all(&0u32.to_be_bytes())?;
    drop(layer_info);

    // Merged image: RLE, all row counts first, then every channel's rows.
    let channel_count = if merged_alpha { 4 } else { 3 };
    let mut counts = Vec::with_capacity(channel_count * height as usize * 2);
    let mut data = Vec::new();
    let mut row = vec![0u8; width as usize];
    for c in 0..channel_count {
        for y in 0..height {
            for (x, v) in row.iter_mut().enumerate() {
                let p = merged.get_pixel(x as u32, y);
                // Photoshop stores a transparent merged image matted against white.
                *v = if c < 3 && merged_alpha { ((p[c] as u32 * p[3] as u32 + 255 * (255 - p[3] as u32) + 127) / 255) as u8 } else { p[c] };
            }
            let before = data.len();
            packbits(&row, &mut data);
            put_u16(&mut counts, (data.len() - before) as u16);
        }
    }
    out.write_all(&1u16.to_be_bytes())?;
    out.write_all(&counts)?;
    out.write_all(&data)?;
    Ok(())
}

fn background_record(doc: &Document, width: u32, height: u32) -> Record {
    let [r, g, b, _] = doc.meta.background_color.map(|c| (c * 255.0).round() as u8);
    let rect = Rect { x: 0, y: 0, width, height };
    let solid = |v: u8| encode_channel(width, height, |_| vec![v; width as usize]);
    Record {
        name: "Background".into(),
        rect,
        channels: vec![(-1, solid(255)), (0, solid(r)), (1, solid(g)), (2, solid(b))],
        blend: *b"norm",
        opacity: 255,
        clipped: false,
        hidden: doc.meta.background_hidden,
        section: None,
    }
}

/// Appends records bottom-most first, which is the order PSD expects.
fn collect_records(doc: &Document, nodes: &[Node], records: &mut Vec<Record>) -> Result<()> {
    let mut has_base = false;
    for node in nodes.iter().rev() {
        match node {
            Node::Group(group) => {
                has_base = false;
                records.push(section_record("</Layer group>", Section::End));
                collect_records(doc, &group.children, records)?;
                let blend = if group.is_pass_through() { *b"pass" } else { *group.blend.psd_key() };
                let mut folder = section_record(group.display_name(), Section::OpenFolder { blend });
                folder.blend = blend;
                folder.opacity = opacity_byte(group.opacity);
                folder.hidden = group.hidden;
                records.push(folder);
            }
            Node::Layer(layer) => {
                let clipped = layer.clipped && has_base;
                has_base = true;
                let (rect, channels) = match doc.render_layer(layer)? {
                    Some((rect, img)) => (rect, rgba_channels(&img)),
                    None => (Rect { x: 0, y: 0, width: 0, height: 0 }, empty_channels()),
                };
                records.push(Record {
                    name: layer.display_name().to_owned(),
                    rect,
                    channels,
                    blend: *layer.blend.psd_key(),
                    opacity: opacity_byte(layer.opacity),
                    clipped,
                    hidden: layer.hidden,
                    section: None,
                });
            }
        }
    }
    Ok(())
}

fn section_record(name: &str, section: Section) -> Record {
    Record {
        name: name.to_owned(),
        rect: Rect { x: 0, y: 0, width: 0, height: 0 },
        channels: empty_channels(),
        blend: *BlendMode::Normal.psd_key(),
        opacity: 255,
        clipped: false,
        hidden: false,
        section: Some(section),
    }
}

fn opacity_byte(opacity: f32) -> u8 {
    (opacity.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn empty_channels() -> Vec<(i16, Vec<u8>)> {
    [-1, 0, 1, 2].into_iter().map(|id| (id, Vec::new())).collect()
}

fn rgba_channels(img: &RgbaImage) -> Vec<(i16, Vec<u8>)> {
    let (w, h) = img.dimensions();
    let raw = img.as_raw();
    [(-1i16, 3usize), (0, 0), (1, 1), (2, 2)]
        .into_iter()
        .map(|(id, offset)| {
            let data = encode_channel(w, h, |y| (0..w as usize).map(|x| raw[(y as usize * w as usize + x) * 4 + offset]).collect());
            (id, data)
        })
        .collect()
}

/// PackBits-encodes a channel as `[row counts][rows]`, calling `row_of(y)` for each row.
fn encode_channel(width: u32, height: u32, row_of: impl Fn(u32) -> Vec<u8>) -> Vec<u8> {
    let mut counts = Vec::with_capacity(height as usize * 2);
    let mut data = Vec::with_capacity(width as usize);
    for y in 0..height {
        let row = row_of(y);
        let before = data.len();
        packbits(&row, &mut data);
        put_u16(&mut counts, (data.len() - before) as u16);
    }
    counts.extend_from_slice(&data);
    counts
}

fn layer_info(records: &[Record], merged_alpha: bool) -> Vec<u8> {
    let mut buf = Vec::new();
    let count = records.len() as i16;
    buf.extend_from_slice(&(if merged_alpha { -count } else { count }).to_be_bytes());

    for r in records {
        let top = r.rect.y as i32;
        let left = r.rect.x as i32;
        for v in [top, left, top + r.rect.height as i32, left + r.rect.width as i32] {
            buf.extend_from_slice(&v.to_be_bytes());
        }
        put_u16(&mut buf, r.channels.len() as u16);
        for (id, data) in &r.channels {
            buf.extend_from_slice(&id.to_be_bytes());
            put_u32(&mut buf, (data.len() + 2) as u32);
        }
        buf.extend_from_slice(b"8BIM");
        buf.extend_from_slice(&r.blend);
        buf.push(r.opacity);
        buf.push(r.clipped as u8);
        let mut flags = 0u8;
        if r.hidden {
            flags |= 0x02;
        }
        if r.section.is_some() {
            // Bit 3 marks bit 4 as meaningful; bit 4 says pixel data is irrelevant.
            flags |= 0x08 | 0x10;
        }
        buf.push(flags);
        buf.push(0);

        let mut extra = Vec::new();
        put_u32(&mut extra, 0); // layer mask
        put_u32(&mut extra, 0); // blending ranges
        pascal_name(&mut extra, &r.name);
        additional_info(&mut extra, b"luni", &unicode_name(&r.name));
        if let Some(section) = r.section {
            let mut data = Vec::new();
            match section {
                Section::OpenFolder { blend } => {
                    put_u32(&mut data, 1);
                    data.extend_from_slice(b"8BIM");
                    data.extend_from_slice(&blend);
                }
                Section::End => put_u32(&mut data, 3),
            }
            additional_info(&mut extra, b"lsct", &data);
        }
        put_u32(&mut buf, extra.len() as u32);
        buf.extend_from_slice(&extra);
    }

    for r in records {
        for (_, data) in &r.channels {
            if data.is_empty() {
                put_u16(&mut buf, 0);
            } else {
                put_u16(&mut buf, 1);
                buf.extend_from_slice(data);
            }
        }
    }
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
    buf
}

fn image_resources(doc: &Document) -> Vec<u8> {
    let mut buf = Vec::new();
    if let Some(dpi) = doc.meta.dpi.filter(|d| *d > 0.0) {
        let fixed = (dpi as f64 * 65536.0).round() as u32;
        let mut data = Vec::new();
        for _ in 0..2 {
            put_u32(&mut data, fixed);
            put_u16(&mut data, 1); // pixels per inch
            put_u16(&mut data, 1); // inches
        }
        resource(&mut buf, 1005, &data);
    }
    if let Some(icc) = doc.meta.color_profile.as_ref().map(|p| &p.icc).filter(|icc| !icc.is_empty()) {
        resource(&mut buf, 1039, icc);
    }
    buf
}

fn resource(buf: &mut Vec<u8>, id: u16, data: &[u8]) {
    buf.extend_from_slice(b"8BIM");
    put_u16(buf, id);
    buf.extend_from_slice(&[0, 0]); // empty, even-padded Pascal name
    put_u32(buf, data.len() as u32);
    buf.extend_from_slice(data);
    if !data.len().is_multiple_of(2) {
        buf.push(0);
    }
}

fn additional_info(buf: &mut Vec<u8>, key: &[u8; 4], data: &[u8]) {
    buf.extend_from_slice(b"8BIM");
    buf.extend_from_slice(key);
    let padded = data.len().next_multiple_of(4);
    put_u32(buf, padded as u32);
    buf.extend_from_slice(data);
    buf.resize(buf.len() + padded - data.len(), 0);
}

/// Legacy single-byte name, padded so the field is a multiple of 4 bytes.
fn pascal_name(buf: &mut Vec<u8>, name: &str) {
    let bytes: Vec<u8> = name.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() { c as u8 } else { b'?' }).take(255).collect();
    let start = buf.len();
    buf.push(bytes.len() as u8);
    buf.extend_from_slice(&bytes);
    while !(buf.len() - start).is_multiple_of(4) {
        buf.push(0);
    }
}

fn unicode_name(name: &str) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut data = Vec::with_capacity(4 + units.len() * 2);
    put_u32(&mut data, units.len() as u32);
    for u in units {
        put_u16(&mut data, u);
    }
    data
}

fn put_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_be_bytes());
}

fn put_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_be_bytes());
}

/// Apple PackBits run-length encoding of one row.
fn packbits(row: &[u8], out: &mut Vec<u8>) {
    let n = row.len();
    let mut i = 0;
    while i < n {
        let mut run = 1;
        while i + run < n && run < 128 && row[i + run] == row[i] {
            run += 1;
        }
        if run >= 2 {
            out.push((1 - run as i32) as i8 as u8);
            out.push(row[i]);
            i += run;
        } else {
            let start = i;
            i += 1;
            while i < n && i - start < 128 && !(i + 1 < n && row[i] == row[i + 1]) {
                i += 1;
            }
            out.push((i - start - 1) as u8);
            out.extend_from_slice(&row[start..i]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::packbits;

    fn unpack(mut data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some((&h, rest)) = data.split_first() {
            let h = h as i8;
            if h >= 0 {
                let n = h as usize + 1;
                out.extend_from_slice(&rest[..n]);
                data = &rest[n..];
            } else {
                out.extend(std::iter::repeat_n(rest[0], (1 - h as i32) as usize));
                data = &rest[1..];
            }
        }
        out
    }

    #[test]
    fn packbits_round_trips() {
        let cases: Vec<Vec<u8>> =
            vec![vec![], vec![7], vec![1, 2, 3, 4], vec![9; 300], (0..=255u8).cycle().take(700).collect(), vec![1, 1, 2, 3, 3, 3, 4, 5, 5]];
        for case in cases {
            let mut out = Vec::new();
            packbits(&case, &mut out);
            assert_eq!(unpack(&out), case);
        }
    }
}
