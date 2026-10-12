//! A serialisable summary of a document, for `procreate-toolbox info`.

use rayon::prelude::*;
use serde::Serialize;

use crate::Result;
use crate::blend::BlendMode;
use crate::document::{Document, Rect};
use crate::model::{Node, Orientation};

#[derive(Debug, Serialize)]
pub struct DocumentInfo {
    pub name: Option<String>,
    pub author: Option<String>,
    /// Canvas size as exported, after orientation.
    pub width: u32,
    pub height: u32,
    pub tile_size: u32,
    pub dpi: Option<f32>,
    pub orientation: Orientation,
    pub flipped_horizontally: bool,
    pub flipped_vertically: bool,
    pub background_color: String,
    pub background_hidden: bool,
    pub color_profile: Option<String>,
    pub stroke_count: Option<i64>,
    pub tracked_time_seconds: Option<f64>,
    pub format_version: Option<i64>,
    pub layer_count: usize,
    pub has_thumbnail: bool,
    pub video_segments: usize,
    pub file_size: usize,
    /// Top-most first.
    pub layers: Vec<NodeInfo>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum NodeInfo {
    Layer(LayerInfo),
    Group(GroupInfo),
}

#[derive(Debug, Serialize)]
pub struct LayerInfo {
    pub name: String,
    pub uuid: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub clipped: bool,
    pub locked: bool,
    pub alpha_locked: bool,
    pub has_mask: bool,
    pub tiles: usize,
    /// Bounds of visible content in exported coordinates; `None` if empty.
    pub bounds: Option<Rect>,
}

#[derive(Debug, Serialize)]
pub struct GroupInfo {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub children: Vec<NodeInfo>,
}

impl Document {
    pub fn info(&self) -> Result<DocumentInfo> {
        let m = &self.meta;
        let (width, height) = m.oriented_size();
        let [r, g, b, a] = m.background_color.map(|c| (c * 255.0).round() as u8);
        let mut layer_count = 0;
        crate::model::for_each_layer(&self.layers, &mut |_| layer_count += 1);
        Ok(DocumentInfo {
            name: m.name.clone(),
            author: m.author.clone(),
            width,
            height,
            tile_size: m.tile_size,
            dpi: m.dpi,
            orientation: m.orientation,
            flipped_horizontally: m.flipped_horizontally,
            flipped_vertically: m.flipped_vertically,
            background_color: format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
            background_hidden: m.background_hidden,
            color_profile: m.color_profile.as_ref().and_then(|p| p.name.clone()),
            stroke_count: m.stroke_count,
            tracked_time_seconds: m.tracked_time_seconds,
            format_version: m.format_version,
            layer_count,
            has_thumbnail: self.has_thumbnail(),
            video_segments: self.video_segments(),
            file_size: self.file_size(),
            layers: self.node_infos(&self.layers)?,
        })
    }

    fn node_infos(&self, nodes: &[Node]) -> Result<Vec<NodeInfo>> {
        nodes
            .par_iter()
            .map(|node| {
                Ok(match node {
                    Node::Layer(l) => NodeInfo::Layer(LayerInfo {
                        name: l.display_name().to_owned(),
                        uuid: l.uuid.clone(),
                        visible: !l.hidden,
                        opacity: l.opacity,
                        blend: l.blend,
                        clipped: l.clipped,
                        locked: l.locked,
                        alpha_locked: l.preserve_alpha,
                        has_mask: l.mask.is_some(),
                        tiles: self.tile_count(l),
                        bounds: self.layer_bounds(l)?,
                    }),
                    Node::Group(g) => NodeInfo::Group(GroupInfo {
                        name: g.display_name().to_owned(),
                        visible: !g.hidden,
                        opacity: g.opacity,
                        blend: g.blend,
                        children: self.node_infos(&g.children)?,
                    }),
                })
            })
            .collect()
    }
}
