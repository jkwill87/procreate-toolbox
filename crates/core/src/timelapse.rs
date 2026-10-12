//! Lossless, streaming joining of recorded H.264 and HEVC segments.
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::Path;

use mp4_track::{Codec, Mp4Reader, TrackKind};

use crate::{Document, Error, Result};

fn invalid(message: impl Into<String>) -> Error {
    Error::Unsupported(message.into())
}
fn u32_at(bytes: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_be_bytes(bytes.get(at..at + 4).ok_or_else(|| invalid("truncated MP4 box"))?.try_into().unwrap()))
}
fn u64_at(bytes: &[u8], at: usize) -> Result<u64> {
    Ok(u64::from_be_bytes(bytes.get(at..at + 8).ok_or_else(|| invalid("truncated MP4 box"))?.try_into().unwrap()))
}
fn boxes(mut data: &[u8]) -> Result<Vec<([u8; 4], &[u8])>> {
    let mut out = Vec::new();
    while !data.is_empty() {
        let size = u32_at(data, 0)?;
        let kind = data.get(4..8).ok_or_else(|| invalid("truncated MP4 box"))?.try_into().unwrap();
        let (size, header) = match size {
            0 => (data.len(), 8),
            1 => (usize::try_from(u64_at(data, 8)?).map_err(|_| invalid("oversized MP4 box"))?, 16),
            n => (n as usize, 8),
        };
        if size < header || size > data.len() {
            return Err(invalid("invalid MP4 box size"));
        }
        out.push((kind, &data[header..size]));
        data = &data[size..];
    }
    Ok(out)
}
fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Result<&'a [u8]> {
    boxes(data)?.into_iter().find(|(k, _)| k == kind).map(|(_, b)| b).ok_or_else(|| invalid(format!("missing {}", String::from_utf8_lossy(kind))))
}
fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 8);
    out.extend_from_slice(&u32::try_from(body.len() + 8).expect("bounded metadata box").to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out
}
fn table(kind: &[u8; 4], version: u8, entries: &[Vec<u8>]) -> Vec<u8> {
    let mut body = vec![version, 0, 0, 0];
    body.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    for entry in entries {
        body.extend_from_slice(entry);
    }
    atom(kind, &body)
}
fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}
// Upgrade time headers to version 1 so recordings may exceed 32-bit durations.
fn time_header(raw: &[u8], track: bool, duration: u64) -> Result<Vec<u8>> {
    let mut body = raw.to_vec();
    if body.first() == Some(&0) {
        let tail = if track { 24 } else { 20 };
        if body.len() < tail {
            return Err(invalid("truncated time header"));
        }
        body = [
            vec![1, raw[1], raw[2], raw[3]],
            (u32_at(raw, 4)? as u64).to_be_bytes().to_vec(),
            (u32_at(raw, 8)? as u64).to_be_bytes().to_vec(),
            raw[12..16].to_vec(),
            if track { raw[16..20].to_vec() } else { vec![] },
            duration.to_be_bytes().to_vec(),
            raw[tail..].to_vec(),
        ]
        .concat();
    } else if body.first() == Some(&1) {
        let at = if track { 28 } else { 24 };
        body.get_mut(at..at + 8).ok_or_else(|| invalid("truncated time header"))?.copy_from_slice(&duration.to_be_bytes());
    } else {
        return Err(invalid("unsupported time header version"));
    }
    Ok(body)
}

