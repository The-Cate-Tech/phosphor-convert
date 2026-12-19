// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! The Phosphor bus (DECISIONS D13): JSON lines over
//! `$XDG_RUNTIME_DIR/phosphor-convert.sock`, mode 0600, off by default.
//!
//! Phosphor (or any local model runner) may look and propose. It can never
//! start a job: a proposal appears in the queue with Start and Dismiss
//! buttons, and only a person presses them.
//!
//! Request:  {"id": 1, "tool": "probe", "args": {"path": "/home/me/a.mov"}}
//! Reply:    {"id": 1, "ok": true, "result": {...}}  or  {"id": 1, "ok": false, "error": "..."}

use crate::goals::{Goal, Options};
use crate::media::{self, FileInfo};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

pub fn socket_path() -> Option<PathBuf> {
    // Never fall back to /tmp: XDG_RUNTIME_DIR is private to the user.
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("phosphor-convert.sock"))
}

/// A job proposed over the bus, waiting for a person.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub path: PathBuf,
    pub goal: Goal,
    pub options: Options,
    pub reason: Option<String>,
}

pub trait Handler: Send + Sync + 'static {
    fn inspect(&self, path: &Path) -> FileInfo;
    fn propose(&self, p: Proposal) -> Result<u64, String>;
    fn queue_status(&self) -> Value;
}

/// Where Phosphor may point: the user's home and removable/mounted drives,
/// checked after resolving symlinks (same idea as Fi's fence).
pub fn fence_check(path: &Path) -> Result<PathBuf, String> {
    let real = std::fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let meta = std::fs::metadata(&real).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("not a regular file".into());
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let allowed = home.iter().any(|h| real.starts_with(h))
        || ["/run/media", "/media", "/mnt"].iter().any(|r| real.starts_with(r));
    if !allowed {
        return Err("outside the fence (only your home folder and mounted drives)".into());
    }
    if real.components().any(|c| c.as_os_str().to_string_lossy().starts_with(".phosphor-convert-")) {
        return Err("that's one of Convert's own work folders".into());
    }
    Ok(real)
}

pub fn presets_json() -> Value {
    Value::Array(
        Goal::ALL
            .iter()
            .map(|g| {
                json!({
                    "goal": g.id(),
                    "title": g.title(),
                    "description": g.subtitle(),
                    "accepts": g.accepts().iter().map(|k| k.label()).collect::<Vec<_>>(),
                    "output": g.format_note(),
                    "default_options": Options::defaults_for(*g),
                })
            })
            .collect(),
    )
}

pub fn handle_request(h: &dyn Handler, req: &Value) -> Value {
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let args = req.get("args").cloned().unwrap_or(json!({}));
    let res: Result<Value, String> = match req.get("tool").and_then(Value::as_str) {
        Some("presets") => Ok(presets_json()),
        Some("probe") => (|| {
            let path = args["path"].as_str().ok_or("args.path is required")?;
            let real = fence_check(Path::new(path))?;
            let info = h.inspect(&real);
            let goals: Vec<&str> = Goal::ALL.iter().filter(|g| g.accepts_kind(info.kind)).map(|g| g.id()).collect();
            Ok(json!({ "file": info, "summary": info.summary(), "goals": goals }))
        })(),
        Some("propose_job") => (|| {
            let path = args["path"].as_str().ok_or("args.path is required")?;
            let goal = args["goal"].as_str().and_then(Goal::from_id).ok_or("args.goal must be one of the preset ids")?;
            let real = fence_check(Path::new(path))?;
            let kind = media::kind_of(&real);
            if !goal.accepts_kind(kind) {
                return Err(format!("goal {} doesn't take {} files", goal.id(), kind.label()));
            }
            let mut o = Options::defaults_for(goal);
            if let Some(v) = args["options"]["target_mb"].as_u64() {
                o.target_mb = (v as u32).clamp(1, 4000);
            }
            if let Some(v) = args["options"]["max_edge"].as_u64() {
                o.max_edge = (v as u32).clamp(64, 16384);
            }
            if let Some(v) = args["options"]["clip_start"].as_f64() {
                o.clip_start = v.max(0.0);
            }
            if let Some(v) = args["options"]["clip_len"].as_f64() {
                o.clip_len = v.clamp(0.5, 600.0);
            }
            if let Some(v) = args["options"]["strip"].as_bool() {
                o.strip = v;
            }
            let reason = args["reason"].as_str().map(|s| s.chars().take(300).collect());
            let job = h.propose(Proposal { path: real, goal, options: o, reason })?;
            Ok(json!({ "job": job, "state": "proposed", "note": "Waiting for the user to press Start in Phosphor Convert." }))
        })(),
        Some("queue_status") => Ok(h.queue_status()),
        Some(other) => Err(format!("unknown tool {other:?}")),
        None => Err("missing \"tool\"".into()),
    };
    match res {
        Ok(v) => json!({ "id": id, "ok": true, "result": v }),
        Err(e) => json!({ "id": id, "ok": false, "error": e }),
    }
}

