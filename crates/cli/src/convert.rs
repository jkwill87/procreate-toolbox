use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use procreate::Document;
use procreate::export::{ExportOptions, Format};

#[derive(clap::Args)]
pub struct Args {
    /// A .procreate file and an output path, in either order.
    #[arg(num_args = 2, value_names = ["INPUT", "OUTPUT"], required = true)]
    paths: Vec<PathBuf>,

    /// Output format; inferred from the output extension when omitted.
    #[arg(short, long, value_parser = parse_format)]
    format: Option<OutputFormat>,

    /// Omit the background (PNG and PSD only).
    #[arg(short, long)]
    transparent: bool,

    /// JPEG quality, 1 to 100 (default: 90).
    #[arg(short, long, value_parser = clap::value_parser!(u8).range(1..=100))]
    quality: Option<u8>,

    /// Overwrite the output if it exists.
    #[arg(long)]
    force: bool,
}

#[derive(Clone, Copy)]
enum OutputFormat {
    Image(Format),
    Mp4,
}
impl OutputFormat {
    fn from_path(path: &Path) -> Option<Self> {
        path.extension()?.to_str().and_then(|s| parse_format(s).ok())
    }
}
fn parse_format(s: &str) -> Result<OutputFormat, String> {
    if s.eq_ignore_ascii_case("mp4") {
        return Ok(OutputFormat::Mp4);
    }
    Format::from_name(s).map(OutputFormat::Image).ok_or_else(|| format!("unknown format `{s}`; expected png, jpg, psd or mp4"))
}

fn is_procreate(path: &Path) -> bool {
    let by_extension = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("procreate"));
    by_extension || (path.is_file() && procreate::is_procreate_file(path))
}

/// Picks which of the two paths is the input. Extension wins; otherwise sniff
/// existing files for a Procreate archive.
fn split_paths(a: &Path, b: &Path) -> anyhow::Result<(PathBuf, PathBuf)> {
    match (is_procreate(a), is_procreate(b)) {
        (true, false) => Ok((a.to_owned(), b.to_owned())),
        (false, true) => Ok((b.to_owned(), a.to_owned())),
        (true, true) => bail!("both paths look like .procreate files; converting to .procreate is not supported"),
        (false, false) => bail!("neither {} nor {} is a .procreate file", a.display(), b.display()),
    }
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let [a, b] = <[PathBuf; 2]>::try_from(args.paths).map_err(|_| anyhow::anyhow!("expected two paths"))?;
    let (input, output) = split_paths(&a, &b)?;

    let format = match args.format {
        Some(f) => f,
        None => OutputFormat::from_path(&output).with_context(|| format!("can't tell the output format from {}; use --format", output.display()))?,
    };
    if !input.is_file() {
        bail!("{} does not exist", input.display());
    }
    if output.exists() && !args.force {
        bail!("{} already exists; pass --force to overwrite", output.display());
    }

    if matches!(format, OutputFormat::Mp4) {
        if args.quality.is_some() || args.transparent {
            bail!("--quality and --transparent are not supported for MP4");
        }
        #[cfg(not(feature = "timelapse"))]
        bail!("MP4 export requires the timelapse feature");
    }
    let doc = Document::open(&input).with_context(|| format!("reading {}", input.display()))?;
    match format {
        OutputFormat::Image(format) => {
            let opts = ExportOptions { transparent: args.transparent, jpeg_quality: args.quality.unwrap_or(90) };
            doc.export(&output, format, &opts).with_context(|| format!("writing {}", output.display()))?;
        }
        OutputFormat::Mp4 => {
            #[cfg(feature = "timelapse")]
            doc.export_timelapse(&output, args.force).with_context(|| format!("writing {}", output.display()))?;
        }
    }
    eprintln!("Wrote {}", output.display());
    Ok(())
}