#[derive(Debug, Clone)]
pub struct TimelapseSummary {
    pub segments: usize,
    pub samples: usize,
    pub duration: std::time::Duration,
    pub width: f64,
    pub height: f64,
}
struct Mux {
    mvhd: Vec<u8>,
    tkhd: Vec<u8>,
    mdhd: Vec<u8>,
    hdlr: Vec<u8>,
    minf: Vec<u8>,
    movie_scale: u32,
    scale: u32,
    family: u8,
    descriptions: Vec<Vec<u8>>,
    samples: Vec<(u32, i32, bool, u32, u64)>,
    durations: Vec<u32>,
    dependencies: Vec<u8>,
    edits: Vec<Vec<u8>>,
    media_duration: u64,
    movie_duration: u64,
    width: f64,
    height: f64,
}
impl Mux {
    fn movie(&self) -> Result<Vec<u8>> {
        let mut stbl = table(b"stsd", 0, &self.descriptions);
        let mut times = Vec::<Vec<u8>>::new();
        let mut offsets = Vec::<Vec<u8>>::new();
        let mut sizes = vec![0; 8];
        sizes.extend_from_slice(&(self.samples.len() as u32).to_be_bytes());
        let mut sync = Vec::new();
        let mut chunks = Vec::new();
        let mut positions = Vec::new();
        for (i, &(size, cts, key, desc, pos)) in self.samples.iter().enumerate() {
            // One sample per chunk permits arbitrary description changes.
            chunks.push(words(&[(i + 1) as u32, 1, desc]));
            positions.push(pos.to_be_bytes().to_vec());
            sizes.extend_from_slice(&size.to_be_bytes());
            if key {
                sync.push(words(&[(i + 1) as u32]));
            }
            offsets.push(words(&[1, cts as u32]));
        }
        // Durations are stored separately in the stts entries below.
        times.extend(self.sample_durations());
        stbl.extend(table(b"stts", 0, &times));
        stbl.extend(table(b"ctts", 1, &offsets));
        stbl.extend(table(b"stsc", 0, &chunks));
        stbl.extend(atom(b"stsz", &sizes));
        stbl.extend(table(b"stss", 0, &sync));
        stbl.extend(table(b"co64", 0, &positions));
        stbl.extend(atom(b"sdtp", &[vec![0; 4], self.dependencies.clone()].concat()));
        let mut minf = Vec::new();
        for (kind, body) in boxes(&self.minf)? {
            if &kind != b"stbl" {
                minf.extend(atom(&kind, body));
            }
        }
        minf.extend(atom(b"stbl", &stbl));
        let mdia = [atom(b"mdhd", &time_header(&self.mdhd, false, self.media_duration)?), atom(b"hdlr", &self.hdlr), atom(b"minf", &minf)].concat();
        let trak = [atom(b"tkhd", &time_header(&self.tkhd, true, self.movie_duration)?), atom(b"edts", &table(b"elst", 1, &self.edits)), atom(b"mdia", &mdia)]
            .concat();
        Ok(atom(b"moov", &[atom(b"mvhd", &time_header(&self.mvhd, false, self.movie_duration)?), atom(b"trak", &trak)].concat()))
    }
    fn sample_durations(&self) -> Vec<Vec<u8>> {
        self.durations.iter().map(|&d| words(&[1, d])).collect()
    }
}

