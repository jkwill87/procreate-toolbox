//! Writing documents out as PNG, JPEG or layered PSD.

mod psd;
mod raster;

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Document, Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Png,
    Jpeg,
    Psd,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Png, Format::Jpeg, Format::Psd];

    /// Parses a format name or file extension, case-insensitively.
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "png" => Some(Format::Png),
            "jpg" | "jpeg" => Some(Format::Jpeg),
            "psd" => Some(Format::Psd),
            _ => None,
        }
    }

    pub fn from_path(path: impl AsRef<Path>) -> Option<Self> {
        path.as_ref().extension().and_then(|e| e.to_str()).and_then(Self::from_name)
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::Psd => "psd",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Png => "PNG",
            Format::Jpeg => "JPEG",
            Format::Psd => "PSD",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ExportOptions {
    /// Leave the background out (PNG and PSD). JPEG has no alpha, so it always
    /// gets a background, falling back to white.
    pub transparent: bool,
    /// JPEG quality, 1 to 100.
    pub jpeg_quality: u8,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self { transparent: false, jpeg_quality: 90 }
    }
}

impl Document {
    /// Writes the document to `path`, replacing any existing file.
    pub fn export(&self, path: impl AsRef<Path>, format: Format, opts: &ExportOptions) -> Result<()> {
        let path = path.as_ref();
        let file = File::create(path).map_err(|source| Error::File { path: path.to_owned(), source })?;
        let mut out = BufWriter::new(file);
        self.export_to(&mut out, format, opts)?;
        out.flush()?;
        Ok(())
    }

    pub fn export_to(&self, out: &mut impl Write, format: Format, opts: &ExportOptions) -> Result<()> {
        match format {
            Format::Png => raster::write_png(self, out, opts),
            Format::Jpeg => raster::write_jpeg(self, out, opts),
            Format::Psd => psd::write_psd(self, out, opts),
        }
    }
}
