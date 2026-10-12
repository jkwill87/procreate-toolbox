#!/usr/bin/env python3
"""Optional independent real-file check. Requires ffprobe and FFmpeg, not at runtime.
Usage: python3 scripts/verify_timelapse.py target/debug/procreate-toolbox samples
"""
from fractions import Fraction
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile


def probe(path, packets=False, ignore_edits=True):
    args = ["ffprobe", "-v", "error"]
    if packets:
        if ignore_edits:
            args += ["-ignore_editlist", "1"]
        args += ["-show_packets", "-show_data_hash", "sha256"]
    args += ["-show_streams", "-show_format", "-of", "json", str(path)]
    return json.loads(subprocess.check_output(args))


def verify(binary, source, directory):
    out = directory / "joined.mp4"
    subprocess.run([str(binary), "convert", str(source), str(out), "--force"], check=True)
    expected = []
    duration = 0.0
    decode_time = Fraction(0)
    presented = []
    presentation_time = Fraction(0)
    with zipfile.ZipFile(source) as archive:
        names = sorted((n for n in archive.namelist() if n.startswith("video/segments/") and n.endswith(".mp4")),
                       key=lambda n: int(Path(n).stem.removeprefix("segment-")))
        for name in names:
            segment = directory / "segment.mp4"
            segment.write_bytes(archive.read(name))
            metadata = probe(segment)
            raw = probe(segment, True)
            time_base = Fraction(raw["streams"][0]["time_base"])
            # The muxer moves the segment's composition origin and edit times
            # together. Independent ffprobe presentation timestamps expose that
            # origin for the Procreate reference recordings.
            original = probe(segment, True, False)["packets"]
            origin = int(raw["packets"][0]["pts"]) - int(original[0]["pts"])
            dts_origin = int(raw["packets"][0]["dts"])
            for packet in original:
                if "D" not in packet["flags"]:
                    presented.append((packet["data_hash"], float(presentation_time + int(packet["pts"]) * time_base)))
            presentation_time += int(metadata["streams"][0]["duration_ts"]) * time_base
            duration = float(presentation_time)
            for packet in raw["packets"]:
                expected.append((packet["data_hash"], float(decode_time + (int(packet["dts"]) - dts_origin) * time_base),
                                 float((int(packet["pts"]) - int(packet["dts"]) + dts_origin - origin) * time_base), float(int(packet["duration"]) * time_base), packet["flags"]))
            decode_time += sum(int(p["duration"]) for p in raw["packets"]) * time_base
    actual = probe(out, True)["packets"]
    assert len(actual) == len(expected), (len(actual), len(expected))
    dts_shift = float(actual[0]["dts_time"])
    for i, (packet, (digest, dts, cts, length, flags)) in enumerate(zip(actual, expected)):
        assert packet["data_hash"] == digest, (source, i, "payload")
        assert math.isclose(float(packet["dts_time"]) - dts_shift, dts, abs_tol=0.00001), (source, i, "DTS")
        assert math.isclose(float(packet["pts_time"]) - float(packet["dts_time"]) + dts_shift, cts, abs_tol=0.00001), (source, i, "CTS")
        assert math.isclose(float(packet["duration_time"]), length, abs_tol=0.00001), (source, i, "duration")
        assert packet["flags"] == flags, (source, i, "keyframe")
    actual_presented = [p for p in probe(out, True, False)["packets"] if "D" not in p["flags"]]
    assert len(actual_presented) == len(presented), (source, "presented packet count", len(actual_presented), len(presented))
    for index, (packet, (digest, pts)) in enumerate(zip(actual_presented, presented)):
        assert packet["data_hash"] == digest, (source, index, "presented payload")
        assert math.isclose(float(packet["pts_time"]), pts, abs_tol=0.00001), (source, index, "presentation boundary")
    joined = probe(out)
    assert math.isclose(float(joined["format"]["duration"]), duration, abs_tol=0.001), (source, "presentation duration")
    subprocess.run(["ffmpeg", "-v", "error", "-xerror", "-i", str(out), "-fps_mode", "passthrough", "-f", "null", "-"], check=True)
    print(f"{source.name}: {len(names)} segments, {len(actual)} unchanged packets, {duration:.3f}s; boundaries and full decode passed", flush=True)


if __name__ == "__main__":
    binary, samples = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    names = sys.argv[3:] or ["Untitled_Artwork 1.procreate", "Image_2023-12-21_at_11.01_AM.procreate",
                            "Untitled_Artwork 3.procreate", "IMG_0260.procreate"]
    with tempfile.TemporaryDirectory(prefix="procreate-timelapse-") as temporary:
        for name in names:
            verify(binary, samples / name, Path(temporary))
