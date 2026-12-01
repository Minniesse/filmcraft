//! Fixtures use a synthesized gradient and sine. FFmpeg generates the test
//! files as a separate executable. It is not a dependency of either build.

#![cfg(not(feature = "patent-codecs"))]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use filmcraft_media::FrameRequest;
use filmcraft_time::Tick;
use serde_json::{Value, json};

const DISABLED: &str = "codec not available in this build";

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_filmcraft-cli"))
}

fn good(output: Output) -> Output {
    assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stderr), String::from_utf8_lossy(&output.stdout));
    output
}

fn fixture(dir: &Path, name: &str, formats: &[&str], audio_only: bool) -> PathBuf {
    let path = dir.join(name);
    let ffmpeg = filmcraft_testkit::oracle::ffmpeg().expect("FFmpeg is required for the codec fixtures");
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-filter_threads", "1", "-filter_complex_threads", "1", "-threads", "1"]);
    if !audio_only {
        cmd.args(["-f", "lavfi", "-i", "testsrc2=size=64x48:rate=25"]);
    }
    good(cmd.args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "0.12", "-threads", "1"]).args(formats).arg(&path).output().unwrap());
    path
}

fn allowed_video(dir: &Path) -> PathBuf {
    fixture(dir, "คลิป ทดสอบ.webm", &["-c:v", "libvpx-vp9", "-c:a", "libopus"], false)
}

#[test]
fn patent_codecs_are_refused_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path();
    let cases = [
        fixture(work, "คลิป AVC+ALAC.mp4", &["-c:v", "libx264", "-tag:v", "avc1", "-c:a", "alac"], false),
        fixture(work, "คลิป AVC3.mp4", &["-c:v", "libx264", "-tag:v", "avc3", "-an"], false),
        fixture(work, "คลิป HEVC.mp4", &["-c:v", "libx265", "-x265-params", "pools=1:frame-threads=1:log-level=error", "-tag:v", "hvc1", "-an"], false),
        fixture(work, "คลิป HEV1.mp4", &["-c:v", "libx265", "-x265-params", "pools=1:frame-threads=1:log-level=error", "-tag:v", "hev1", "-an"], false),
        fixture(work, "เสียง ทดสอบ.m4a", &["-c:a", "aac"], true),
        fixture(work, "คลิป VP9+AAC.mp4", &["-c:v", "libvpx-vp9", "-c:a", "aac"], false),
        fixture(work, "คลิป ProRes.mov", &["-c:v", "prores", "-profile:v", "2", "-an"], false),
    ];
    let misnamed = work.join("คลิป เปลี่ยนนามสกุล.webm");
    std::fs::copy(&cases[0], &misnamed).unwrap();
    let mut child = cli().args(["--keep-going", "run", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let accepted = allowed_video(work);
    let paths: Vec<_> = cases.iter().chain([&misnamed, &accepted]).collect();
    let mut stdin = child.stdin.take().unwrap();
    for path in &paths {
        writeln!(stdin, "{}", json!({"id":"file.import","params":{"paths":[path]}})).unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let results: Vec<Value> = text.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(results.len(), paths.len(), "{text}");
    for (path, reply) in paths.iter().zip(&results).take(paths.len() - 1) {
        assert_eq!(reply["ok"], false, "{path:?}: {reply}");
        let errors = reply["error"].as_str().expect("error message");
        assert!(errors.contains(DISABLED) && errors.contains(path.file_name().unwrap().to_str().unwrap()), "{reply}");
    }
    let accepted = results.last().unwrap();
    assert_eq!(accepted["result"]["items"].as_array().unwrap().len(), 1, "{accepted}");
    assert_eq!(accepted["result"]["errors"], json!([]));
}

#[test]
fn royalty_free_codecs_still_work() {
    let dir = tempfile::tempdir().unwrap();
    let video = allowed_video(dir.path());
    let source = filmcraft_codecs::open_bytes(video.file_name().unwrap().to_str().unwrap(), std::fs::read(&video).unwrap().into()).unwrap();
    let frame = source.video_frame(FrameRequest::full(Tick(0))).expect("decode VP9");
    assert_eq!((frame.width, frame.height), (64, 48));
    let opus = source.audio(0, 4800, 48_000).expect("decode Opus");
    assert!(opus.channels.iter().flatten().any(|sample| sample.abs() > 0.05));
    let alac = fixture(dir.path(), "เสียง ALAC.m4a", &["-c:a", "alac"], true);
    let source = filmcraft_codecs::open_bytes("เสียง ALAC.m4a", std::fs::read(alac).unwrap().into()).expect("open ALAC");
    let pcm = source.audio(0, 4800, 48_000).expect("decode ALAC");
    assert!(pcm.channels.iter().flatten().any(|sample| sample.abs() > 0.05));

    for (format, magic) in [("wav", &b"RIFF"[..]), ("flac", &b"fLaC"[..])] {
        let out = dir.path().join(format!("เสียง ส่งออก.{format}"));
        good(cli().args(["--demo", "export", out.to_str().unwrap(), "--format", format, "--start", "0", "--end", "0.1"]).output().unwrap());
        let bytes = std::fs::read(out).unwrap();
        assert!(bytes.starts_with(magic) && bytes.len() > 44);
    }
}

#[test]
fn export_formats_leave_out_patent_codecs() {
    let output = good(cli().args(["export", "--list-presets"]).output().unwrap());
    let presets: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!presets.is_empty());
    let blocked = ["h264", "hevc", "prores", "dnxhr", "apv", "mxf-op1a", "mxf-opatom", "aac"];
    for preset in presets {
        assert!(!blocked.contains(&preset["format"].as_str().unwrap()), "{preset}");
    }
    let dir = tempfile::tempdir().unwrap();
    for format in blocked.into_iter().chain(["h265", "hev1"]) {
        let out = dir.path().join("คลิป ส่งออก");
        let result = cli().args(["--demo", "export", out.to_str().unwrap(), "--format", format, "--start", "0", "--end", "0.1"]).output().unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains(DISABLED), "{format}: {}", String::from_utf8_lossy(&result.stderr));
        assert!(!out.exists());
    }
}
