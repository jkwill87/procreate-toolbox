use std::io::Write;

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder, RgbImage};

use super::ExportOptions;
use crate::{CompositeOptions, Document, Result};

fn icc(doc: &Document) -> Option<Vec<u8>> {
    doc.meta.color_profile.as_ref().map(|p| p.icc.clone()).filter(|icc| !icc.is_empty())
}

pub(super) fn write_png(doc: &Document, out: &mut impl Write, opts: &ExportOptions) -> Result<()> {
    let img = doc.composite(&CompositeOptions { background: !opts.transparent, orient: true })?;
    let mut encoder = PngEncoder::new(out);
    if let Some(icc) = icc(doc) {
        // Unsupported profiles are skipped rather than failing the export.
        let _ = encoder.set_icc_profile(icc);
    }
    encoder.write_image(&img, img.width(), img.height(), ExtendedColorType::Rgba8)?;
    Ok(())
}

pub(super) fn write_jpeg(doc: &Document, out: &mut impl Write, opts: &ExportOptions) -> Result<()> {
    let img = doc.composite(&CompositeOptions { background: true, orient: true })?;
    let mut rgb = RgbImage::new(img.width(), img.height());
    for (dst, src) in rgb.pixels_mut().zip(img.pixels()) {
        let a = src[3] as u32;
        for i in 0..3 {
            dst[i] = ((src[i] as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
        }
    }
    let mut encoder = JpegEncoder::new_with_quality(out, opts.jpeg_quality.clamp(1, 100));
    if let Some(icc) = icc(doc) {
        let _ = encoder.set_icc_profile(icc);
    }
    encoder.write_image(&rgb, rgb.width(), rgb.height(), ExtendedColorType::Rgb8)?;
    Ok(())
}
