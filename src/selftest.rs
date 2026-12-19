// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! `phosphor-convert --selftest`: internal checks, then a real conversion
//! through every engine that is installed. Missing engines are skipped, not
//! failures: Convert works with whatever the user has.

use crate::engines::{host_command, EngineId, Engines, Distro};
use crate::goals::{Goal, Options};
use crate::media;
use crate::plan::{self, Ctx, Paper};
use crate::runner;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

pub fn run() -> i32 {
    let mut failures = 0;
    let mut ok = |name: &str, r: Result<String, String>| match r {
        Ok(msg) => println!("  ok    {name}{}", if msg.is_empty() { String::new() } else { format!(" — {msg}") }),
        Err(msg) => {
            println!("  FAIL  {name} — {msg}");
            failures += 1;
        }
    };
    println!("Phosphor Convert {} self-test", crate::VERSION);
    println!("Distro family: {}", Distro::detect().label());
    println!("\nInternal checks");
    ok("ten goals", if Goal::ALL.len() == 10 { Ok(String::new()) } else { Err("count".into()) });
    ok("tool schema", if crate::bus::tool_schema().as_array().map(|a| a.len()) == Some(4) { Ok(String::new()) } else { Err("schema".into()) });
    ok("jpeg-to-pdf writer", {
        let jpg = [0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0, 10, 0, 20, 3, 1, 0x11, 0, 0xFF, 0xD9];
        crate::pdfwrap::jpeg_to_pdf(&jpg, "letter").map(|p| format!("{} bytes", p.len()))
    });

    let engines = Engines::detect();
    println!("\nEngines");
    for id in EngineId::ALL {
        match engines.launcher_text(id) {
            Some(l) if engines.has(id) => println!("  found    {:<13} {l}", id.name()),
            _ => println!("  missing  {:<13} ({})", id.name(), id.purpose()),
        }
    }
    if engines.ffmpeg.is_some() {
        match engines.ffmpeg_caps.h264() {
            Some(e) => println!("  H.264 encoder that works: {e}"),
            None => println!("  H.264: none works (MP4 goals will show the codec notice)"),
        }
    }

    let dir = match tempdir() {
        Ok(d) => d,
        Err(e) => {
            println!("  FAIL  temp folder — {e}");
            return 1;
        }
    };
    println!("\nReal conversions (in {})", dir.display());
    let samples = make_samples(&dir, &engines);
    let cases: [(Goal, &str); 10] = [
        (Goal::Small, "video"),
        (Goal::Phone, "video"),
        (Goal::Clip, "video"),
        (Goal::Mp3, "video"),
        (Goal::Jpg, "png"),
        (Goal::Web, "png"),
        (Goal::Pdf, "png"),
        (Goal::HeicJpg, "heic"),
        (Goal::DocPdf, "rtf"),
        (Goal::Docx, "md"),
    ];
    for (goal, sample) in cases {
        let name = format!("{:<9} {}", goal.id(), goal.title());
        let Some(path) = samples.get(sample) else {
            println!("  skip  {name} — couldn't make a {sample} sample here (engine or encoder missing)");
            continue;
        };
        let info = media::inspect(path, &engines);
        let mut opts = Options::defaults_for(goal);
        opts.clip_len = 1.0;
        let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "phosphor-convert".into());
        let work = runner::work_dir_for(&dir, goal as u64);
        let ctx = Ctx { engines: &engines, out_dir: &dir, work_dir: &work, self_exe: &exe, paper: Paper::Letter };
        match plan::plan(goal, &info, &opts, &ctx) {
            Err(e @ (plan::PlanError::MissingEngine { .. } | plan::PlanError::NoH264 | plan::PlanError::NoAudioEncoder { .. })) => {
                println!("  skip  {name} — {e}");
            }
            Err(e) => ok(&name, Err(e.to_string())),
            Ok(pl) => {
                let done = Arc::new(Mutex::new(None));
                let d2 = done.clone();
                runner::run(&pl, Arc::new(AtomicBool::new(false)), move |ev| {
                    if let runner::Event::Done(r) = ev {
                        *d2.lock().unwrap() = Some(r);
                    }
                });
                let r = done.lock().unwrap().take().unwrap_or(Err("no result".into()));
                ok(&name, r.and_then(|out| check_output(&out)));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    println!();
    if failures == 0 {
        println!("Self-test passed.");
        0
    } else {
        println!("Self-test: {failures} failure(s).");
        1
    }
}

fn tempdir() -> std::io::Result<PathBuf> {
    let d = std::env::temp_dir().join(format!("phosphor-convert-selftest-{}", std::process::id()));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

fn quiet(program: &str, args: &[&str]) -> bool {
    host_command(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

fn make_samples(dir: &Path, e: &Engines) -> std::collections::HashMap<&'static str, PathBuf> {
    let mut m = std::collections::HashMap::new();
    let s = |p: &Path| p.to_string_lossy().into_owned();
    if let Some(ff) = &e.ffmpeg {
        let v = dir.join("sample video.mkv");
        // FFV1 + PCM are in every FFmpeg build, patents or not.
        if quiet(&ff.program, &["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=25:duration=2", "-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-c:v", "ffv1", "-c:a", "pcm_s16le", "-shortest", &s(&v)]) {
            m.insert("video", v);
        }
    }
    if let Some(mg) = &e.magick {
        let png = dir.join("sample image.png");
        if quiet(&mg.program, &["-size", "320x200", "gradient:#33ff8a-#111318", &s(&png)]) {
            m.insert("png", png.clone());
            if let Some(enc) = crate::engines::find_program("heif-enc") {
                let heic = dir.join("sample photo.heic");
                if quiet(&enc, &[&s(&png), "-o", &s(&heic)]) && heic.exists() {
                    m.insert("heic", heic);
                }
            }
        }
    }
    let md = dir.join("sample notes.md");
    if std::fs::write(&md, "# Phosphor Convert\n\nA **self-test** document.\n\n- one\n- two\n").is_ok() {
        m.insert("md", md);
    }
    let rtf = dir.join("sample letter.rtf");
    if std::fs::write(&rtf, "{\\rtf1\\ansi{\\fonttbl\\f0 Carlito;}\\f0\\fs24 Phosphor Convert self-test.\\par}").is_ok() {
        m.insert("rtf", rtf);
    }
    m
}

/// The output exists, is not empty, and starts the way its format should.
pub fn check_output(p: &Path) -> Result<String, String> {
    let data = std::fs::read(p).map_err(|e| e.to_string())?;
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let good = match ext.as_str() {
        "jpg" => data.starts_with(&[0xFF, 0xD8]),
        "png" => data.starts_with(b"\x89PNG"),
        "pdf" => data.starts_with(b"%PDF"),
        "docx" => data.starts_with(b"PK"),
        "mp4" | "m4a" => data.len() > 12 && &data[4..8] == b"ftyp",
        "mp3" => data.starts_with(b"ID3") || (data.len() > 1 && data[0] == 0xFF && data[1] & 0xE0 == 0xE0),
        _ => !data.is_empty(),
    };
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    if good {
        Ok(format!("{name}, {}", media::format_size(data.len() as u64)))
    } else {
        Err(format!("{name} is not a valid .{ext}"))
    }
}