fn movie_bytes(file: &mut std::fs::File) -> Result<Vec<u8>> {
    file.rewind()?;
    let len = file.metadata()?.len();
    while file.stream_position()? < len {
        let start = file.stream_position()?;
        let mut header = [0; 8];
        file.read_exact(&mut header)?;
        let size = u32::from_be_bytes(header[..4].try_into().unwrap());
        let (size, header_len) = if size == 1 {
            let mut n = [0; 8];
            file.read_exact(&mut n)?;
            (u64::from_be_bytes(n), 16)
        } else if size == 0 {
            (len - start, 8)
        } else {
            (size as u64, 8)
        };
        if size < header_len || size > len - start {
            return Err(invalid("invalid top-level MP4 box"));
        }
        if &header[4..] == b"moov" {
            if size > 256 * 1024 * 1024 {
                return Err(invalid("movie metadata exceeds 256 MiB"));
            }
            let mut bytes = vec![0; (size - header_len) as usize];
            file.read_exact(&mut bytes)?;
            return Ok(bytes);
        }
        file.seek(SeekFrom::Start(start + size))?;
    }
    Err(invalid("missing moov"))
}
fn transform(tkhd: &[u8]) -> Result<&[u8]> {
    let at = match tkhd.first() {
        Some(0) => 40,
        Some(1) => 52,
        _ => return Err(invalid("invalid track header")),
    };
    tkhd.get(at..at + 44).ok_or_else(|| invalid("truncated track transform"))
}
fn append_edits(mux: &mut Mux, trak: &[u8], origin: i64) -> Result<()> {
    let elst = boxes(trak)?.into_iter().find(|(k, _)| k == b"edts").map(|(_, b)| child(b, b"elst")).transpose()?;
    if let Some(raw) = elst {
        let count = u32_at(raw, 4)? as usize;
        let version = *raw.first().ok_or_else(|| invalid("truncated edit list"))?;
        let size = match version {
            0 => 12,
            1 => 20,
            _ => return Err(invalid("unsupported edit list version")),
        };
        if raw.len() != 8 + count * size {
            return Err(invalid("invalid edit list size"));
        }
        for i in 0..count {
            let at = 8 + i * size;
            let (length, time, rate) = if version == 0 {
                (u32_at(raw, at)? as u64, u32_at(raw, at + 4)? as i32 as i64, &raw[at + 8..at + 12])
            } else {
                (u64_at(raw, at)?, u64_at(raw, at + 8)? as i64, &raw[at + 16..at + 20])
            };
            if time < -1 {
                return Err(invalid("invalid edit media time"));
            }
            let time = if time == -1 {
                -1
            } else {
                i64::try_from(mux.media_duration)
                    .ok()
                    .and_then(|base| time.checked_sub(origin).and_then(|time| time.checked_add(base)))
                    .ok_or_else(|| invalid("edit time overflow"))?
            };
            mux.edits.push([length.to_be_bytes().to_vec(), time.to_be_bytes().to_vec(), rate.to_vec()].concat());
            mux.movie_duration = mux.movie_duration.checked_add(length).ok_or_else(|| invalid("duration overflow"))?;
        }
        if count > 0 {
            return Ok(());
        }
    }
    let tkhd = child(trak, b"tkhd")?;
    let length = match tkhd.first() {
        Some(0) => u32_at(tkhd, 20)? as u64,
        Some(1) => u64_at(tkhd, 28)?,
        _ => return Err(invalid("invalid track header")),
    };
    mux.edits.push(
        [
            length.to_be_bytes().to_vec(),
            i64::try_from(mux.media_duration)
                .ok()
                .and_then(|base| base.checked_sub(origin))
                .ok_or_else(|| invalid("edit time overflow"))?
                .to_be_bytes()
                .to_vec(),
            words(&[0x10000]),
        ]
        .concat(),
    );
    mux.movie_duration = mux.movie_duration.checked_add(length).ok_or_else(|| invalid("duration overflow"))?;
    Ok(())
}
impl Document {
    /// Inspect recorded video without decoding pixels or changing the document.
    pub fn timelapse_summary(&self) -> Result<TimelapseSummary> {
        self.join_timelapse(None)
    }

    /// Export the entire original recording. Encoded samples are copied unchanged.
    /// The destination is published atomically only after every ZIP entry and MP4
    /// has been validated. `overwrite` controls replacement of existing files.
    pub fn export_timelapse(&self, path: impl AsRef<Path>, overwrite: bool) -> Result<TimelapseSummary> {
        let path = path.as_ref();
        // Also protects an original archive reached through a symlink/hard link.
        if path.is_file() && crate::is_procreate_file(path) {
            return Err(invalid("refusing to replace a Procreate source document"));
        }
        if !overwrite && path.exists() {
            return Err(invalid("output already exists; pass --force to overwrite"));
        }
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let mut output = tempfile::NamedTempFile::new_in(parent)?;
        let summary = self.join_timelapse(Some(output.as_file_mut()))?;
        output.as_file().sync_all()?;
        let persisted = if overwrite { output.persist(path) } else { output.persist_noclobber(path) };
        persisted.map_err(|e| Error::Io(e.error))?;
        Ok(summary)
    }

