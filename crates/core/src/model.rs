use serde::Serialize;

use crate::archive::{Object, SizeString};
use crate::blend::BlendMode;
use crate::{Error, Result};

/// How the canvas was rotated in Procreate; exports are rotated to match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Orientation {
    #[default]
    Upright,
    Clockwise90,
    Clockwise180,
    Clockwise270,
}

impl Orientation {
    fn from_id(id: i64) -> Self {
        match id {
            2 => Orientation::Clockwise180,
            3 => Orientation::Clockwise270,
            4 => Orientation::Clockwise90,
            _ => Orientation::Upright,
        }
    }

    pub fn degrees(self) -> u32 {
        match self {
            Orientation::Upright => 0,
            Orientation::Clockwise90 => 90,
            Orientation::Clockwise180 => 180,
            Orientation::Clockwise270 => 270,
        }
    }

    pub fn swaps_axes(self) -> bool {
        matches!(self, Orientation::Clockwise90 | Orientation::Clockwise270)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ColorProfile {
    pub name: Option<String>,
    #[serde(skip)]
    pub icc: Vec<u8>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Metadata {
    pub name: Option<String>,
    pub author: Option<String>,
    pub width: u32,
    pub height: u32,
    pub tile_size: u32,
    pub dpi: Option<f32>,
    pub orientation: Orientation,
    pub flipped_horizontally: bool,
    pub flipped_vertically: bool,
    /// Straight RGBA in 0..=1.
    pub background_color: [f32; 4],
    pub background_hidden: bool,
    pub color_profile: Option<ColorProfile>,
    pub stroke_count: Option<i64>,
    pub tracked_time_seconds: Option<f64>,
    pub format_version: Option<i64>,
}

impl Metadata {
    /// Canvas size after orientation is applied.
    pub fn oriented_size(&self) -> (u32, u32) {
        if self.orientation.swaps_axes() { (self.height, self.width) } else { (self.width, self.height) }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Layer {
    pub uuid: String,
    pub name: Option<String>,
    pub opacity: f32,
    pub blend: BlendMode,
    pub hidden: bool,
    pub clipped: bool,
    pub locked: bool,
    pub preserve_alpha: bool,
    pub kind: i64,
    pub mask: Option<Box<Layer>>,
}

impl Layer {
    pub fn display_name(&self) -> &str {
        self.name.as_deref().unwrap_or("Layer")
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub name: Option<String>,
    pub hidden: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    /// Top-most child first.
    pub children: Vec<Node>,
}

impl Group {
    pub fn display_name(&self) -> &str {
        self.name.as_deref().unwrap_or("Group")
    }

    /// A group that can be flattened into its parent without changing the result.
    pub fn is_pass_through(&self) -> bool {
        self.blend.is_normal() && self.opacity >= 1.0
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Node {
    Layer(Layer),
    Group(Group),
}

impl Node {
    pub fn hidden(&self) -> bool {
        match self {
            Node::Layer(l) => l.hidden,
            Node::Group(g) => g.hidden,
        }
    }

    pub fn display_name(&self) -> &str {
        match self {
            Node::Layer(l) => l.display_name(),
            Node::Group(g) => g.display_name(),
        }
    }
}

/// Visits every leaf layer in the tree, top-most first.
pub fn for_each_layer<'a>(nodes: &'a [Node], f: &mut impl FnMut(&'a Layer)) {
    for node in nodes {
        match node {
            Node::Layer(l) => f(l),
            Node::Group(g) => for_each_layer(&g.children, f),
        }
    }
}

pub(crate) struct Decoded {
    pub meta: Metadata,
    pub layers: Vec<Node>,
    pub composite: Option<Layer>,
}

pub(crate) fn decode_document(root: Object<'_>) -> Result<Decoded> {
    let SizeString(width, height) = root.require("size")?;
    let tile_size: u32 = root.require("tileSize")?;
    if width == 0 || height == 0 || tile_size == 0 {
        return Err(Error::Archive(format!("invalid canvas {width}x{height} with tile size {tile_size}")));
    }

    let background_color = match root.get::<&[u8]>("backgroundColor")? {
        Some(bytes) if bytes.len() >= 16 => {
            let (chunks, _) = bytes.as_chunks::<4>();
            std::array::from_fn(|i| f32::from_le_bytes(chunks[i]).clamp(0.0, 1.0))
        }
        _ => [1.0; 4],
    };

    let color_profile = match root.get::<Object>("colorProfile")? {
        Some(profile) => {
            let icc = profile.get::<&[u8]>("SiColorProfileArchiveICCDataKey")?.map(<[u8]>::to_vec).unwrap_or_default();
            let name = profile.get::<String>("SiColorProfileArchiveICCNameKey")?;
            (!icc.is_empty() || name.is_some()).then_some(ColorProfile { name, icc })
        }
        None => None,
    };

    let meta = Metadata {
        name: root.get("name")?,
        author: root.get("authorName")?,
        width,
        height,
        tile_size,
        dpi: root.get("SilicaDocumentArchiveDPIKey")?,
        orientation: Orientation::from_id(root.get("orientation")?.unwrap_or(1)),
        flipped_horizontally: root.get("flippedHorizontally")?.unwrap_or(false),
        flipped_vertically: root.get("flippedVertically")?.unwrap_or(false),
        background_color,
        background_hidden: root.get("backgroundHidden")?.unwrap_or(false),
        color_profile,
        stroke_count: root.get("strokeCount")?,
        tracked_time_seconds: root.get("SilicaDocumentTrackedTimeKey")?,
        format_version: root.get("version")?,
    };

    let layer_list = match root.get::<Vec<Object>>("unwrappedLayers")? {
        Some(list) => list,
        None => root.require::<Vec<Object>>("layers")?,
    };
    let layers = layer_list.into_iter().map(decode_node).collect::<Result<Vec<_>>>()?;
    let composite = root.get::<Object>("composite")?.map(decode_layer).transpose()?;

    Ok(Decoded { meta, layers, composite })
}

fn decode_node(obj: Object<'_>) -> Result<Node> {
    match obj.class_name() {
        Some("SilicaGroup") => decode_group(obj).map(Node::Group),
        _ => decode_layer(obj).map(Node::Layer),
    }
}

fn decode_blend(obj: Object<'_>) -> Result<BlendMode> {
    let id = match obj.get::<u32>("extendedBlend")? {
        Some(id) => Some(id),
        None => obj.get::<u32>("blend")?,
    };
    Ok(id.map(BlendMode::from_id).unwrap_or(BlendMode::Normal))
}

fn decode_group(obj: Object<'_>) -> Result<Group> {
    let children = obj.get::<Vec<Object>>("children")?.unwrap_or_default();
    Ok(Group {
        name: obj.get("name")?,
        hidden: obj.get("isHidden")?.or(obj.get("hidden")?).unwrap_or(false),
        opacity: obj.get::<f32>("opacity")?.unwrap_or(1.0).clamp(0.0, 1.0),
        blend: decode_blend(obj)?,
        children: children.into_iter().map(decode_node).collect::<Result<_>>()?,
    })
}

fn decode_layer(obj: Object<'_>) -> Result<Layer> {
    Ok(Layer {
        uuid: obj.require("UUID")?,
        name: obj.get("name")?,
        opacity: obj.get::<f32>("opacity")?.unwrap_or(1.0).clamp(0.0, 1.0),
        blend: decode_blend(obj)?,
        hidden: obj.get("hidden")?.unwrap_or(false),
        clipped: obj.get("clipped")?.unwrap_or(false),
        locked: obj.get("locked")?.unwrap_or(false),
        preserve_alpha: obj.get("preserve")?.unwrap_or(false),
        kind: obj.get("type")?.unwrap_or(0),
        mask: obj.get::<Object>("mask")?.map(decode_layer).transpose()?.map(Box::new),
    })
}
