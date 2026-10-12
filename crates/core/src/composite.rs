//! CPU compositor. Works one canvas tile at a time, in parallel, so memory use
//! stays proportional to the output image rather than the layer count.

use image::{RgbaImage, imageops};
use rayon::prelude::*;

use crate::Result;
use crate::blend::{BlendMode, composite_pixel};
use crate::document::{Document, Rect};
use crate::model::{Layer, Metadata, Node, Orientation};

#[derive(Debug, Clone, Copy)]
pub struct CompositeOptions {
    /// Paint the document background colour, unless the document hides it.
    pub background: bool,
    /// Apply the document's orientation and flips.
    pub orient: bool,
}

impl Default for CompositeOptions {
    fn default() -> Self {
        Self { background: true, orient: true }
    }
}

type Px = [f32; 4];

enum ClipBase {
    /// The base layer is hidden or empty here, so clipped layers draw nothing.
    Empty,
    Alpha(Vec<f32>),
}

fn lut() -> &'static [f32; 256] {
    static LUT: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| i as f32 / 255.0))
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Converts premultiplied float pixels to straight RGBA8 bytes.
fn unpremultiply_into(px: &[Px], out: &mut Vec<u8>) {
    out.reserve(px.len() * 4);
    for p in px {
        let a = p[3];
        if a <= 0.0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            out.extend_from_slice(&[to_u8(p[0] / a), to_u8(p[1] / a), to_u8(p[2] / a), to_u8(a)]);
        }
    }
}

impl Document {
    /// Background colour as a premultiplied pixel, or `None` if not painted.
    fn background_px(&self, opts: &CompositeOptions) -> Option<Px> {
        if !opts.background || self.meta.background_hidden {
            return None;
        }
        let [r, g, b, a] = self.meta.background_color;
        Some([r * a, g * a, b * a, a])
    }

    /// Flattens all visible layers into a straight-alpha RGBA image.
    pub fn composite(&self, opts: &CompositeOptions) -> Result<RgbaImage> {
        let (cols, rows) = self.grid();
        let bg = self.background_px(opts);
        let tiles: Vec<(u32, u32)> = (0..rows).flat_map(|r| (0..cols).map(move |c| (c, r))).collect();
        let rendered = tiles
            .par_iter()
            .map(|&(col, row)| {
                let rect = self.tile_rect(col, row);
                let mut buf = vec![bg.unwrap_or([0.0; 4]); (rect.width * rect.height) as usize];
                self.composite_nodes(&self.layers, col, row, &mut buf)?;
                let mut bytes = Vec::new();
                unpremultiply_into(&buf, &mut bytes);
                Ok((rect, bytes))
            })
            .collect::<Result<Vec<_>>>()?;

        let mut img = RgbaImage::new(self.meta.width, self.meta.height);
        for (rect, bytes) in rendered {
            blit(&mut img, rect, &bytes);
        }
        Ok(if opts.orient { orient_image(&self.meta, img) } else { img })
    }

    fn composite_nodes(&self, nodes: &[Node], col: u32, row: u32, dst: &mut [Px]) -> Result<()> {
        let mut base: Option<ClipBase> = None;
        for node in nodes.iter().rev() {
            match node {
                Node::Group(group) => {
                    base = None;
                    if group.hidden {
                        continue;
                    }
                    if group.is_pass_through() {
                        self.composite_nodes(&group.children, col, row, dst)?;
                    } else {
                        let mut isolated = vec![[0.0; 4]; dst.len()];
                        self.composite_nodes(&group.children, col, row, &mut isolated)?;
                        for (d, s) in dst.iter_mut().zip(&isolated) {
                            composite_pixel(group.blend, d, s.map(|v| v * group.opacity));
                        }
                    }
                }
                Node::Layer(layer) => match (&base, layer.clipped) {
                    (Some(clip), true) => {
                        let ClipBase::Alpha(alpha) = clip else { continue };
                        if layer.hidden {
                            continue;
                        }
                        if let Some(px) = self.layer_tile(layer, col, row, true)? {
                            for ((d, s), a) in dst.iter_mut().zip(&px).zip(alpha) {
                                composite_pixel(layer.blend, d, s.map(|v| v * a));
                            }
                        }
                    }
                    _ => {
                        let px = if layer.hidden { None } else { self.layer_tile(layer, col, row, true)? };
                        base = Some(match px {
                            Some(px) => {
                                blend_into(layer.blend, dst, &px);
                                ClipBase::Alpha(px.iter().map(|p| p[3]).collect())
                            }
                            None => ClipBase::Empty,
                        });
                    }
                },
            }
        }
        Ok(())
    }

