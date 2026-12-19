// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Running a plan: one step after another, progress from FFmpeg, cancel at
//! any time, output moved into place only on success (D7).

use crate::engines::host_command;
use crate::plan::{Plan, Progress};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Step { index: usize, label: String },
    /// 0.0..=1.0, or None while a step without progress runs.
    Progress(Option<f64>),
    Done(Result<PathBuf, String>),
}

/// A private work folder next to the output: same filesystem, so the final
/// move is a rename, and Flatpak LibreOffice can reach it.
pub fn work_dir_for(out_dir: &Path, job: u64) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    out_dir.join(format!(".phosphor-convert-{}-{job}-{nanos:08x}", std::process::id()))
}

/// Parses one `-progress` line into seconds encoded so far.
pub fn parse_progress_line(line: &str) -> Option<f64> {
    let (k, v) = line.split_once('=')?;
    match k {
        // Older FFmpeg wrote microseconds under the `_ms` name too.
        "out_time_us" | "out_time_ms" => v.trim().parse::<i64>().ok().filter(|x| *x >= 0).map(|x| x as f64 / 1e6),
        _ => None,
    }
}

pub fn run(plan: &Plan, cancel: Arc<AtomicBool>, on_event: impl Fn(Event) + Send + Sync + 'static) {
    let on_event = Arc::new(on_event);
    let result = run_inner(plan, &cancel, on_event.clone());
    let _ = std::fs::remove_dir_all(&plan.work_dir);
    on_event(Event::Done(result));
}

fn run_inner(
    plan: &Plan,
    cancel: &Arc<AtomicBool>,
    on_event: Arc<impl Fn(Event) + Send + Sync + 'static>,
) -> Result<PathBuf, String> {
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&plan.work_dir)
            .map_err(|e| format!("Couldn't create a work folder in {}: {e}", plan.work_dir.parent().unwrap_or(Path::new("?")).display()))?;
    }
    let total: f64 = plan.steps.iter().map(|s| s.progress.weight()).sum::<f64>().max(1e-9);
    let mut done_weight = 0.0;

    for (index, step) in plan.steps.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".into());
        }
        on_event(Event::Step { index, label: step.label.clone() });
        let base = done_weight / total;
        let span = step.progress.weight() / total;
        match step.progress {
            Progress::Ffmpeg { .. } => on_event(Event::Progress(Some(base))),
            Progress::None { .. } => on_event(Event::Progress(None)),
        }

        // Convert's own steps (--jpeg-to-pdf) run here, not on the Flatpak host.
        let own = std::env::current_exe().map(|e| Path::new(&step.program) == e).unwrap_or(false);
        let mut cmd = if own { std::process::Command::new(&step.program) } else { host_command(&step.program) };
        // Own process group, so Cancel also stops helpers the engine starts
        // (LibreOffice's soffice.bin, the sh under flatpak-spawn).
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
        let mut child = cmd
            .args(&step.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Couldn't start {}: {e}", step.program))?;

        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let tail = Arc::new(Mutex::new(Vec::<String>::new()));
        let tail2 = tail.clone();
        let err_thread = std::thread::spawn(move || {
            let mut buf = String::new();
            let _ = BufReader::new(stderr).read_to_string(&mut buf);
            let mut t = tail2.lock().unwrap();
            for l in buf.lines().filter(|l| !l.trim().is_empty()) {
                t.push(l.to_string());
            }
            let n = t.len();
            if n > 30 {
                t.drain(..n - 30);
            }
        });
        let dur = plan.duration.filter(|d| *d > 0.0);
        let is_ff = matches!(step.progress, Progress::Ffmpeg { .. });
        let ev = on_event.clone();
        let out_thread = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if !is_ff {
                    continue;
                }
                if let (Some(secs), Some(d)) = (parse_progress_line(&line), dur) {
                    ev(Event::Progress(Some(base + span * (secs / d).clamp(0.0, 1.0))));
                }
            }
        });

        let status = loop {
            if cancel.load(Ordering::SeqCst) {
                kill_group(child.id());
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_thread.join();
                let _ = err_thread.join();
                return Err("Cancelled".into());
            }
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(e) => return Err(format!("Lost track of {}: {e}", step.program)),
            }
        };
        let _ = out_thread.join();
        let _ = err_thread.join();
        if !status.success() {
            let t = tail.lock().unwrap();
            let msg = if t.is_empty() { String::from("(no error text)") } else { t.join("\n") };
            return Err(format!("{} failed ({}):\n{msg}", step.label, status));
        }
        done_weight += step.progress.weight();
        on_event(Event::Progress(Some(done_weight / total)));
    }

    match std::fs::metadata(&plan.result) {
        Ok(m) if m.len() > 0 => {}
        _ => return Err("The engine finished but wrote no file. Check the command under Details.".into()),
    }
    // The planned name might have been taken while the job ran.
    let mut out = plan.output.clone();
    if out.exists() {
        let dir = out.parent().unwrap_or(Path::new(".")).to_path_buf();
        let stem = out.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let ext = out.extension().unwrap_or_default().to_string_lossy().into_owned();
        out = crate::plan::unique_output(&dir, &stem, "", &ext, &plan.input);
    }
    if std::fs::rename(&plan.result, &out).is_err() {
        std::fs::copy(&plan.result, &out).map_err(|e| format!("Couldn't save {}: {e}", out.display()))?;
    }
    Ok(out)
}

