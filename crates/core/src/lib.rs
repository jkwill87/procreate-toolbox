//! Read, composite and export Procreate `.procreate` documents.
//!
//! ```no_run
//! use procreate::{Document, export::{ExportOptions, Format}};
//!
//! let doc = Document::open("drawing.procreate")?;
//! println!("{}x{}, {} layers", doc.meta.width, doc.meta.height, doc.info()?.layer_count);
//! doc.export("drawing.psd", Format::Psd, &ExportOptions::default())?;
//! # Ok::<(), procreate::Error>(())
//! ```

mod archive;
pub mod blend;
mod composite;
mod document;
mod error;
pub mod export;
pub mod info;
mod model;
mod tiles;
#[cfg(feature = "timelapse")]
pub mod timelapse;

#[cfg(any(test, feature = "test-util"))]
pub mod testutil;

pub use blend::BlendMode;
pub use composite::CompositeOptions;
pub use document::{Document, Rect, is_procreate_file};
pub use error::{Error, Result};
pub use model::{ColorProfile, Group, Layer, Metadata, Node, Orientation, for_each_layer};
