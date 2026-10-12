//! Background work: loading, compositing, file dialogs and exports run on worker
//! threads and report back over a channel, waking the UI when done.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use image::RgbaImage;
use image::imageops::{FilterType, overlay, resize};
use procreate::{CompositeOptions, Document, Layer};
use rayon::prelude::*;

pub type TabId = u64;

pub enum JobResult {
    Loaded { tab: TabId, result: Result<Box<Loaded>, String> },
    Rendered { tab: TabId, generation: u64, result: Result<RgbaImage, String> },
    Picked(Vec<PathBuf>),
    Exported(Result<PathBuf, String>),
    Cancelled,
}

pub struct Loaded {
    pub doc: Document,
    pub image: RgbaImage,
    /// Small previews keyed by layer UUID.
    pub thumbnails: HashMap<String, RgbaImage>,
}

pub struct Jobs {
    tx: Sender<JobResult>,
    rx: Receiver<JobResult>,
    ctx: egui::Context,
}

impl Jobs {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = channel();
        Self { tx, rx, ctx }
    }

    pub fn spawn(&self, name: &str, job: impl FnOnce() -> JobResult + Send + 'static) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let spawned = std::thread::Builder::new().name(name.into()).spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
        if let Err(err) = spawned {
            let _ = self.tx.send(JobResult::Exported(Err(format!("could not start {name}: {err}"))));
        }
    }

    pub fn poll(&self) -> Vec<JobResult> {
        self.rx.try_iter().collect()
    }
}

const THUMBNAIL_SIZE: f32 = 64.0;

pub fn load(path: PathBuf) -> Result<Box<Loaded>, String> {
    let doc = Document::open(&path).map_err(|e| e.to_string())?;
    let image = doc.composite(&CompositeOptions::default()).map_err(|e| e.to_string())?;
    let mut layers = Vec::new();
    procreate::for_each_layer(&doc.layers, &mut |l| layers.push(l));
    let thumbnails = layers.par_iter().map(|layer| (layer.uuid.clone(), thumbnail(&doc, layer))).collect();
    Ok(Box::new(Loaded { doc, image, thumbnails }))
}

/// The layer drawn at its position on a small canvas-shaped preview.
fn thumbnail(doc: &Document, layer: &Layer) -> RgbaImage {
    let (w, h) = doc.meta.oriented_size();
    let scale = THUMBNAIL_SIZE / w.max(h) as f32;
    let (tw, th) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
    let mut out = RgbaImage::new(tw, th);
    if let Ok(Some((rect, crop))) = doc.render_layer(layer) {
        let cw = ((rect.width as f32 * scale).ceil() as u32).max(1);
        let ch = ((rect.height as f32 * scale).ceil() as u32).max(1);
        let small = resize(&crop, cw, ch, FilterType::Triangle);
        overlay(&mut out, &small, (rect.x as f32 * scale) as i64, (rect.y as f32 * scale) as i64);
    }
    out
}

pub fn render(doc: Document) -> Result<RgbaImage, String> {
    doc.composite(&CompositeOptions::default()).map_err(|e| e.to_string())
}