fn kill_group(pid: u32) {
    // SAFETY: plain kill(2) on the process group we created for this step.
    unsafe {
        libc::kill(-(pid as i32), libc::SIGTERM);
    }
    std::thread::sleep(Duration::from_millis(300));
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goals::Goal;
    use crate::plan::Step;

    #[test]
    fn progress_lines() {
        assert_eq!(parse_progress_line("out_time_us=2500000"), Some(2.5));
        assert_eq!(parse_progress_line("out_time_ms=1000000"), Some(1.0));
        assert_eq!(parse_progress_line("out_time_us=N/A"), None);
        assert_eq!(parse_progress_line("out_time_us=-9223372036854775807"), None);
        assert_eq!(parse_progress_line("frame=10"), None);
    }

    fn plan_with(steps: Vec<Step>, dir: &Path, result_name: &str) -> Plan {
        let work = work_dir_for(dir, 1);
        Plan {
            goal: Goal::Jpg,
            input: dir.join("in.txt"),
            result: work.join(result_name),
            output: dir.join("out.txt"),
            work_dir: work,
            steps,
            duration: None,
            notes: vec![],
        }
    }

    fn sh(script: &str) -> Step {
        Step { label: "test".into(), program: "sh".into(), args: vec!["-c".into(), script.into()], progress: Progress::None { weight: 1.0 } }
    }

    fn run_collect(plan: &Plan, cancel: Arc<AtomicBool>) -> Vec<Event> {
        let events = Arc::new(Mutex::new(Vec::new()));
        let e2 = events.clone();
        run(plan, cancel, move |e| e2.lock().unwrap().push(e));
        let v = events.lock().unwrap().clone();
        v
    }

    #[test]
    fn success_moves_result_and_cleans_up() {
        let d = tempfile::tempdir().unwrap();
        let mut pl = plan_with(vec![], d.path(), "r.txt");
        pl.steps = vec![sh(&format!("echo hi > '{}'", pl.result.display()))];
        let ev = run_collect(&pl, Arc::new(AtomicBool::new(false)));
        assert_eq!(ev.last().unwrap(), &Event::Done(Ok(d.path().join("out.txt"))));
        assert_eq!(std::fs::read_to_string(d.path().join("out.txt")).unwrap(), "hi\n");
        assert!(!pl.work_dir.exists());
    }

    #[test]
    fn existing_output_is_not_overwritten() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("out.txt"), "keep").unwrap();
        let mut pl = plan_with(vec![], d.path(), "r.txt");
        pl.steps = vec![sh(&format!("echo new > '{}'", pl.result.display()))];
        let ev = run_collect(&pl, Arc::new(AtomicBool::new(false)));
        assert_eq!(ev.last().unwrap(), &Event::Done(Ok(d.path().join("out (2).txt"))));
        assert_eq!(std::fs::read_to_string(d.path().join("out.txt")).unwrap(), "keep");
    }

    #[test]
    fn failure_reports_stderr_and_leaves_nothing() {
        let d = tempfile::tempdir().unwrap();
        let pl = plan_with(vec![sh("echo 'Invalid data found' >&2; exit 3")], d.path(), "r.txt");
        let ev = run_collect(&pl, Arc::new(AtomicBool::new(false)));
        let Event::Done(Err(msg)) = ev.last().unwrap() else { panic!() };
        assert!(msg.contains("Invalid data found"));
        assert!(!d.path().join("out.txt").exists());
        assert!(!pl.work_dir.exists());
    }

    #[test]
    fn empty_result_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        let pl = plan_with(vec![sh("true")], d.path(), "r.txt");
        let ev = run_collect(&pl, Arc::new(AtomicBool::new(false)));
        assert!(matches!(ev.last().unwrap(), Event::Done(Err(_))));
    }

    #[test]
    fn cancel_kills_the_step() {
        let d = tempfile::tempdir().unwrap();
        let pl = plan_with(vec![sh("sleep 30")], d.path(), "r.txt");
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            c2.store(true, Ordering::SeqCst);
        });
        let t = std::time::Instant::now();
        let ev = run_collect(&pl, cancel);
        assert!(t.elapsed() < Duration::from_secs(5));
        assert_eq!(ev.last().unwrap(), &Event::Done(Err("Cancelled".into())));
        assert!(!pl.work_dir.exists());
    }
}
