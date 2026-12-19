// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Phosphor Convert: drag a file in, pick what you want, done.

mod theme;
mod ui;

use phosphor_convert::engines::{install_command, Distro, EngineId, Engines};
use phosphor_convert::goals::{Goal, Options};
use phosphor_convert::plan::{self, Ctx, Paper};
use phosphor_convert::{bus, media, pdfwrap, runner, selftest, APP_ID, VERSION};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

fn usage() {
    println!(
        "Phosphor Convert {VERSION} — offline file converter

Usage:
  phosphor-convert [FILE…]              open the window (with files, if given)
  phosphor-convert --bus [FILE…]        open the window with the Phosphor bus on for this run
  phosphor-convert --run GOAL FILE…     convert without a window
        [--out DIR] [--target-mb N] [--max-edge PX]
        [--start SEC] [--length SEC] [--keep-metadata | --strip]
  phosphor-convert --dry-run GOAL FILE… print the commands, run nothing
  phosphor-convert --goals              list the goals
  phosphor-convert --check-engines      show which engines are installed
  phosphor-convert --selftest           internal checks + a real conversion per engine
  phosphor-convert --tool-schema        Phosphor bus tools as OpenAI-style functions
  phosphor-convert --jpeg-to-pdf IN OUT [--paper letter|a4]
  phosphor-convert --version

Goals: {}",
        Goal::ALL.iter().map(|g| g.id()).collect::<Vec<_>>().join(", ")
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);

    if has("--help") || has("-h") {
        usage();
        return ExitCode::SUCCESS;
    }
    if has("--version") || has("-V") {
        println!("phosphor-convert {VERSION}");
        return ExitCode::SUCCESS;
    }
    if let Some(i) = args.iter().position(|a| a == "--jpeg-to-pdf") {
        return match pdfwrap::run_cli(&args[i + 1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("phosphor-convert: {e}");
                ExitCode::FAILURE
            }
        };
    }
    if has("--selftest") {
        return ExitCode::from(selftest::run() as u8);
    }
    if has("--tool-schema") {
        println!("{}", serde_json::to_string_pretty(&bus::tool_schema()).unwrap());
        return ExitCode::SUCCESS;
    }
    if has("--goals") {
        for g in Goal::ALL {
            println!("{:<9} {} — {}", g.id(), g.title(), g.subtitle());
        }
        return ExitCode::SUCCESS;
    }
    if has("--check-engines") {
        let e = Engines::detect();
        let d = Distro::detect();
        for id in EngineId::ALL {
            match e.launcher_text(id).filter(|_| e.has(id)) {
                Some(l) => println!("found    {:<13} {l}", id.name()),
                None => println!("missing  {:<13} {}", id.name(), install_command(d, id)),
            }
        }
        if e.ffmpeg.is_some() {
            match e.ffmpeg_caps.h264() {
                Some(enc) => println!("H.264    {enc}"),
                None => println!("\n{}", phosphor_convert::engines::h264_notice(d)),
            }
        }
        return ExitCode::SUCCESS;
    }
    if let Some(i) = args.iter().position(|a| a == "--run" || a == "--dry-run") {
        return headless(&args, i, args[i] == "--dry-run");
    }

    prepare_gui_environment();
    let bus_flag = has("--bus");
    let files: Vec<PathBuf> = args.iter().filter(|a| !a.starts_with("--")).map(PathBuf::from).collect();
    ui::run(files, bus_flag)
}

