use std::path::{Path, PathBuf};

use assert_cmd::Command;
use procreate::testutil::{DocSpec, LayerSpec, NodeSpec, build, rect_layer};

fn fixture(dir: &Path) -> PathBuf {
    let mut spec = DocSpec::new(64, 48, 32);
    spec.layers = vec![NodeSpec::Layer(LayerSpec::new("Ink", rect_layer(64, 48, (4, 4, 20, 10), [255, 0, 0, 255])))];
    let path = dir.join("drawing.procreate");
    std::fs::write(&path, build(&spec)).unwrap();
    path
}

fn cmd() -> Command {
    Command::cargo_bin("procreate-toolbox").unwrap()
}

#[test]
fn convert_accepts_either_argument_order() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(dir.path());
    let forward = dir.path().join("forward.png");
    let reverse = dir.path().join("reverse.png");
    cmd().arg("convert").arg(&input).arg(&forward).assert().success();
    cmd().arg("convert").arg(&reverse).arg(&input).assert().success();
    assert_eq!(std::fs::read(&forward).unwrap(), std::fs::read(&reverse).unwrap());
}

#[test]
fn convert_infers_every_format() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(dir.path());
    for (name, magic) in [("out.png", &b"\x89PNG"[..]), ("out.jpg", &b"\xff\xd8"[..]), ("out.JPEG", &b"\xff\xd8"[..]), ("out.psd", &b"8BPS"[..])] {
        let out = dir.path().join(name);
        cmd().arg("convert").arg(&input).arg(&out).assert().success();
        assert!(std::fs::read(&out).unwrap().starts_with(magic), "{name}");
    }
}

#[test]
fn format_flag_overrides_extension() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(dir.path());
    let out = dir.path().join("image.bin");
    cmd().arg("convert").arg(&input).arg(&out).args(["--format", "psd"]).assert().success();
    assert!(std::fs::read(&out).unwrap().starts_with(b"8BPS"));
}

#[test]
fn input_without_extension_is_sniffed() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(dir.path());
    let renamed = dir.path().join("drawing-copy");
    std::fs::rename(&input, &renamed).unwrap();
    cmd().arg("convert").arg(dir.path().join("out.png")).arg(&renamed).assert().success();
}

#[test]
fn convert_errors() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(dir.path());
    let other = dir.path().join("other.procreate");
    std::fs::copy(&input, &other).unwrap();

    let stderr = |c: &mut Command| String::from_utf8(c.assert().failure().get_output().stderr.clone()).unwrap();
    assert!(stderr(cmd().arg("convert").arg(&input).arg(&other)).contains("both paths"));
    assert!(stderr(cmd().arg("convert").arg("a.png").arg("b.png")).contains("neither"));
    assert!(stderr(cmd().arg("convert").arg(&input).arg(dir.path().join("x.gif"))).contains("--format"));
    assert!(stderr(cmd().arg("convert").arg(dir.path().join("missing.procreate")).arg("x.png")).contains("does not exist"));
}

#[test]
fn convert_requires_force_to_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(dir.path());
    let out = dir.path().join("out.png");
    std::fs::write(&out, b"keep").unwrap();
    cmd().arg("convert").arg(&input).arg(&out).assert().failure();
    assert_eq!(std::fs::read(&out).unwrap(), b"keep");
    cmd().arg("convert").arg(&input).arg(&out).arg("--force").assert().success();
    assert!(std::fs::read(&out).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn info_prints_summary_and_json() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(dir.path());
    let out = cmd().arg("info").arg(&input).assert().success().get_output().stdout.clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("64 x 48 px"), "{text}");
    assert!(text.contains("[x] Ink"), "{text}");

    let out = cmd().arg("info").arg(&input).arg("--json").assert().success().get_output().stdout.clone();
    let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(json["width"], 64);
    assert_eq!(json["layers"][0]["name"], "Ink");
    assert_eq!(json["layers"][0]["bounds"], serde_json::json!({"x": 4, "y": 4, "width": 20, "height": 10}));
}

#[test]
fn no_arguments_prints_help() {
    let out = cmd().assert().success().get_output().stdout.clone();
    assert!(String::from_utf8(out).unwrap().contains("convert"));
}

#[test]
fn mp4_rejects_explicit_image_options() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(dir.path());
    for options in [vec!["--quality", "90"], vec!["--transparent"]] {
        let result = cmd().arg("convert").arg(&input).arg(dir.path().join("out.mp4")).args(options).assert().failure();
        assert!(String::from_utf8_lossy(&result.get_output().stderr).contains("not supported for MP4"));
    }
}

#[test]
fn mp4_reports_missing_recording_or_disabled_feature() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(dir.path());
    let result = cmd().arg("convert").arg(&input).arg(dir.path().join("out.mp4")).assert().failure();
    let message = String::from_utf8_lossy(&result.get_output().stderr);
    assert!(message.contains(if cfg!(feature = "timelapse") { "no recorded timelapse" } else { "requires the timelapse feature" }));
    assert!(!dir.path().join("out.mp4").exists());
}

#[cfg(feature = "timelapse")]
#[test]
fn mp4_accepts_both_orders_format_override_and_force() {
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(dir.path());
    let segment = procreate::testutil::timelapse_segment(false, vec![]);
    let bytes = procreate::testutil::with_entries(std::fs::read(&input).unwrap(), &[("video/segments/segment-1.mp4", &segment)]);
    std::fs::write(&input, bytes).unwrap();
    let forward = dir.path().join("out.mp4");
    let reverse = dir.path().join("out.bin");
    cmd().arg("convert").arg(&input).arg(&forward).assert().success();
    cmd().arg("convert").arg(&reverse).arg(&input).args(["--format", "mp4"]).assert().success();
    assert_eq!(std::fs::read(&forward).unwrap(), std::fs::read(&reverse).unwrap());
    cmd().arg("convert").arg(&input).arg(&forward).assert().failure();
    cmd().arg("convert").arg(&input).arg(&forward).arg("--force").assert().success();
}