    fn join_timelapse(&self, mut output: Option<&mut std::fs::File>) -> Result<TimelapseSummary> {
        let mut archive = zip::ZipArchive::new(Cursor::new(self.zip_bytes()))?;
        let mut segments = Vec::new();
        for i in 0..archive.len() {
            let entry = archive.by_index_raw(i)?;
            let name = entry.name()?.into_owned();
            if name.starts_with("video/segments/") && name.ends_with(".mp4") {
                let number = name
                    .strip_prefix("video/segments/segment-")
                    .and_then(|s| s.strip_suffix(".mp4"))
                    .and_then(|s| s.parse::<u64>().ok())
                    .ok_or_else(|| invalid(format!("{name}: invalid segment number")))?;
                segments.push((number, i, name));
            }
        }
        segments.sort_by_key(|s| s.0);
        for pair in segments.windows(2) {
            if pair[0].0 == pair[1].0 {
                return Err(invalid(format!("{}: duplicate segment number", pair[1].2)));
            }
        }
        if segments.is_empty() {
            return Err(invalid("document has no recorded timelapse"));
        }
        if let Some(out) = output.as_deref_mut() {
            out.write_all(&atom(b"ftyp", b"isom\0\0\0\0isomiso2mp41"))?;
            out.write_all(&[0, 0, 0, 1, b'm', b'd', b'a', b't', 0, 0, 0, 0, 0, 0, 0, 0])?;
        }
        let mut mux: Option<Mux> = None;
        for (_, index, name) in &segments {
            let result = (|| -> Result<()> {
                // A temporary seekable file keeps only one sample in memory and
                // reading the ZIP entry to EOF verifies its CRC before parsing.
                let mut segment = tempfile::tempfile()?;
                std::io::copy(&mut archive.by_index(*index)?, &mut segment)?;
                let moov = movie_bytes(&mut segment)?;
                segment.rewind()?;
                let mut reader = Mp4Reader::open(segment).map_err(|e| invalid(e.to_string()))?;
                if reader.is_fragmented() {
                    return Err(invalid("fragmented recording is unsupported"));
                }
                if reader.tracks().len() != 1 || reader.tracks()[0].kind != TrackKind::Video {
                    return Err(invalid("expected one video track"));
                }
                let track = reader.tracks()[0].clone();
                let family = match track.codec {
                    Codec::H264 { .. } => 1,
                    Codec::H265 { .. } => 2,
                    _ => return Err(invalid("expected H.264 or HEVC")),
                };
                if track.timescale == 0 || reader.movie_timescale() == 0 || track.sample_count == 0 {
                    return Err(invalid("empty recording or invalid timescale"));
                }
                let trak = child(&moov, b"trak")?;
                let tkhd = child(trak, b"tkhd")?;
                let mdia = child(trak, b"mdia")?;
                let minf = child(mdia, b"minf")?;
                let stbl = child(minf, b"stbl")?;
                for (kind, _) in boxes(stbl)? {
                    if ![*b"stsd", *b"stts", *b"ctts", *b"stss", *b"sdtp", *b"stsc", *b"stsz", *b"stco", *b"co64"].contains(&kind) {
                        return Err(invalid(format!("unsupported sample table {}", String::from_utf8_lossy(&kind))));
                    }
                }
                let dependencies = boxes(stbl)?.into_iter().find(|(k, _)| k == b"sdtp").map(|(_, b)| b);
                if dependencies.is_some_and(|b| b.len() != track.sample_count as usize + 4) {
                    return Err(invalid("invalid sample dependency table"));
                }
                let mvhd = child(&moov, b"mvhd")?;
                let mdhd = child(mdia, b"mdhd")?;
                let hdlr = child(mdia, b"hdlr")?;
                let stsd = child(stbl, b"stsd")?;
                let entries = boxes(stsd.get(8..).ok_or_else(|| invalid("truncated stsd"))?)?;
                if entries.len() != u32_at(stsd, 4)? as usize {
                    return Err(invalid("sample description count mismatch"));
                }
                for (kind, body) in &entries {
                    if (family == 1 && kind != b"avc1" && kind != b"avc3") || (family == 2 && kind != b"hvc1" && kind != b"hev1") {
                        return Err(invalid("incompatible sample description codec"));
                    }
                    let children = body.get(78..).ok_or_else(|| invalid("truncated video description"))?;
                    child(children, if family == 1 { b"avcC" } else { b"hvcC" })?;
                }
                let m = mux.get_or_insert_with(|| Mux {
                    mvhd: mvhd.to_vec(),
                    tkhd: tkhd.to_vec(),
                    mdhd: mdhd.to_vec(),
                    hdlr: hdlr.to_vec(),
                    minf: minf.to_vec(),
                    movie_scale: reader.movie_timescale(),
                    scale: track.timescale,
                    family,
                    descriptions: vec![],
                    samples: vec![],
                    durations: vec![],
                    dependencies: vec![],
                    edits: vec![],
                    media_duration: 0,
                    movie_duration: 0,
                    width: track.width,
                    height: track.height,
                });
                if m.scale != track.timescale || m.movie_scale != reader.movie_timescale() || m.family != family || transform(&m.tkhd)? != transform(tkhd)? {
                    return Err(invalid("incompatible video timescale, codec, dimensions or transform"));
                }
                let mut mapping = Vec::new();
                for (kind, body) in entries {
                    let entry = atom(&kind, body);
                    let idx = if let Some(i) = m.descriptions.iter().position(|b| b == &entry) {
                        i
                    } else {
                        m.descriptions.push(entry);
                        m.descriptions.len() - 1
                    };
                    mapping.push((idx + 1) as u32);
                }
                if m.samples.len() + track.sample_count as usize > 500_000 {
                    return Err(invalid("recording exceeds 500,000 samples"));
                }
                if let Some(bytes) = dependencies {
                    m.dependencies.extend_from_slice(&bytes[4..]);
                } else {
                    m.dependencies.resize(m.dependencies.len() + track.sample_count as usize, 0);
                }
                // Each independently encoded segment may use a different
                // composition origin. Rebase CTS and edit media times together:
                // presentation times and reordering stay unchanged, while edits
                // cannot accidentally select frames in a neighboring segment.
                let origin = reader
                    .samples(track.id)
                    .map_err(|e| invalid(e.to_string()))?
                    .map(|s| s.pts)
                    .min()
                    .unwrap_or(0)
                    .min(track.edit_list.iter().filter_map(|e| e.media_time.and_then(|t| i64::try_from(t).ok())).min().unwrap_or(0));
                append_edits(m, trak, origin)?;
                let mut data = Vec::new();
                let mut duration = 0u64;
                for index in 0..track.sample_count {
                    let info = reader.sample_info(track.id, index).map_err(|e| invalid(e.to_string()))?;
                    if info.dts != duration || info.duration == 0 {
                        return Err(invalid("invalid decode timeline"));
                    }
                    let desc = *mapping.get(info.description_index.wrapping_sub(1) as usize).ok_or_else(|| invalid("invalid sample description index"))?;
                    let cts = i32::try_from(info.cts_offset.checked_sub(origin).ok_or_else(|| invalid("composition offset overflow"))?)
                        .map_err(|_| invalid("composition offset exceeds MP4 range"))?;
                    let pos = if let Some(out) = output.as_deref_mut() {
                        reader.read_sample_into(track.id, index, &mut data).map_err(|e| invalid(e.to_string()))?;
                        let pos = out.stream_position()?;
                        out.write_all(&data)?;
                        pos
                    } else {
                        0
                    };
                    m.samples.push((info.size, cts, info.is_sync, desc, pos));
                    m.durations.push(info.duration);
                    duration = duration.checked_add(info.duration as u64).ok_or_else(|| invalid("duration overflow"))?;
                }
                if duration != track.duration {
                    return Err(invalid("sample duration mismatch"));
                }
                m.media_duration = m.media_duration.checked_add(duration).ok_or_else(|| invalid("duration overflow"))?;
                Ok(())
            })();
            result.map_err(|e| invalid(format!("{name}: {e}")))?;
        }
        let m = mux.ok_or_else(|| invalid("no recording"))?;
        if let Some(out) = output {
            let end = out.stream_position()?;
            let ftyp_len = atom(b"ftyp", b"isom\0\0\0\0isomiso2mp41").len() as u64;
            out.seek(SeekFrom::Start(ftyp_len + 8))?;
            out.write_all(&(end - ftyp_len).to_be_bytes())?;
            out.seek(SeekFrom::Start(end))?;
            out.write_all(&m.movie()?)?;
        }
        Ok(TimelapseSummary {
            segments: segments.len(),
            samples: m.samples.len(),
            duration: std::time::Duration::new(
                m.movie_duration / m.movie_scale as u64,
                ((m.movie_duration % m.movie_scale as u64) * 1_000_000_000 / m.movie_scale as u64) as u32,
            ),
            width: m.width,
            height: m.height,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{DocSpec, build, timelapse_segment as video};
    use mp4_track::Edit;

    fn document(entries: &[(&str, Vec<u8>)]) -> Document {
        let mut writer = zip::ZipWriter::new_append(Cursor::new(build(&DocSpec::new(16, 16, 16)))).unwrap();
        for (name, bytes) in entries {
            writer.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            writer.write_all(bytes).unwrap();
        }
        Document::from_bytes(writer.finish().unwrap().into_inner()).unwrap()
    }
    fn rewrite_boxes(data: &[u8], kind: &[u8; 4], change: &impl Fn(&mut Vec<u8>)) -> Vec<u8> {
        boxes(data)
            .unwrap()
            .into_iter()
            .flat_map(|(code, body)| {
                let mut body = body.to_vec();
                if [*b"moov", *b"trak", *b"edts", *b"mdia", *b"minf", *b"stbl"].contains(&code) {
                    body = rewrite_boxes(&body, kind, change);
                }
                if &code == kind {
                    change(&mut body);
                }
                atom(&code, &body)
            })
            .collect()
    }
    #[test]
    fn recording_transform_survives_canvas_edits_and_mismatch_is_named() {
        let input = rewrite_boxes(&video(false, vec![]), b"tkhd", &|body| {
            body[40..76].copy_from_slice(&words(&[0, 0x10000, 0, 0xffff0000, 0, 0, 0x100000, 0, 0x40000000]));
        });
        let mut doc = document(&[("video/segments/segment-1.mp4", input.clone())]);
        doc.meta.width = 123;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.mp4");
        doc.export_timelapse(&path, false).unwrap();
        let out = std::fs::read(path).unwrap();
        let original = child(child(&input, b"moov").unwrap(), b"trak").unwrap();
        let joined = child(child(&out, b"moov").unwrap(), b"trak").unwrap();
        assert_eq!(transform(child(original, b"tkhd").unwrap()).unwrap(), transform(child(joined, b"tkhd").unwrap()).unwrap());
        let bad = document(&[("video/segments/segment-1.mp4", input), ("video/segments/segment-2.mp4", video(false, vec![]))]);
        assert!(bad.timelapse_summary().unwrap_err().to_string().contains("segment-2.mp4: incompatible"));
    }
    #[test]
    fn decoder_configuration_changes_and_color_boxes_are_preserved() {
        let first = video(false, vec![]);
        let second = rewrite_boxes(&first, b"stsd", &|body| {
            let entries = boxes(&body[8..]).unwrap();
            let mut entry = entries[0].1.to_vec();
            entry[78 + 8 + 3] = 31;
            entry.extend(atom(b"colr", b"nclx\0\x01\0\x01\0\x01\0"));
            *body = [body[..8].to_vec(), atom(&entries[0].0, &entry)].concat();
        });
        let doc = document(&[("video/segments/segment-10.mp4", second.clone()), ("video/segments/segment-2.mp4", first.clone())]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.mp4");
        doc.export_timelapse(&path, false).unwrap();
        let mut output = std::fs::File::open(&path).unwrap();
        let moov = movie_bytes(&mut output).unwrap();
        let stbl = child(child(child(child(&moov, b"trak").unwrap(), b"mdia").unwrap(), b"minf").unwrap(), b"stbl").unwrap();
        assert_eq!(u32_at(child(stbl, b"stsd").unwrap(), 4).unwrap(), 2);
        let descriptions = boxes(&child(stbl, b"stsd").unwrap()[8..]).unwrap();
        assert_eq!(descriptions[1].1.last(), Some(&0));
        assert!(child(&descriptions[1].1[78..], b"colr").is_ok());
        let reader = Mp4Reader::open(output).unwrap();
        let id = reader.tracks()[0].id;
        assert_eq!(reader.sample_info(id, 0).unwrap().description_index, 1);
        assert_eq!(reader.sample_info(id, 2).unwrap().description_index, 2);
    }
    #[test]
    fn lossless_numeric_join_preserves_signed_timing_and_keyframes() {
        for hevc in [false, true] {
            let input = video(hevc, vec![]);
            let doc = document(&[("video/segments/segment-10.mp4", input.clone()), ("video/segments/segment-2.mp4", input.clone())]);
            let dir = tempfile::tempdir().unwrap();
            let out = dir.path().join("out.mp4");
            let summary = doc.export_timelapse(&out, false).unwrap();
            assert_eq!((summary.segments, summary.samples, summary.duration.as_millis()), (2, 4, 400));
            let mut reader = Mp4Reader::open(std::fs::File::open(out).unwrap()).unwrap();
            let id = reader.tracks()[0].id;
            for index in 0..4 {
                let sample = reader.read_sample(id, index).unwrap();
                assert_eq!(sample.info.dts, index as u64 * 100);
                assert_eq!(sample.info.cts_offset, if index % 2 == 0 { 20 } else { -10 });
                assert_eq!(sample.info.is_sync, index % 2 == 0);
                assert_eq!(sample.data, if index % 2 == 0 { vec![0, 0, 0, 2, 0x65, 1] } else { vec![0, 0, 0, 2, 0x41, 2] });
            }
        }
    }
    #[test]
    fn differing_composition_origins_are_rebased_with_edit_lists() {
        let first = video(false, vec![Edit { segment_duration: 200, media_time: Some(20), media_rate: 1.0 }]);
        let second = rewrite_boxes(&first, b"ctts", &|body| {
            for at in (12..body.len()).step_by(8) {
                let value = u32_at(body, at).unwrap() as i32;
                body[at..at + 4].copy_from_slice(&(value + 40).to_be_bytes());
            }
        });
        let second = rewrite_boxes(&second, b"elst", &|body| {
            let at = if body[0] == 1 { 16 } else { 12 };
            if body[0] == 1 {
                body[at..at + 8].copy_from_slice(&60u64.to_be_bytes());
            } else {
                body[at..at + 4].copy_from_slice(&60u32.to_be_bytes());
            }
        });
        let doc = document(&[("video/segments/segment-1.mp4", first), ("video/segments/segment-2.mp4", second)]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.mp4");
        doc.export_timelapse(&path, false).unwrap();
        let reader = Mp4Reader::open(std::fs::File::open(path).unwrap()).unwrap();
        let track = &reader.tracks()[0];
        for index in 0..4 {
            assert_eq!(reader.sample_info(track.id, index).unwrap().cts_offset, if index % 2 == 0 { 0 } else { -30 });
        }
        assert_eq!(track.edit_list[0].media_time, Some(0));
        assert_eq!(track.edit_list[1].media_time, Some(200));
    }
    #[test]
    fn edits_are_rebased_without_changing_rate_or_empty_edits() {
        let input = video(
            false,
            vec![Edit { segment_duration: 50, media_time: None, media_rate: 1.0 }, Edit { segment_duration: 150, media_time: Some(20), media_rate: 1.0 }],
        );
        let doc = document(&[("video/segments/segment-1.mp4", input.clone()), ("video/segments/segment-3.mp4", input)]);
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.mp4");
        doc.export_timelapse(&out, false).unwrap();
        let reader = Mp4Reader::open(std::fs::File::open(out).unwrap()).unwrap();
        let edits = &reader.tracks()[0].edit_list;
        assert_eq!(edits.len(), 4);
        assert_eq!(edits[0].media_time, None);
        assert_eq!(edits[1].media_time, Some(0));
        assert_eq!(edits[2].media_time, None);
        assert_eq!(edits[3].media_time, Some(200));
        assert_eq!(reader.movie_duration(), 400);
    }
    #[test]
    fn failures_preserve_destination_and_clean_temporary_files() {
        let good = video(false, vec![]);
        let doc = document(&[("video/segments/segment-1.mp4", good), ("video/segments/segment-2.mp4", b"broken".to_vec())]);
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.mp4");
        std::fs::write(&out, b"existing").unwrap();
        assert!(doc.export_timelapse(&out, false).unwrap_err().to_string().contains("already exists"));
        assert!(doc.export_timelapse(&out, true).unwrap_err().to_string().contains("segment-2.mp4"));
        assert_eq!(std::fs::read(out).unwrap(), b"existing");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
    #[test]
    fn zip_integrity_is_checked_before_publishing() {
        let doc = document(&[("video/segments/segment-1.mp4", video(false, vec![]))]);
        let mut bytes = doc.zip_bytes().to_vec();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
        let entry = zip.by_name("video/segments/segment-1.mp4").unwrap();
        let offset = entry.data_start().unwrap() as usize;
        drop(entry);
        drop(zip);
        bytes[offset + 5] ^= 0xff;
        let doc = Document::from_bytes(bytes).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.mp4");
        assert!(doc.export_timelapse(&out, false).unwrap_err().to_string().contains("segment-1.mp4"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
    #[test]
    fn absent_and_duplicate_segments_are_lazy_errors() {
        let doc = document(&[]);
        assert_eq!(doc.video_segments(), 0);
        assert!(doc.timelapse_summary().unwrap_err().to_string().contains("no recorded"));
        let doc = document(&[("video/segments/segment-1.mp4", video(false, vec![])), ("video/segments/segment-01.mp4", video(false, vec![]))]);
        assert_eq!(doc.video_segments(), 2);
        assert!(doc.timelapse_summary().unwrap_err().to_string().contains("duplicate"));
    }
    #[test]
    fn incompatible_codec_is_named_and_source_is_protected() {
        let doc = document(&[("video/segments/segment-1.mp4", video(false, vec![])), ("video/segments/segment-2.mp4", video(true, vec![]))]);
        assert!(doc.timelapse_summary().unwrap_err().to_string().contains("segment-2.mp4: incompatible"));
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.procreate");
        let bytes = build(&DocSpec::new(16, 16, 16));
        std::fs::write(&source, &bytes).unwrap();
        assert!(doc.export_timelapse(&source, true).is_err());
        assert_eq!(std::fs::read(source).unwrap(), bytes);
    }
}
