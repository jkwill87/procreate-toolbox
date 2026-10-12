use std::path::PathBuf;

use anyhow::Context;
use procreate::Document;
use procreate::info::{DocumentInfo, NodeInfo};

#[derive(clap::Args)]
pub struct Args {
    file: PathBuf,

    /// Print JSON instead of a readable summary.
    #[arg(long)]
    json: bool,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let doc = Document::open(&args.file).with_context(|| format!("reading {}", args.file.display()))?;
    let info = doc.info()?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&info)?);
    } else {
        print!("{}", render(&info));
    }
    Ok(())
}

fn render(info: &DocumentInfo) -> String {
    let mut out = String::new();
    let mut field = |label: &str, value: String| out.push_str(&format!("{:<15}{value}\n", format!("{label}:")));
    let none = || "(none)".to_string();

    field("Name", info.name.clone().unwrap_or_else(none));
    field("Author", info.author.clone().unwrap_or_else(none));
    let dpi = info.dpi.map(|d| format!(" at {d} dpi")).unwrap_or_default();
    field("Canvas", format!("{} x {} px{dpi}", info.width, info.height));
    field("Orientation", format!("{}°", info.orientation.degrees()));
    let flips = match (info.flipped_horizontally, info.flipped_vertically) {
        (false, false) => "no".to_string(),
        (true, false) => "horizontally".to_string(),
        (false, true) => "vertically".to_string(),
        (true, true) => "horizontally and vertically".to_string(),
    };
    field("Flipped", flips);
    field("Background", format!("{}{}", info.background_color, if info.background_hidden { " (hidden)" } else { "" }));
    field("Color profile", info.color_profile.clone().unwrap_or_else(none));
    field("Strokes", info.stroke_count.map(|s| s.to_string()).unwrap_or_else(none));
    field("Time spent", info.tracked_time_seconds.map(duration).unwrap_or_else(none));
    field("Tile size", format!("{} px", info.tile_size));
    field("Timelapse", format!("{} segment{}", info.video_segments, if info.video_segments == 1 { "" } else { "s" }));
    field("Thumbnail", if info.has_thumbnail { "yes" } else { "no" }.to_string());
    field("File size", bytes(info.file_size));
    field("Layers", info.layer_count.to_string());

    out.push_str("\nLayers, top to bottom:\n");
    let mut rows = Vec::new();
    collect_rows(&info.layers, 0, &mut rows);
    let name_width = rows.iter().map(|r| r[0].chars().count()).max().unwrap_or(0);
    let widths: Vec<usize> = (1..5).map(|i| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0)).collect();
    for row in rows {
        let mut line = format!("  {:<name_width$}", row[0]);
        for (i, w) in widths.iter().enumerate() {
            line.push_str(&format!("  {:<w$}", row[i + 1]));
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

fn collect_rows(nodes: &[NodeInfo], depth: usize, rows: &mut Vec<[String; 5]>) {
    let indent = "  ".repeat(depth);
    for node in nodes {
        match node {
            NodeInfo::Group(g) => {
                let vis = if g.visible { "[x]" } else { "[ ]" };
                rows.push([format!("{indent}{vis} {}/", g.name), g.blend.name().to_string(), percent(g.opacity), String::new(), String::new()]);
                collect_rows(&g.children, depth + 1, rows);
            }
            NodeInfo::Layer(l) => {
                let vis = if l.visible { "[x]" } else { "[ ]" };
                let flags: Vec<&str> = [(l.clipped, "clipped"), (l.has_mask, "mask"), (l.locked, "locked"), (l.alpha_locked, "alpha-lock")]
                    .into_iter()
                    .filter_map(|(on, s)| on.then_some(s))
                    .collect();
                let bounds = match l.bounds {
                    Some(b) => format!("{}x{} at ({}, {})", b.width, b.height, b.x, b.y),
                    None => "empty".to_string(),
                };
                rows.push([format!("{indent}{vis} {}", l.name), l.blend.name().to_string(), percent(l.opacity), flags.join(" "), bounds]);
            }
        }
    }
}

fn percent(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

fn duration(seconds: f64) -> String {
    let s = seconds.round() as u64;
    match (s / 3600, (s % 3600) / 60, s % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m {s}s"),
        (h, m, _) => format!("{h}h {m}m"),
    }
}

fn bytes(n: usize) -> String {
    let n = n as f64;
    if n >= 1e9 {
        format!("{:.1} GB", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.1} MB", n / 1e6)
    } else if n >= 1e3 {
        format!("{:.1} KB", n / 1e3)
    } else {
        format!("{n} B")
    }
}
