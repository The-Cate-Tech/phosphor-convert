// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Puts one JPEG on one PDF page, untouched (DCTDecode passthrough).
//!
//! Why Convert does this itself (DECISIONS D11): ImageMagick writes PDFs
//! through Ghostscript, and Debian/Ubuntu's ImageMagick policy blocks PDF by
//! default. Wrapping a JPEG needs no re-encode and about 100 lines.
//! Exposed as `phosphor-convert --jpeg-to-pdf IN OUT [--paper letter|a4]`
//! so the step shows up as a real command like every other step.

use std::io::Write;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct JpegInfo {
    pub width: u32,
    pub height: u32,
    pub components: u8,
    pub adobe: bool,
}

pub fn jpeg_info(data: &[u8]) -> Result<JpegInfo, String> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err("not a JPEG file".into());
    }
    let mut i = 2;
    let mut adobe = false;
    while i + 4 <= data.len() {
        if data[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = data[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        let seg = &data[i + 4..(i + 2 + len).min(data.len())];
        if marker == 0xEE && seg.starts_with(b"Adobe") {
            adobe = true;
        }
        // SOF0..SOF15 except DHT (C4), JPG (C8), DAC (CC).
        if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
            if seg.len() < 6 {
                return Err("damaged JPEG header".into());
            }
            let height = u16::from_be_bytes([seg[1], seg[2]]) as u32;
            let width = u16::from_be_bytes([seg[3], seg[4]]) as u32;
            let components = seg[5];
            if width == 0 || height == 0 {
                return Err("JPEG has no size".into());
            }
            return Ok(JpegInfo { width, height, components, adobe });
        }
        if marker == 0xDA {
            break;
        }
        i += 2 + len;
    }
    Err("no image size found in JPEG".into())
}

/// Page size in points (1/72 in), portrait.
pub fn paper_size(paper: &str) -> (f64, f64) {
    match paper {
        "a4" => (595.28, 841.89),
        _ => (612.0, 792.0),
    }
}

/// Where the picture goes: fitted inside a 0.25 in margin, centred, page
/// turned to match the picture, never larger than 1 point per pixel.
pub fn layout(info: &JpegInfo, paper: &str) -> (f64, f64, f64, f64, f64, f64) {
    let (mut pw, mut ph) = paper_size(paper);
    if info.width > info.height {
        std::mem::swap(&mut pw, &mut ph);
    }
    let margin = 18.0;
    let (iw, ih) = (info.width as f64, info.height as f64);
    let scale = ((pw - 2.0 * margin) / iw).min((ph - 2.0 * margin) / ih).min(1.0);
    let (w, h) = (iw * scale, ih * scale);
    (pw, ph, (pw - w) / 2.0, (ph - h) / 2.0, w, h)
}

