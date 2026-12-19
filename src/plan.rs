// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Turning (file, goal, options) into exact commands. Every number (bitrates,
//! sizes) is worked out here in code, never by a model (D6).
//!
//! All steps write into a private work folder next to the output. The last
//! step's file is moved to the final name only when everything succeeded, so
//! a failed or cancelled job never leaves a half-written file behind (D7).

use crate::engines::{EngineId, Engines, Launcher};
use crate::goals::{Goal, Options};
use crate::media::{FileInfo, Kind};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Progress {
    /// FFmpeg writes `out_time_us=` lines; `weight` is this step's share of the job.
    Ffmpeg { weight: f64 },
    /// No progress information; the bar pulses.
    None { weight: f64 },
}

impl Progress {
    pub fn weight(self) -> f64 {
        match self {
            Progress::Ffmpeg { weight } | Progress::None { weight } => weight,
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Step {
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
    pub progress: Progress,
}

impl Step {
    /// The step as it would be typed in a terminal.
    pub fn shell_line(&self) -> String {
        let mut s = shell_quote(&self.program);
        for a in &self.args {
            s.push(' ');
            s.push_str(&shell_quote(a));
        }
        s
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Plan {
    pub goal: Goal,
    pub input: PathBuf,
    pub work_dir: PathBuf,
    pub steps: Vec<Step>,
    /// File inside `work_dir` that becomes the output.
    pub result: PathBuf,
    pub output: PathBuf,
    /// Seconds of media being encoded, for FFmpeg progress.
    pub duration: Option<f64>,
    /// Plain notes for the user ("Using your NVIDIA GPU's H.264 encoder").
    pub notes: Vec<String>,
}

impl Plan {
    pub fn commands_text(&self) -> String {
        self.steps.iter().map(|s| s.shell_line()).collect::<Vec<_>>().join("\n")
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(tag = "error", rename_all = "snake_case")]
pub enum PlanError {
    WrongKind { kind: String },
    MissingEngine { engine: EngineId },
    NoH264,
    NoAudioEncoder { encoder: String },
    NoDuration,
    NoAudioStream,
    TooLongForSize { max_seconds: u32 },
    ClipOutOfRange,
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlanError::WrongKind { kind } => write!(f, "This goal doesn't take {kind} files."),
            PlanError::MissingEngine { engine } => {
                write!(f, "{} isn't installed. See Engines in the menu for the install command.", engine.name())
            }
            PlanError::NoH264 => write!(f, "Your FFmpeg has no working H.264 encoder. See Engines in the menu."),
            PlanError::NoAudioEncoder { encoder } => write!(f, "Your FFmpeg has no {encoder} encoder."),
            PlanError::NoDuration => write!(f, "Couldn't read how long this video is, so the size can't be worked out."),
            PlanError::NoAudioStream => write!(f, "This file has no audio to pull out."),
            PlanError::TooLongForSize { max_seconds } => write!(
                f,
                "Too long to fit that size at watchable quality. Pick a bigger size, or trim it to about {} first.",
                crate::media::format_duration(*max_seconds as f64)
            ),
            PlanError::ClipOutOfRange => write!(f, "The clip starts after the end of the video."),
        }
    }
}

// ---------------------------------------------------------------------------
// Naming

/// The suffix added to the original name, so a converted file is easy to spot
/// and never has the same name as its original.
pub fn suffix_for(goal: Goal) -> &'static str {
    match goal {
        Goal::Small => "-small",
        Goal::Phone => "-phone",
        Goal::Web => "-web",
        Goal::Clip => "-clip",
        _ => "",
    }
}

/// `dir/stem{suffix}.ext`, or `stem{suffix} (2).ext` and so on if taken.
/// Never returns `avoid` (the input) or an existing path (D7).
pub fn unique_output(dir: &Path, stem: &str, suffix: &str, ext: &str, avoid: &Path) -> PathBuf {
    for n in 1.. {
        let name = if n == 1 { format!("{stem}{suffix}.{ext}") } else { format!("{stem}{suffix} ({n}).{ext}") };
        let p = dir.join(name);
        if p != avoid && !p.exists() {
            return p;
        }
    }
    unreachable!()
}

fn stem_of(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "converted".into())
}

fn ext_lower(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn shell_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:,+@%".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

// ---------------------------------------------------------------------------
// Planning

pub struct Ctx<'a> {
    pub engines: &'a Engines,
    /// Where the finished file goes (next to the input, or a chosen folder).
    pub out_dir: &'a Path,
    /// Private work folder (created by the runner).
    pub work_dir: &'a Path,
    /// The path of Convert's own binary, for its built-in steps.
    pub self_exe: &'a str,
    /// "letter" or "a4", for photo PDFs.
    pub paper: Paper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Paper {
    Letter,
    A4,
}

impl Paper {
    /// Letter in the US, Canada, Mexico, Chile, Colombia, Venezuela and the
    /// Philippines; A4 elsewhere. Reads LC_PAPER, then LC_ALL, then LANG.
    pub fn from_env() -> Paper {
        let loc = ["LC_PAPER", "LC_ALL", "LANG"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .find(|v| !v.is_empty())
            .unwrap_or_default();
        Paper::from_locale(&loc)
    }

    pub fn from_locale(loc: &str) -> Paper {
        let region = loc.split(['.', '@']).next().unwrap_or("").split('_').nth(1).unwrap_or("");
        match region {
            "US" | "CA" | "MX" | "CL" | "CO" | "VE" | "PH" | "" => Paper::Letter,
            _ => Paper::A4,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Paper::Letter => "letter",
            Paper::A4 => "a4",
        }
    }
}

fn launcher(l: &Option<Launcher>, id: EngineId) -> Result<&Launcher, PlanError> {
    l.as_ref().ok_or(PlanError::MissingEngine { engine: id })
}

fn ffmpeg_base(l: &Launcher) -> (String, Vec<String>) {
    let mut a = l.prefix.clone();
    a.extend(
        ["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-progress", "pipe:1", "-nostats"]
            .map(String::from),
    );
    (l.program.clone(), a)
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn p(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Long-edge limit as a scale filter that never enlarges and keeps even sizes.
pub fn scale_filter(long_edge: u32) -> String {
    format!(
        "scale=w=min(iw\\,{e}):h=min(ih\\,{e}):force_original_aspect_ratio=decrease:force_divisible_by=2",
        e = long_edge
    )
}

fn meta_args(strip: bool) -> Vec<String> {
    if strip {
        s(&["-map_metadata", "-1", "-map_chapters", "-1"])
    } else {
        s(&["-map_metadata", "0"])
    }
}

/// Quality-mode H.264 arguments for whichever encoder works. `crf` is x264's scale.
fn h264_quality(enc: &str, crf: u32, long_edge: u32) -> Vec<String> {
    match enc {
        "libx264" => s(&["-c:v", "libx264", "-preset", "medium", "-crf", &crf.to_string(), "-profile:v", "high", "-pix_fmt", "yuv420p"]),
        "h264_nvenc" => s(&[
            "-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", &(crf + 2).to_string(), "-b:v", "0", "-profile:v", "high", "-pix_fmt", "yuv420p",
        ]),
        // OpenH264 has no quality mode; pick a bitrate from the frame size.
        _ => {
            let br = if long_edge >= 1920 { "6M" } else if long_edge >= 1280 { "3M" } else { "1500k" };
            s(&["-c:v", enc, "-b:v", br, "-pix_fmt", "yuv420p"])
        }
    }
}

fn h264_note(enc: &str) -> Option<String> {
    match enc {
        "h264_nvenc" => Some("Using your NVIDIA GPU's H.264 encoder (x264 isn't installed).".into()),
        "libopenh264" => Some("Using Cisco's OpenH264 encoder (x264 isn't installed); quality per MB is lower.".into()),
        _ => None,
    }
}

pub fn plan(goal: Goal, file: &FileInfo, opts: &Options, ctx: &Ctx) -> Result<Plan, PlanError> {
    if !goal.accepts_kind(file.kind) {
        return Err(PlanError::WrongKind { kind: file.kind.label().to_lowercase() });
    }
    let input = PathBuf::from(&file.path);
    let stem = stem_of(&input);
    let w = ctx.work_dir;
    let mut notes = Vec::new();
    let mut steps = Vec::new();
    let e = ctx.engines;
    let mut duration = file.probe.as_ref().and_then(|p| p.duration);

    let out_ext: String;
    let result: PathBuf;

    match goal {
        Goal::Small => {
            let ff = launcher(&e.ffmpeg, EngineId::Ffmpeg)?;
            let enc = e.ffmpeg_caps.h264().ok_or(PlanError::NoH264)?.to_string();
            let aac = e.ffmpeg_caps.aac().ok_or(PlanError::NoAudioEncoder { encoder: "AAC".into() })?;
            let dur = duration.ok_or(PlanError::NoDuration)?;
            let has_audio = file.probe.as_ref().map(|p| p.has_audio).unwrap_or(true);
            let audio_bps: u64 = if has_audio { 96_000 } else { 0 };
            let budget_bits = opts.target_mb as f64 * 1_000_000.0 * 8.0 * 0.94;
            let video_bps = (budget_bits / dur) as i64 - audio_bps as i64;
            const MIN_VIDEO_BPS: i64 = 120_000;
            if video_bps < MIN_VIDEO_BPS {
                let max = budget_bits / (MIN_VIDEO_BPS as f64 + audio_bps as f64);
                return Err(PlanError::TooLongForSize { max_seconds: max as u32 });
            }
            let edge = small_edge(video_bps as u64);
            if file.size_bytes > 0 && file.size_bytes <= opts.target_mb as u64 * 1_000_000 {
                notes.push("This video is already under that size; it will be re-encoded anyway.".into());
            }
            notes.push(format!(
                "Budget: {:.0} kb/s video + {} kb/s audio, long edge {} px.",
                video_bps as f64 / 1000.0,
                audio_bps / 1000,
                edge
            ));
            out_ext = "mp4".into();
            result = w.join("out.mp4");
            let vbr = video_bps.to_string();
            let vf = scale_filter(edge);
            if enc == "libx264" {
                let log = p(&w.join("x264pass"));
                let (prog, mut a) = ffmpeg_base(ff);
                a.extend(s(&["-i", &p(&input), "-map", "0:v:0", "-vf", &vf, "-fpsmax", "60"]));
                a.extend(s(&["-c:v", "libx264", "-preset", "medium", "-b:v", &vbr, "-pass", "1", "-passlogfile", &log, "-pix_fmt", "yuv420p", "-an", "-f", "null", "/dev/null"]));
                steps.push(Step { label: "Measure the video (pass 1 of 2)".into(), program: prog, args: a, progress: Progress::Ffmpeg { weight: 0.4 } });
                let (prog, mut a) = ffmpeg_base(ff);
                a.extend(s(&["-i", &p(&input), "-map", "0:v:0", "-map", "0:a:0?", "-vf", &vf, "-fpsmax", "60"]));
                a.extend(s(&["-c:v", "libx264", "-preset", "medium", "-b:v", &vbr, "-pass", "2", "-passlogfile", &log, "-profile:v", "high", "-pix_fmt", "yuv420p"]));
                a.extend(s(&["-c:a", aac, "-b:a", "96k", "-ac", "2"]));
                a.extend(meta_args(opts.strip));
                a.extend(s(&["-movflags", "+faststart", &p(&result)]));
                steps.push(Step { label: "Encode to size (pass 2 of 2)".into(), program: prog, args: a, progress: Progress::Ffmpeg { weight: 0.6 } });
            } else {
                if let Some(n) = h264_note(&enc) {
                    notes.push(n);
                }
                let (prog, mut a) = ffmpeg_base(ff);
                a.extend(s(&["-i", &p(&input), "-map", "0:v:0", "-map", "0:a:0?", "-vf", &vf, "-fpsmax", "60"]));
                if enc == "h264_nvenc" {
                    a.extend(s(&["-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-multipass", "fullres", "-b:v", &vbr, "-maxrate", &vbr, "-bufsize", &(video_bps * 2).to_string(), "-profile:v", "high", "-pix_fmt", "yuv420p"]));
                } else {
                    a.extend(s(&["-c:v", &enc, "-b:v", &vbr, "-maxrate", &vbr, "-pix_fmt", "yuv420p"]));
                }
                a.extend(s(&["-c:a", aac, "-b:a", "96k", "-ac", "2"]));
                a.extend(meta_args(opts.strip));
                a.extend(s(&["-movflags", "+faststart", &p(&result)]));
                steps.push(Step { label: "Encode to size".into(), program: prog, args: a, progress: Progress::Ffmpeg { weight: 1.0 } });
            }
        }
        Goal::Phone => {
            let ff = launcher(&e.ffmpeg, EngineId::Ffmpeg)?;
            let aac = e.ffmpeg_caps.aac().ok_or(PlanError::NoAudioEncoder { encoder: "AAC".into() })?;
            let (prog, mut a) = ffmpeg_base(ff);
            let has_video = file.kind == Kind::Video && file.probe.as_ref().map(|p| p.has_video).unwrap_or(true);
            if has_video {
                let enc = e.ffmpeg_caps.h264().ok_or(PlanError::NoH264)?.to_string();
                if let Some(n) = h264_note(&enc) {
                    notes.push(n);
                }
                out_ext = "mp4".into();
                result = w.join("out.mp4");
                a.extend(s(&["-i", &p(&input), "-map", "0:v:0", "-map", "0:a:0?", "-vf", &scale_filter(1920), "-fpsmax", "60"]));
                a.extend(h264_quality(&enc, 21, 1920));
                a.extend(s(&["-level:v", "4.2", "-c:a", aac, "-b:a", "160k", "-ac", "2"]));
            } else {
                out_ext = "m4a".into();
                result = w.join("out.m4a");
                a.extend(s(&["-i", &p(&input), "-map", "0:a:0", "-vn", "-c:a", aac, "-b:a", "192k"]));
            }
            a.extend(meta_args(opts.strip));
            a.extend(s(&["-movflags", "+faststart", &p(&result)]));
            steps.push(Step { label: "Encode for phones".into(), program: prog, args: a, progress: Progress::Ffmpeg { weight: 1.0 } });
        }
        Goal::Mp3 => {
            let ff = launcher(&e.ffmpeg, EngineId::Ffmpeg)?;
            if !e.ffmpeg_caps.has("libmp3lame") {
                return Err(PlanError::NoAudioEncoder { encoder: "MP3 (libmp3lame)".into() });
            }
            if file.probe.as_ref().is_some_and(|p| !p.has_audio) {
                return Err(PlanError::NoAudioStream);
            }
            out_ext = "mp3".into();
            result = w.join("out.mp3");
            let (prog, mut a) = ffmpeg_base(ff);
            a.extend(s(&["-i", &p(&input), "-map", "0:a:0", "-vn", "-c:a", "libmp3lame", "-q:a", "2", "-id3v2_version", "3"]));
            a.extend(meta_args(opts.strip));
            a.push(p(&result));
            steps.push(Step { label: "Encode MP3".into(), program: prog, args: a, progress: Progress::Ffmpeg { weight: 1.0 } });
        }
        Goal::Clip => {
            let ff = launcher(&e.ffmpeg, EngineId::Ffmpeg)?;
            let enc = e.ffmpeg_caps.h264().ok_or(PlanError::NoH264)?.to_string();
            if let Some(n) = h264_note(&enc) {
                notes.push(n);
            }
            let start = opts.clip_start.max(0.0);
            let mut len = opts.clip_len.max(0.5);
            if let Some(d) = duration {
                if start >= d {
                    return Err(PlanError::ClipOutOfRange);
                }
                len = len.min(d - start);
            }
            duration = Some(len);
            out_ext = "mp4".into();
            result = w.join("out.mp4");
            let (prog, mut a) = ffmpeg_base(ff);
            a.extend(s(&["-ss", &fmt_secs(start), "-t", &fmt_secs(len), "-i", &p(&input), "-map", "0:v:0", "-an", "-vf", &scale_filter(1280), "-fpsmax", "30"]));
            a.extend(h264_quality(&enc, 24, 1280));
            a.extend(meta_args(opts.strip));
            a.extend(s(&["-movflags", "+faststart", &p(&result)]));
            steps.push(Step { label: "Cut and encode the clip".into(), program: prog, args: a, progress: Progress::Ffmpeg { weight: 1.0 } });
        }
        Goal::Jpg | Goal::Web | Goal::HeicJpg | Goal::Pdf
            if matches!(file.kind, Kind::Image | Kind::Heic) =>
        {
            // Pictures. HEIC goes through libheif first unless ImageMagick reads it itself.
            let mut src = input.clone();
            let use_heif = file.kind == Kind::Heic && !e.magick_heic;
            if use_heif {
                let h = launcher(&e.heif_dec, EngineId::Heif)?;
                let png = w.join("decoded.png");
                let mut a = h.prefix.clone();
                a.extend(s(&[&p(&input), &p(&png)]));
                steps.push(Step { label: "Decode the HEIC photo".into(), program: h.program.clone(), args: a, progress: Progress::None { weight: 0.5 } });
                src = png;
            }
            let m = launcher(&e.magick, EngineId::ImageMagick)?;
            let in_arg = if file.kind == Kind::Image { format!("{}[0]", p(&src)) } else { p(&src) };
            let mut a = m.prefix.clone();
            a.push(in_arg);
            a.push("-auto-orient".into());
            let strip = goal == Goal::Web || opts.strip;
            let orig_ext = ext_lower(&input);
            let label;
            match goal {
                Goal::Web => {
                    let keep = match orig_ext.as_str() {
                        "png" => "png",
                        "webp" => "webp",
                        _ => "jpg",
                    };
                    out_ext = if keep == "jpg" { "jpg".into() } else { keep.into() };
                    a.extend(s(&["-resize", &format!("{e}x{e}>", e = opts.max_edge)]));
                    match keep {
                        "png" => a.extend(s(&["-define", "png:compression-level=9"])),
                        "webp" => a.extend(s(&["-quality", "80"])),
                        _ => a.extend(s(&["-background", "white", "-alpha", "remove", "-alpha", "off", "-quality", "82", "-interlace", "Plane", "-sampling-factor", "4:2:0"])),
                    }
                    label = "Shrink the picture";
                }
                _ => {
                    out_ext = if goal == Goal::Pdf { "pdf".into() } else { "jpg".into() };
                    a.extend(s(&["-background", "white", "-alpha", "remove", "-alpha", "off", "-quality", "92"]));
                    label = "Convert the picture";
                }
            }
            if strip {
                a.push("-strip".into());
            }
            let pic = w.join(format!("out.{}", if goal == Goal::Pdf { "jpg" } else { out_ext.as_str() }));
            a.push(p(&pic));
            steps.push(Step { label: label.into(), program: m.program.clone(), args: a, progress: Progress::None { weight: 1.0 } });
            if goal == Goal::Pdf {
                // Convert wraps the JPEG into a PDF itself: no Ghostscript, and
                // not blocked by distro ImageMagick policies (D11).
                let pdf = w.join("out.pdf");
                steps.push(Step {
                    label: "Put the picture on a page".into(),
                    program: ctx.self_exe.to_string(),
                    args: s(&["--jpeg-to-pdf", &p(&pic), &p(&pdf), "--paper", ctx.paper.id()]),
                    progress: Progress::None { weight: 0.2 },
                });
                result = pdf;
            } else {
                result = pic;
            }
        }
        Goal::Pdf | Goal::DocPdf => {
            // Documents (and Markdown via DOCX).
            let lo = launcher(&e.soffice, EngineId::LibreOffice)?;
            let mut doc = input.clone();
            if file.kind == Kind::Text {
                let pd = launcher(&e.pandoc, EngineId::Pandoc)?;
                let docx = w.join(format!("{stem}.docx"));
                let mut a = pd.prefix.clone();
                a.extend(s(&["--from", "markdown", "--to", "docx", "--output", &p(&docx), &p(&input)]));
                steps.push(Step { label: "Lay out the text (Pandoc)".into(), program: pd.program.clone(), args: a, progress: Progress::None { weight: 0.3 } });
                doc = docx;
            }
            let mut a = lo.prefix.clone();
            let profile = format!("file://{}", p(&w.join("lo-profile")));
            a.extend(s(&[&format!("-env:UserInstallation={profile}"), "--headless", "--norestore", "--nolockcheck", "--convert-to", "pdf", "--outdir", &p(w), &p(&doc)]));
            steps.push(Step { label: "Make the PDF (LibreOffice)".into(), program: lo.program.clone(), args: a, progress: Progress::None { weight: 1.0 } });
            out_ext = "pdf".into();
            result = w.join(format!("{}.pdf", stem_of(&doc)));
        }
        Goal::Docx => {
            let pd = launcher(&e.pandoc, EngineId::Pandoc)?;
            out_ext = "docx".into();
            result = w.join("out.docx");
            let mut a = pd.prefix.clone();
            a.extend(s(&["--from", "markdown", "--to", "docx", "--output", &p(&result), &p(&input)]));
            steps.push(Step { label: "Make the Word document (Pandoc)".into(), program: pd.program.clone(), args: a, progress: Progress::None { weight: 1.0 } });
        }
        Goal::Jpg | Goal::Web | Goal::HeicJpg => unreachable!("kind checked above"),
    }

    let output = unique_output(ctx.out_dir, &stem, suffix_for(goal), &out_ext, &input);
    Ok(Plan { goal, input, work_dir: w.to_path_buf(), steps, result, output, duration, notes })
}

/// Long edge for a video bitrate, so low budgets don't turn into blocky 1080p.
pub fn small_edge(video_bps: u64) -> u32 {
    match video_bps {
        b if b >= 2_500_000 => 1920,
        b if b >= 1_000_000 => 1280,
        b if b >= 400_000 => 854,
        _ => 640,
    }
}

fn fmt_secs(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::FfmpegCaps;
    use crate::media::Probe;

    fn engines_all(h264: &str) -> Engines {
        let mut caps = FfmpegCaps::default();
        for e in ["libx264", "h264_nvenc", "aac", "libmp3lame"] {
            caps.encoders.insert(e.into());
        }
        caps.h264_working = Some(h264.into());
        Engines {
            ffmpeg: Some(Launcher::plain("ffmpeg")),
            ffprobe: Some(Launcher::plain("ffprobe")),
            ffmpeg_caps: caps,
            magick: Some(Launcher::plain("magick")),
            magick_is_v6: false,
            magick_heic: false,
            pandoc: Some(Launcher::plain("pandoc")),
            soffice: Some(Launcher::plain("soffice")),
            heif_dec: Some(Launcher::plain("heif-dec")),
        }
    }

    fn video(path: &str, secs: f64, size: u64) -> FileInfo {
        FileInfo {
            path: path.into(),
            kind: Kind::Video,
            size_bytes: size,
            probe: Some(Probe { duration: Some(secs), has_video: true, has_audio: true, width: Some(1920), height: Some(1080) }),
        }
    }

    fn ctx<'a>(e: &'a Engines, d: &'a Path) -> Ctx<'a> {
        Ctx { engines: e, out_dir: d, work_dir: d, self_exe: "phosphor-convert", paper: Paper::Letter }
    }

    #[test]
    fn small_two_pass_bitrate_fits() {
        let e = engines_all("libx264");
        let d = Path::new("/nonexistent-dir");
        let f = video("/v/Holiday.mov", 60.0, 300_000_000);
        let pl = plan(Goal::Small, &f, &Options::defaults_for(Goal::Small), &ctx(&e, d)).unwrap();
        assert_eq!(pl.steps.len(), 2);
        let i = pl.steps[1].args.iter().position(|a| a == "-b:v").unwrap();
        let vbr: f64 = pl.steps[1].args[i + 1].parse().unwrap();
        // video + audio over 60 s must fit inside 10 MB.
        let total_bytes = (vbr + 96_000.0) * 60.0 / 8.0;
        assert!(total_bytes < 10_000_000.0 * 0.95, "{total_bytes}");
        assert!(pl.steps[1].args.iter().any(|a| a == "-map_metadata"));
        assert_eq!(pl.output, d.join("Holiday-small.mp4"));
    }

    #[test]
    fn small_too_long() {
        let e = engines_all("libx264");
        let f = video("/v/movie.mkv", 2.0 * 3600.0, 4_000_000_000);
        let err = plan(Goal::Small, &f, &Options::defaults_for(Goal::Small), &ctx(&e, Path::new("/x"))).unwrap_err();
        assert!(matches!(err, PlanError::TooLongForSize { .. }));
    }

    #[test]
    fn nvenc_used_when_no_x264() {
        let e = engines_all("h264_nvenc");
        let f = video("/v/a.mp4", 30.0, 50_000_000);
        let pl = plan(Goal::Phone, &f, &Options::defaults_for(Goal::Phone), &ctx(&e, Path::new("/x"))).unwrap();
        assert!(pl.steps[0].args.iter().any(|a| a == "h264_nvenc"));
        assert!(pl.notes.iter().any(|n| n.contains("NVIDIA")));
        let pl = plan(Goal::Small, &f, &Options::defaults_for(Goal::Small), &ctx(&e, Path::new("/x"))).unwrap();
        assert_eq!(pl.steps.len(), 1);
    }

    #[test]
    fn no_h264_is_reported() {
        let mut e = engines_all("libx264");
        e.ffmpeg_caps.h264_working = None;
        let f = video("/v/a.mp4", 30.0, 1);
        assert_eq!(plan(Goal::Clip, &f, &Options::defaults_for(Goal::Clip), &ctx(&e, Path::new("/x"))).unwrap_err(), PlanError::NoH264);
    }

    #[test]
    fn clip_is_trimmed_and_silent() {
        let e = engines_all("libx264");
        let f = video("/v/a.mp4", 8.0, 1);
        let mut o = Options::defaults_for(Goal::Clip);
        o.clip_start = 3.0;
        let pl = plan(Goal::Clip, &f, &o, &ctx(&e, Path::new("/x"))).unwrap();
        assert_eq!(pl.duration, Some(5.0));
        let a = &pl.steps[0].args;
        assert!(a.contains(&"-an".to_string()));
        assert_eq!(a[a.iter().position(|x| x == "-t").unwrap() + 1], "5");
        o.clip_start = 9.0;
        assert_eq!(plan(Goal::Clip, &f, &o, &ctx(&e, Path::new("/x"))).unwrap_err(), PlanError::ClipOutOfRange);
    }

    #[test]
    fn audio_phone_is_m4a() {
        let e = engines_all("libx264");
        let f = FileInfo { path: "/m/song.flac".into(), kind: Kind::Audio, size_bytes: 1, probe: Some(Probe { duration: Some(200.0), has_audio: true, ..Default::default() }) };
        let pl = plan(Goal::Phone, &f, &Options::defaults_for(Goal::Phone), &ctx(&e, Path::new("/x"))).unwrap();
        assert_eq!(pl.output.extension().unwrap(), "m4a");
    }

    #[test]
    fn heic_goes_through_libheif_when_magick_cannot() {
        let e = engines_all("libx264");
        let f = FileInfo { path: "/p/IMG_0001.HEIC".into(), kind: Kind::Heic, size_bytes: 1, probe: None };
        let pl = plan(Goal::HeicJpg, &f, &Options::defaults_for(Goal::HeicJpg), &ctx(&e, Path::new("/x"))).unwrap();
        assert_eq!(pl.steps.len(), 2);
        assert_eq!(pl.steps[0].program, "heif-dec");
        assert!(pl.steps[1].args.contains(&"-strip".to_string()));
        assert_eq!(pl.output, Path::new("/x/IMG_0001.jpg"));
    }

    #[test]
    fn image_pdf_uses_builtin_wrapper() {
        let e = engines_all("libx264");
        let f = FileInfo { path: "/p/scan.png".into(), kind: Kind::Image, size_bytes: 1, probe: None };
        let pl = plan(Goal::Pdf, &f, &Options::defaults_for(Goal::Pdf), &ctx(&e, Path::new("/x"))).unwrap();
        assert_eq!(pl.steps.last().unwrap().args[0], "--jpeg-to-pdf");
        assert!(pl.steps[0].args[0].ends_with("scan.png[0]"));
        assert_eq!(pl.output, Path::new("/x/scan.pdf"));
    }

    #[test]
    fn web_keeps_png() {
        let e = engines_all("libx264");
        let f = FileInfo { path: "/p/logo.png".into(), kind: Kind::Image, size_bytes: 1, probe: None };
        let pl = plan(Goal::Web, &f, &Options::defaults_for(Goal::Web), &ctx(&e, Path::new("/x"))).unwrap();
        assert_eq!(pl.output, Path::new("/x/logo-web.png"));
        assert!(pl.steps[0].args.iter().any(|a| a == "1920x1920>"));
    }

    #[test]
    fn markdown_pdf_chains_pandoc_and_libreoffice() {
        let e = engines_all("libx264");
        let f = FileInfo { path: "/d/notes.md".into(), kind: Kind::Text, size_bytes: 1, probe: None };
        let pl = plan(Goal::Pdf, &f, &Options::defaults_for(Goal::Pdf), &ctx(&e, Path::new("/x"))).unwrap();
        assert_eq!(pl.steps.len(), 2);
        assert_eq!(pl.steps[0].program, "pandoc");
        assert_eq!(pl.steps[1].program, "soffice");
        assert!(pl.steps[1].args[0].starts_with("-env:UserInstallation=file:///x/lo-profile"));
        assert_eq!(pl.result, Path::new("/x/notes.pdf"));
    }

    #[test]
    fn missing_engine() {
        let mut e = engines_all("libx264");
        e.soffice = None;
        let f = FileInfo { path: "/d/a.docx".into(), kind: Kind::Office, size_bytes: 1, probe: None };
        assert_eq!(
            plan(Goal::DocPdf, &f, &Options::defaults_for(Goal::DocPdf), &ctx(&e, Path::new("/x"))).unwrap_err(),
            PlanError::MissingEngine { engine: EngineId::LibreOffice }
        );
    }

    #[test]
    fn wrong_kind() {
        let e = engines_all("libx264");
        let f = FileInfo { path: "/d/a.docx".into(), kind: Kind::Office, size_bytes: 1, probe: None };
        assert!(matches!(plan(Goal::Mp3, &f, &Options::defaults_for(Goal::Mp3), &ctx(&e, Path::new("/x"))), Err(PlanError::WrongKind { .. })));
    }

    #[test]
    fn unique_names_never_overwrite() {
        let d = tempfile::tempdir().unwrap();
        let input = d.path().join("a.jpg");
        std::fs::write(&input, b"x").unwrap();
        // Same name as the input: skipped.
        assert_eq!(unique_output(d.path(), "a", "", "jpg", &input), d.path().join("a (2).jpg"));
        std::fs::write(d.path().join("a (2).jpg"), b"x").unwrap();
        assert_eq!(unique_output(d.path(), "a", "", "jpg", &input), d.path().join("a (3).jpg"));
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("plain-file.mp4"), "plain-file.mp4");
        assert_eq!(shell_quote("My Video.mov"), "'My Video.mov'");
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
        assert_eq!(shell_quote("1920x1920>"), "'1920x1920>'");
    }

    #[test]
    fn paper_from_locale() {
        assert_eq!(Paper::from_locale("en_US.UTF-8"), Paper::Letter);
        assert_eq!(Paper::from_locale("en_GB.UTF-8"), Paper::A4);
        assert_eq!(Paper::from_locale("de_DE@euro"), Paper::A4);
        assert_eq!(Paper::from_locale("C.UTF-8"), Paper::Letter);
    }

    #[test]
    fn small_edges() {
        assert_eq!(small_edge(3_000_000), 1920);
        assert_eq!(small_edge(1_200_000), 1280);
        assert_eq!(small_edge(500_000), 854);
        assert_eq!(small_edge(200_000), 640);
    }
}