    /// One layer tile as premultiplied floats with its mask applied, and opacity
    /// too when `with_opacity` is set. `None` if the tile is empty.
    fn layer_tile(&self, layer: &Layer, col: u32, row: u32, with_opacity: bool) -> Result<Option<Vec<Px>>> {
        let Some(bytes) = self.read_tile(layer, col, row, 4)? else { return Ok(None) };
        let lut = lut();
        let mask = match &layer.mask {
            Some(mask) if !mask.hidden => self.read_tile(mask, col, row, 1)?,
            _ => None,
        };
        let opacity = if with_opacity { layer.opacity } else { 1.0 };
        let px = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let k = opacity * mask.as_ref().map_or(1.0, |m| lut[m[i] as usize]);
                [lut[p[0] as usize] * k, lut[p[1] as usize] * k, lut[p[2] as usize] * k, lut[p[3] as usize] * k]
            })
            .collect();
        Ok(Some(px))
    }

    /// Bounds of a layer's visible pixels (mask applied) in oriented canvas
    /// coordinates, or `None` if the layer is empty.
    pub fn layer_bounds(&self, layer: &Layer) -> Result<Option<Rect>> {
        Ok(self.layer_bounds_unoriented(layer)?.map(|r| orient_rect(&self.meta, r)))
    }

    fn layer_bounds_unoriented(&self, layer: &Layer) -> Result<Option<Rect>> {
        let (cols, rows) = self.grid();
        let tiles: Vec<(u32, u32)> = (0..rows).flat_map(|r| (0..cols).map(move |c| (c, r))).filter(|&(c, r)| self.has_tile(layer, c, r)).collect();
        let found = tiles
            .par_iter()
            .map(|&(col, row)| {
                let rect = self.tile_rect(col, row);
                let Some(px) = self.layer_tile(layer, col, row, false)? else { return Ok(None) };
                let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
                for (i, p) in px.iter().enumerate() {
                    if p[3] > 0.0 {
                        let (x, y) = (i as u32 % rect.width, i as u32 / rect.width);
                        x0 = x0.min(x);
                        y0 = y0.min(y);
                        x1 = x1.max(x + 1);
                        y1 = y1.max(y + 1);
                    }
                }
                Ok((x0 < x1).then(|| [rect.x + x0, rect.y + y0, rect.x + x1, rect.y + y1]))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(found.into_iter().flatten().reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).map(|[x0, y0, x1, y1]| Rect {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        }))
    }

    /// Renders one layer on its own, cropped to its content: straight RGBA with
    /// the mask baked in but opacity and blend mode left for the caller.
    /// Returns the crop and its position in oriented canvas coordinates.
    pub fn render_layer(&self, layer: &Layer) -> Result<Option<(Rect, RgbaImage)>> {
        let Some(bounds) = self.layer_bounds_unoriented(layer)? else { return Ok(None) };
        let (cols, rows) = self.grid();
        let tiles: Vec<(u32, u32)> = (0..rows).flat_map(|r| (0..cols).map(move |c| (c, r))).filter(|&(c, r)| self.has_tile(layer, c, r)).collect();
        let rendered = tiles
            .par_iter()
            .map(|&(col, row)| {
                let Some(px) = self.layer_tile(layer, col, row, false)? else { return Ok(None) };
                let mut bytes = Vec::new();
                unpremultiply_into(&px, &mut bytes);
                Ok(Some((self.tile_rect(col, row), bytes)))
            })
            .collect::<Result<Vec<_>>>()?;

        let mut crop = RgbaImage::new(bounds.width, bounds.height);
        for (rect, bytes) in rendered.into_iter().flatten() {
            blit_clipped(&mut crop, bounds, rect, &bytes);
        }
        let crop = orient_image(&self.meta, crop);
        Ok(Some((orient_rect(&self.meta, bounds), crop)))
    }
}

fn blend_into(mode: BlendMode, dst: &mut [Px], src: &[Px]) {
    for (d, s) in dst.iter_mut().zip(src) {
        composite_pixel(mode, d, *s);
    }
}

fn blit(img: &mut RgbaImage, rect: Rect, bytes: &[u8]) {
    let stride = rect.width as usize * 4;
    let img_stride = img.width() as usize * 4;
    let raw: &mut [u8] = img;
    for (y, src) in bytes.chunks_exact(stride).enumerate() {
        let start = (rect.y as usize + y) * img_stride + rect.x as usize * 4;
        raw[start..start + stride].copy_from_slice(src);
    }
}

/// Copies the part of a tile that falls inside `bounds` into `crop`.
fn blit_clipped(crop: &mut RgbaImage, bounds: Rect, rect: Rect, bytes: &[u8]) {
    let x0 = rect.x.max(bounds.x);
    let x1 = (rect.x + rect.width).min(bounds.x + bounds.width);
    let y0 = rect.y.max(bounds.y);
    let y1 = (rect.y + rect.height).min(bounds.y + bounds.height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let len = (x1 - x0) as usize * 4;
    let crop_stride = crop.width() as usize * 4;
    let raw: &mut [u8] = crop;
    for y in y0..y1 {
        let src = ((y - rect.y) * rect.width + (x0 - rect.x)) as usize * 4;
        let dst = (y - bounds.y) as usize * crop_stride + (x0 - bounds.x) as usize * 4;
        raw[dst..dst + len].copy_from_slice(&bytes[src..src + len]);
    }
}

/// Applies flips, then rotation.
pub(crate) fn orient_image(meta: &Metadata, mut img: RgbaImage) -> RgbaImage {
    if meta.flipped_horizontally {
        imageops::flip_horizontal_in_place(&mut img);
    }
    if meta.flipped_vertically {
        imageops::flip_vertical_in_place(&mut img);
    }
    match meta.orientation {
        Orientation::Upright => img,
        Orientation::Clockwise90 => imageops::rotate90(&img),
        Orientation::Clockwise180 => {
            imageops::rotate180_in_place(&mut img);
            img
        }
        Orientation::Clockwise270 => imageops::rotate270(&img),
    }
}

/// Maps a rect in stored canvas coordinates to oriented output coordinates,
/// matching [`orient_image`].
pub(crate) fn orient_rect(meta: &Metadata, r: Rect) -> Rect {
    let (w, h) = (meta.width, meta.height);
    let mut r = r;
    if meta.flipped_horizontally {
        r.x = w - r.x - r.width;
    }
    if meta.flipped_vertically {
        r.y = h - r.y - r.height;
    }
    match meta.orientation {
        Orientation::Upright => r,
        Orientation::Clockwise90 => Rect { x: h - r.y - r.height, y: r.x, width: r.height, height: r.width },
        Orientation::Clockwise180 => Rect { x: w - r.x - r.width, y: h - r.y - r.height, ..r },
        Orientation::Clockwise270 => Rect { x: r.y, y: w - r.x - r.width, width: r.height, height: r.width },
    }
}