/// OpenAI-style function definitions (`--tool-schema`).
pub fn tool_schema() -> Value {
    let goal_ids: Vec<&str> = Goal::ALL.iter().map(|g| g.id()).collect();
    json!([
        { "type": "function", "function": {
            "name": "presets",
            "description": "List Phosphor Convert's goals (what it can make), what each accepts, and its options.",
            "parameters": { "type": "object", "properties": {} } } },
        { "type": "function", "function": {
            "name": "probe",
            "description": "Describe a file: its kind, length, size, and which goals can take it.",
            "parameters": { "type": "object", "required": ["path"],
                "properties": { "path": { "type": "string", "description": "Absolute path in the user's home or a mounted drive" } } } } },
        { "type": "function", "function": {
            "name": "propose_job",
            "description": "Propose a conversion. It is NOT started: the user sees it in the queue and presses Start or Dismiss. The output is always saved next to the original, never over it.",
            "parameters": { "type": "object", "required": ["path", "goal"],
                "properties": {
                    "path": { "type": "string" },
                    "goal": { "type": "string", "enum": goal_ids },
                    "options": { "type": "object", "properties": {
                        "target_mb": { "type": "integer", "description": "goal small: size limit in MB (1 MB = 1,000,000 bytes)" },
                        "max_edge": { "type": "integer", "description": "goal web: longest edge in pixels" },
                        "clip_start": { "type": "number", "description": "goal clip: start, seconds" },
                        "clip_len": { "type": "number", "description": "goal clip: length, seconds" },
                        "strip": { "type": "boolean", "description": "remove location, camera and other hidden data" } } },
                    "reason": { "type": "string", "description": "One line shown to the user, e.g. what they asked for" } } } } },
        { "type": "function", "function": {
            "name": "queue_status",
            "description": "List jobs in the queue with their state and progress.",
            "parameters": { "type": "object", "properties": {} } } }
    ])
}

/// Listens until the process exits. Returns an error if the socket can't be made.
pub fn serve(handler: std::sync::Arc<dyn Handler>) -> Result<PathBuf, String> {
    let path = socket_path().ok_or("XDG_RUNTIME_DIR is not set; the bus stays off")?;
    if path.exists() {
        if UnixStream::connect(&path).is_ok() {
            return Err("another Phosphor Convert already has the bus".into());
        }
        let _ = std::fs::remove_file(&path);
    }
    let listener = UnixListener::bind(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    }
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let h = handler.clone();
            std::thread::spawn(move || serve_conn(conn, h));
        }
    });
    Ok(path)
}

fn serve_conn(conn: UnixStream, h: std::sync::Arc<dyn Handler>) {
    let Ok(mut w) = conn.try_clone() else { return };
    for line in BufReader::new(conn).lines().map_while(Result::ok) {
        if line.trim().is_empty() {
            continue;
        }
        if line.len() > 64 * 1024 {
            let _ = writeln!(w, "{}", json!({"id": null, "ok": false, "error": "request too large"}));
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(req) => handle_request(h.as_ref(), &req),
            Err(e) => json!({ "id": null, "ok": false, "error": format!("bad JSON: {e}") }),
        };
        if writeln!(w, "{reply}").is_err() {
            return;
        }
    }
}

pub fn stop() {
    if let Some(p) = socket_path() {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        proposed: Mutex<Vec<Proposal>>,
    }
    impl Handler for Fake {
        fn inspect(&self, path: &Path) -> FileInfo {
            FileInfo { path: path.to_string_lossy().into(), kind: media::kind_of(path), size_bytes: 1, probe: None }
        }
        fn propose(&self, p: Proposal) -> Result<u64, String> {
            self.proposed.lock().unwrap().push(p);
            Ok(7)
        }
        fn queue_status(&self) -> Value {
            json!([])
        }
    }

    fn home_file(name: &str) -> (tempfile::TempDir, PathBuf) {
        let home = std::env::var("HOME").unwrap();
        let d = tempfile::tempdir_in(home).unwrap();
        let f = d.path().join(name);
        std::fs::write(&f, b"x").unwrap();
        (d, f)
    }

    #[test]
    fn propose_never_starts_and_respects_kind() {
        let h = Fake { proposed: Mutex::new(vec![]) };
        let (_d, f) = home_file("clip.mov");
        let r = handle_request(&h, &json!({"id": 1, "tool": "propose_job", "args": {"path": f, "goal": "small", "options": {"target_mb": 25}}}));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["result"]["state"], "proposed");
        assert_eq!(h.proposed.lock().unwrap()[0].options.target_mb, 25);
        let r = handle_request(&h, &json!({"id": 2, "tool": "propose_job", "args": {"path": f, "goal": "docx"}}));
        assert_eq!(r["ok"], false);
    }

    #[test]
    fn fence_refuses_system_files() {
        let h = Fake { proposed: Mutex::new(vec![]) };
        let r = handle_request(&h, &json!({"id": 3, "tool": "probe", "args": {"path": "/etc/os-release"}}));
        assert_eq!(r["ok"], false);
        assert!(r["error"].as_str().unwrap().contains("fence"));
    }

    #[test]
    fn fence_resolves_symlinks() {
        let (d, _f) = home_file("x.txt");
        let link = d.path().join("sneaky.png");
        std::os::unix::fs::symlink("/etc/os-release", &link).unwrap();
        assert!(fence_check(&link).is_err());
    }

    #[test]
    fn schema_lists_four_tools() {
        let s = tool_schema();
        let names: Vec<_> = s.as_array().unwrap().iter().map(|t| t["function"]["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["presets", "probe", "propose_job", "queue_status"]);
    }

    #[test]
    fn unknown_tool() {
        let h = Fake { proposed: Mutex::new(vec![]) };
        let r = handle_request(&h, &json!({"id": 9, "tool": "start_job"}));
        assert_eq!(r["ok"], false);
        assert_eq!(r["id"], 9);
    }
}