fn flag_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn headless(args: &[String], i: usize, dry: bool) -> ExitCode {
    let Some(goal) = args.get(i + 1).and_then(|g| Goal::from_id(g)) else {
        eprintln!("phosphor-convert: give a goal: {}", Goal::ALL.iter().map(|g| g.id()).collect::<Vec<_>>().join(", "));
        return ExitCode::FAILURE;
    };
    let value_flags = ["--out", "--target-mb", "--max-edge", "--start", "--length", "--paper"];
    let mut files = Vec::new();
    let mut j = i + 2;
    while j < args.len() {
        let a = &args[j];
        if value_flags.contains(&a.as_str()) {
            j += 2;
            continue;
        }
        if !a.starts_with("--") {
            // Absolute paths: LibreOffice's profile URL and the work folder need them.
            files.push(std::path::absolute(a).unwrap_or_else(|_| PathBuf::from(a)));
        }
        j += 1;
    }
    if files.is_empty() {
        eprintln!("phosphor-convert: no files given");
        return ExitCode::FAILURE;
    }
    let mut o = Options::defaults_for(goal);
    let num = |n: &str| flag_value(args, n).and_then(|v| v.parse::<f64>().ok());
    if let Some(v) = num("--target-mb") {
        o.target_mb = v.max(1.0) as u32;
    }
    if let Some(v) = num("--max-edge") {
        o.max_edge = v.max(16.0) as u32;
    }
    if let Some(v) = num("--start") {
        o.clip_start = v.max(0.0);
    }
    if let Some(v) = num("--length") {
        o.clip_len = v.max(0.5);
    }
    if args.iter().any(|a| a == "--keep-metadata") {
        o.strip = false;
    }
    if args.iter().any(|a| a == "--strip") {
        o.strip = true;
    }
    let paper = match flag_value(args, "--paper").as_deref() {
        Some("a4") => Paper::A4,
        Some("letter") => Paper::Letter,
        _ => Paper::from_env(),
    };
    let engines = Engines::detect();
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "phosphor-convert".into());
    let out_dir_flag = flag_value(args, "--out").map(|d| std::path::absolute(&d).unwrap_or_else(|_| PathBuf::from(d)));
    if let Some(d) = &out_dir_flag {
        if let Err(e) = std::fs::create_dir_all(d) {
            eprintln!("{}: {e}", d.display());
            return ExitCode::FAILURE;
        }
    }
    let mut failed = 0;
    for (n, f) in files.iter().enumerate() {
        if !f.is_file() {
            eprintln!("{}: not a file", f.display());
            failed += 1;
            continue;
        }
        let info = media::inspect(f, &engines);
        let out_dir = out_dir_flag.clone().unwrap_or_else(|| f.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")));
        let work = runner::work_dir_for(&out_dir, n as u64);
        let ctx = Ctx { engines: &engines, out_dir: &out_dir, work_dir: &work, self_exe: &exe, paper };
        let pl = match plan::plan(goal, &info, &o, &ctx) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{}: {e}", f.display());
                failed += 1;
                continue;
            }
        };
        for note in &pl.notes {
            eprintln!("note: {note}");
        }
        if dry {
            println!("# {} → {}", f.display(), pl.output.display());
            println!("{}", pl.commands_text());
            continue;
        }
        eprintln!("{} → {}", f.display(), pl.output.display());
        let done = Arc::new(Mutex::new(None));
        let d2 = done.clone();
        runner::run(&pl, Arc::new(AtomicBool::new(false)), move |ev| match ev {
            runner::Event::Step { label, .. } => eprintln!("  {label}…"),
            runner::Event::Done(r) => *d2.lock().unwrap() = Some(r),
            _ => {}
        });
        let r = done.lock().unwrap().take();
        match r {
            Some(Ok(out)) => println!("{}", out.display()),
            Some(Err(e)) => {
                eprintln!("{}: {e}", f.display());
                failed += 1;
            }
            None => failed += 1,
        }
    }
    if failed == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// The AppImage's image-loader list (loaders.cache) names each loader by bare
/// file name, resolved against the build machine's folder. Write a copy with
/// absolute paths and point GTK at it, or every symbolic icon is missing.
/// (Found in Phosphor Mic, DECISIONS D-28 there.)
fn fix_pixbuf_loaders() {
    let Some(cache) = std::env::var_os("GDK_PIXBUF_MODULE_FILE").map(PathBuf::from) else { return };
    let Some(dir) = cache.parent().map(|d| d.join("loaders")) else { return };
    let Ok(text) = std::fs::read_to_string(&cache) else { return };
    let mut changed = false;
    let fixed: String = text
        .lines()
        .map(|line| {
            let t = line.trim();
            if let Some(name) = t
                .strip_prefix('"')
                .and_then(|r| r.strip_suffix('"'))
                .filter(|n| n.ends_with(".so") && !n.starts_with('/') && !n.contains('"'))
            {
                changed = true;
                format!("\"{}\"\n", dir.join(name).display())
            } else {
                format!("{line}\n")
            }
        })
        .collect();
    if !changed {
        return;
    }
    let out_dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let out = out_dir.join("phosphor-convert-loaders.cache");
    if std::fs::write(&out, fixed).is_ok() {
        std::env::set_var("GDK_PIXBUF_MODULE_FILE", &out);
    }
}

/// Fix-ups that must happen before GTK starts (same as Phosphor Mic's).
fn prepare_gui_environment() {
    if std::env::var_os("APPIMAGE").is_some() {
        // linuxdeploy's GTK hook sets GTK_THEME, which overrides libadwaita.
        std::env::remove_var("GTK_THEME");
        // The hook also forces GDK_BACKEND=x11. On a Wayland session that only
        // works through Xwayland, and fails where there is none. Prefer
        // Wayland, fall back to X11 (DECISIONS D25).
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            std::env::set_var("GDK_BACKEND", "wayland,x11");
        }
        fix_pixbuf_loaders();
    }
    // Window class = app ID, so the window, launcher and icon match.
    gtk::glib::set_prgname(Some(APP_ID));
}