pub fn jpeg_to_pdf(jpeg: &[u8], paper: &str) -> Result<Vec<u8>, String> {
    let info = jpeg_info(jpeg)?;
    let (cs, decode) = match info.components {
        1 => ("/DeviceGray", ""),
        3 => ("/DeviceRGB", ""),
        4 => ("/DeviceCMYK", if info.adobe { " /Decode [1 0 1 0 1 0 1 0]" } else { "" }),
        n => return Err(format!("unsupported JPEG with {n} colour channels")),
    };
    let (pw, ph, x, y, w, h) = layout(&info, paper);
    let content = format!("q {w:.2} 0 0 {h:.2} {x:.2} {y:.2} cm /Im0 Do Q\n");

    let mut out: Vec<u8> = Vec::with_capacity(jpeg.len() + 1024);
    let mut offsets = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut obj = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        let n = offsets.len();
        write!(out, "{n} 0 obj\n").unwrap();
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    obj(&mut out, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    obj(
        &mut out,
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] \
/Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>"
        )
        .as_bytes(),
    );
    obj(&mut out, format!("<< /Length {} >>\nstream\n{content}endstream", content.len()).as_bytes());
    let mut img = format!(
        "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {cs} \
/BitsPerComponent 8 /Filter /DCTDecode{decode} /Length {} >>\nstream\n",
        info.width,
        info.height,
        jpeg.len()
    )
    .into_bytes();
    img.extend_from_slice(jpeg);
    img.extend_from_slice(b"\nendstream");
    obj(&mut out, &img);
    obj(&mut out, b"<< /Producer (Phosphor Convert) >>");

    let xref = out.len();
    write!(out, "xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).unwrap();
    for o in &offsets {
        write!(out, "{o:010} 00000 n \n").unwrap();
    }
    write!(out, "trailer\n<< /Size {} /Root 1 0 R /Info 6 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).unwrap();
    Ok(out)
}

/// CLI entry: `--jpeg-to-pdf IN OUT [--paper letter|a4]`.
pub fn run_cli(args: &[String]) -> Result<(), String> {
    let mut paper = "letter".to_string();
    let mut files = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--paper" {
            paper = it.next().cloned().unwrap_or_default();
        } else {
            files.push(a.clone());
        }
    }
    let [input, output] = files.as_slice() else {
        return Err("usage: phosphor-convert --jpeg-to-pdf IN.jpg OUT.pdf [--paper letter|a4]".into());
    };
    let data = std::fs::read(input).map_err(|e| format!("{input}: {e}"))?;
    let pdf = jpeg_to_pdf(&data, &paper)?;
    std::fs::write(output, pdf).map_err(|e| format!("{output}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Smallest valid baseline JPEG header we need: SOI, SOF0 for 40x20 RGB, EOI.
    fn fake_jpeg(w: u16, h: u16, comps: u8) -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00];
        v.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x0B, 8]);
        v.extend_from_slice(&h.to_be_bytes());
        v.extend_from_slice(&w.to_be_bytes());
        v.extend_from_slice(&[comps, 1, 0x11, 0]);
        v.extend_from_slice(&[0xFF, 0xD9]);
        v
    }

    #[test]
    fn reads_size() {
        let i = jpeg_info(&fake_jpeg(40, 20, 3)).unwrap();
        assert_eq!((i.width, i.height, i.components), (40, 20, 3));
        assert!(jpeg_info(b"PNG....").is_err());
    }

    #[test]
    fn landscape_page_for_wide_picture_and_no_upscale() {
        let (pw, ph, x, y, w, h) = layout(&JpegInfo { width: 400, height: 200, components: 3, adobe: false }, "letter");
        assert_eq!((pw, ph), (792.0, 612.0));
        assert_eq!((w, h), (400.0, 200.0));
        assert!((x - 196.0).abs() < 0.01 && (y - 206.0).abs() < 0.01);
        let (_, _, _, _, w, h) = layout(&JpegInfo { width: 3000, height: 4000, components: 3, adobe: false }, "a4");
        assert!(w <= 595.28 - 36.0 + 0.01 && h <= 841.89 - 36.0 + 0.01);
    }

    #[test]
    fn pdf_structure() {
        let pdf = jpeg_to_pdf(&fake_jpeg(40, 20, 3), "letter").unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/Filter /DCTDecode"));
        assert!(text.trim_end().ends_with("%%EOF"));
        // xref offsets (byte offsets) point at "N 0 obj".
        let find = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).rposition(|w| w == needle).unwrap();
        let sx = find(&pdf, b"startxref\n") + 10;
        let xref_at: usize = std::str::from_utf8(&pdf[sx..]).unwrap().lines().next().unwrap().parse().unwrap();
        let table = std::str::from_utf8(&pdf[xref_at..]).unwrap();
        for (n, line) in table.lines().skip(3).take(6).enumerate() {
            let off: usize = line[..10].parse().unwrap();
            assert!(pdf[off..].starts_with(format!("{} 0 obj", n + 1).as_bytes()), "object {}", n + 1);
        }
    }
}
