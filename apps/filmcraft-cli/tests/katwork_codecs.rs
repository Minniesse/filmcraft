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

fn run_commands(commands: impl IntoIterator<Item = Value>) -> Vec<Value> {
    let mut child = cli().args(["--keep-going", "run", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for command in commands {
        writeln!(stdin, "{command}").unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

#[test]
fn refused_replace_import_preserves_project_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let aac = fixture(dir.path(), "เสียง ที่ปฏิเสธ.m4a", &["-c:a", "aac"], true);
    let accepted = allowed_video(dir.path());
    let replies = run_commands([
        json!({"id":"file.newBin","params":{"name":"Unsaved Bin"}}),
        json!({"id":"project.inspect"}),
        json!({"id":"history.list"}),
        json!({"id":"file.import","params":{"paths":[aac],"replace":true}}),
        json!({"id":"file.import","params":{"paths":[accepted,aac],"replace":true}}),
        json!({"id":"project.inspect"}),
        json!({"id":"history.list"}),
        json!({"id":"edit.undo"}),
        json!({"id":"project.inspect"}),
        json!({"id":"file.newBin","params":{"name":"Replaced Bin"}}),
        json!({"id":"file.import","params":{"paths":[accepted],"replace":true}}),
        json!({"id":"project.inspect"}),
    ]);
    let [_, before, history, refused, mixed_refused, after, after_history, undone, empty, _, replaced, project] = replies.as_slice() else {
        panic!("unexpected replies: {replies:?}");
    };
    let before = &before["result"];
    assert_eq!(before["dirty"], true);
    assert_eq!(before["root"]["children"][0]["name"], "Unsaved Bin");
    assert_eq!(history["result"]["undo"], json!(["New Bin"]));
    for reply in [refused, mixed_refused] {
        assert_eq!(reply["ok"], false);
        let error = reply["error"].as_str().unwrap();
        assert!(error.contains(DISABLED) && error.contains("เสียง ที่ปฏิเสธ.m4a"), "{error}");
    }
    assert_eq!(&after["result"], before, "refused replacement changed the project");
    assert_eq!(after_history["result"], history["result"], "refused replacement changed undo history");
    assert_eq!(undone["result"]["undone"], "New Bin");
    assert_eq!(empty["result"]["root"]["children"], json!([]));
    assert_eq!(replaced["ok"], true, "{replaced}");
    let children = project["result"]["root"]["children"].as_array().unwrap();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0]["name"], "คลิป ทดสอบ.webm");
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
        fixture(work, "เสียง ADTS.aac", &["-c:a", "aac"], true),
        fixture(work, "เสียง Dolby.ac3", &["-c:a", "ac3"], true),
        fixture(work, "เสียง Dolby Plus.eac3", &["-c:a", "eac3"], true),
        fixture(work, "คลิป VP9+AAC.mp4", &["-c:v", "libvpx-vp9", "-c:a", "aac"], false),
        fixture(work, "คลิป ProRes.mov", &["-c:v", "prores", "-profile:v", "2", "-an"], false),
    ];
    let misnamed = work.join("คลิป เปลี่ยนนามสกุล.webm");
    std::fs::copy(&cases[0], &misnamed).unwrap();
    let accepted = allowed_video(work);
    let paths: Vec<_> = cases.iter().chain([&misnamed, &accepted]).collect();
    let results = run_commands(paths.iter().map(|path| json!({"id":"file.import","params":{"paths":[path]}})));
    assert_eq!(results.len(), paths.len());
    let mut missing_diagnostics = Vec::new();
    for (path, reply) in paths.iter().zip(&results).take(paths.len() - 1) {
        let name = path.file_name().unwrap().to_str().unwrap();
        let has_diagnostic = reply["error"].as_str().is_some_and(|error| error.contains(DISABLED) && error.contains(name));
        if reply["ok"] != false || !has_diagnostic {
            missing_diagnostics.push(format!("{name}: {reply}"));
        }
    }
    assert!(missing_diagnostics.is_empty(), "{}", missing_diagnostics.join("\n"));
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
    let rgba = frame.to_rgba8();
    assert!(rgba.chunks_exact(4).any(|pixel| pixel[..3] != rgba[..3]), "the VP9 fixture should have more than one colour");
    let opus = source.audio(0, 4800, 48_000).expect("decode Opus");
    assert!(opus.channels.iter().flatten().any(|sample| sample.abs() > 0.05));
    let alac = fixture(dir.path(), "เสียง ALAC.m4a", &["-c:a", "alac"], true);
    let source = filmcraft_codecs::open_bytes("เสียง ALAC.m4a", std::fs::read(alac).unwrap().into()).expect("open ALAC");
    let pcm = source.audio(0, 4800, 48_000).expect("decode ALAC");
    assert!(pcm.channels.iter().flatten().any(|sample| sample.abs() > 0.05));

    let project = dir.path().join("ทดสอบ.fcproj");
    let imported = good(cli().args(["--save-as", project.to_str().unwrap(), "exec", "file.import"]).arg(format!("paths={}", json!([video]))).output().unwrap());
    let imported: Value = serde_json::from_slice(&imported.stdout).unwrap();
    let item = imported["items"][0].as_u64().unwrap();
    good(
        cli()
            .args(["--project", project.to_str().unwrap(), "--save", "exec", "file.newSequenceFromClip"])
            .arg(format!("items={}", json!([item])))
            .output()
            .unwrap(),
    );

    let ffmpeg = filmcraft_testkit::oracle::ffmpeg().expect("FFmpeg is required to decode the exports");
    for format in ["wav", "flac"] {
        let out = dir.path().join(format!("เสียง ส่งออก.{format}"));
        good(
            cli()
                .args(["--project", project.to_str().unwrap(), "export", out.to_str().unwrap(), "--format", format, "--start", "0", "--end", "0.12"])
                .output()
                .unwrap(),
        );
        let decoded =
            good(Command::new(&ffmpeg).args(["-v", "error", "-i"]).arg(&out).args(["-ar", "48000", "-ac", "1", "-f", "s16le", "pipe:1"]).output().unwrap());
        let samples: Vec<_> = decoded.stdout.chunks_exact(2).map(|s| f64::from(i16::from_le_bytes([s[0], s[1]]))).collect();
        assert_eq!(samples.len(), 5760, "{format}: exported sample count");
        let tone_energy = |hz: f64| {
            let step = std::f64::consts::TAU * hz / 48_000.0;
            let (sin, cos) = samples.iter().enumerate().fold((0.0, 0.0), |(sin, cos), (i, sample)| {
                let (s, c) = (i as f64 * step).sin_cos();
                (sin + sample * s, cos + sample * c)
            });
            sin.hypot(cos)
        };
        let signal = tone_energy(440.0);
        assert!(signal > 500.0 * samples.len() as f64 && signal > 10.0 * tone_energy(880.0), "{format}: expected the 440 Hz fixture tone");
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

#[test]
fn a_vorbis_import_wins_over_raw_codec_signatures() {
    // The tone and prefixes reproduce the Craft Libraries reduced-reader regression fixtures.
    let tone = include_bytes!("fixtures/katwork-tone.ogg");
    let dir = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    for (name, prefix) in
        [("เสียง Vorbis Dolby.ogg", [0x0b, 0x77, 0, 0, 0, 0x40, 0x40, 0]), ("เสียง Vorbis ADTS.ogg", [0xff, 0xf1, 0x50, 0x80, 0x06, 0x1f, 0xfc, 0])]
    {
        let bytes = [&prefix[..], tone].concat();
        let file = dir.path().join(name);
        std::fs::write(&file, &bytes).unwrap();
        let replies = run_commands([json!({"id":"file.import","params":{"paths":[file]}})]);
        if !matches!(replies.as_slice(), [reply] if reply["ok"] == true && reply["result"]["items"].as_array().is_some_and(|items| items.len() == 1)) {
            failures.push(format!("{name}: import returned {replies:?}"));
        }
        match filmcraft_codecs::open_bytes(name, bytes.into()) {
            Ok(source) => {
                let pcm = source.audio(0, 4096, 48_000).expect("decode Vorbis");
                assert!(pcm.channels.iter().flatten().any(|sample| sample.abs() > 0.01));
            }
            Err(error) => failures.push(format!("{name}: byte import returned {error}")),
        }
        let malformed = filmcraft_codecs::open_bytes(name, prefix[..].into());
        if matches!(malformed, Err(ref error) if error.to_string().contains(DISABLED)) {
            failures.push(format!("{name}: an incomplete frame was called a disabled codec"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_default_export_uses_an_available_codec() {
    use filmcraft_export::{ExportSettings, Format};

    assert!(!Format::default().codec_disabled(), "the default format is disabled");
    assert_eq!(ExportSettings::default().format, Format::default());
}
