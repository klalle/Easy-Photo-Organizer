//! Metadata för videofiler. Mobilernas format (MOV, MP4, M4V, 3GP) är alla
//! ISO BMFF, som läses direkt här: det går på någon millisekund och kräver
//! ingen ffprobe (som saknas i macOS-byggena av ffmpeg). Andra format (MKV,
//! WebM …) läses genom att tolka utskriften från `ffmpeg -i`.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoInfo {
    /// Sekunder.
    pub duration: f64,
    /// Visningsstorlek (rotation inräknad).
    pub width: u32,
    pub height: u32,
    /// Rotation i grader (0, 90, 180, 270) enligt filens visningsmatris.
    pub rotation: u32,
    pub fps: f32,
    /// Inspelningstid, sekunder sedan 1970 (UTC).
    pub created: Option<i64>,
    /// Tidszon för inspelningen i sekunder, om filen anger den (iPhone gör det).
    pub tz_offset: Option<i32>,
    /// HDR (PQ eller HLG): behöver tonemappas vid export.
    pub hdr: bool,
    /// HDR10/PQ (Android); annars HLG (iPhone) om `hdr`.
    pub pq: bool,
    pub has_audio: bool,
    pub codec: String,
}

/// Sekunder mellan 1904-01-01 (QuickTime) och 1970-01-01.
const MAC_EPOCH: i64 = 2_082_844_800;

/// Läs metadata. `None` om filen inte är ISO BMFF (använd då [`parse_ffmpeg_output`]).
pub fn read_bmff(path: &Path) -> Option<VideoInfo> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    // Leta upp moov bland toppnivålådorna (den ligger ofta efter mdat).
    let mut pos = 0u64;
    let mut seen_ftyp = false;
    while pos + 8 <= len {
        let (kind, start, end) = box_header(&mut f, pos, len).ok()?;
        if !seen_ftyp
            && !matches!(
                &kind,
                b"ftyp" | b"wide" | b"free" | b"mdat" | b"moov" | b"skip"
            )
        {
            return None;
        }
        seen_ftyp = true;
        if &kind == b"moov" {
            // Begränsa: en moov på över 64 MB är inte en mobilvideo.
            let size = (end - start).min(64 << 20) as usize;
            let mut buf = vec![0; size];
            f.seek(SeekFrom::Start(start)).ok()?;
            f.read_exact(&mut buf).ok()?;
            return parse_moov(&buf);
        }
        pos = end;
    }
    None
}

/// (typ, innehållets start, lådans slut) för lådan på `pos`.
fn box_header(f: &mut File, pos: u64, len: u64) -> io::Result<([u8; 4], u64, u64)> {
    let mut h = [0u8; 16];
    f.seek(SeekFrom::Start(pos))?;
    f.read_exact(&mut h[..8])?;
    let size = u32::from_be_bytes(h[0..4].try_into().unwrap()) as u64;
    let kind: [u8; 4] = h[4..8].try_into().unwrap();
    let (start, end) = match size {
        0 => (pos + 8, len),
        1 => {
            f.read_exact(&mut h[8..16])?;
            let large = u64::from_be_bytes(h[8..16].try_into().unwrap());
            (pos + 16, pos + large)
        }
        s => (pos + 8, pos + s),
    };
    if end <= pos || end > len.max(pos + 8) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "trasig låda"));
    }
    Ok((kind, start, end.min(len)))
}

/// Barnlådor i en buffert: (typ, innehåll).
fn children(buf: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut pos = 0usize;
    std::iter::from_fn(move || {
        if pos + 8 > buf.len() {
            return None;
        }
        let size = u32::from_be_bytes(buf[pos..pos + 4].try_into().ok()?) as usize;
        let kind = &buf[pos + 4..pos + 8];
        let (start, end) = match size {
            0 => (pos + 8, buf.len()),
            1 => {
                let large = u64::from_be_bytes(buf.get(pos + 8..pos + 16)?.try_into().ok()?);
                (pos + 16, pos + large as usize)
            }
            s => (pos + 8, pos + s),
        };
        if end <= pos || end > buf.len() || start > end {
            return None;
        }
        pos = end;
        Some((kind, &buf[start..end]))
    })
}

fn child<'a>(buf: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    children(buf).find(|(k, _)| k == kind).map(|(_, b)| b)
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}
fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn parse_moov(moov: &[u8]) -> Option<VideoInfo> {
    let mut info = VideoInfo::default();
    // mvhd: tid och längd för hela filmen.
    if let Some(m) = child(moov, b"mvhd") {
        let (created, timescale, duration) = if m.first() == Some(&1) {
            (be64(m, 4)? as i64, be32(m, 20)?, be64(m, 24)?)
        } else {
            (be32(m, 4)? as i64, be32(m, 12)?, be32(m, 16)? as u64)
        };
        if created > 0 {
            info.created = Some(created - MAC_EPOCH);
        }
        if timescale > 0 {
            info.duration = duration as f64 / timescale as f64;
        }
    }
    let mut have_video = false;
    for (kind, trak) in children(moov) {
        if kind != b"trak" {
            continue;
        }
        let Some(mdia) = child(trak, b"mdia") else {
            continue;
        };
        let handler = child(mdia, b"hdlr").and_then(|h| h.get(8..12));
        match handler {
            Some(b"soun") => info.has_audio = true,
            Some(b"vide") if !have_video => {
                have_video = true;
                video_track(trak, mdia, &mut info);
            }
            _ => {}
        }
    }
    // iPhone: lokal inspelningstid med tidszon i moov/meta (ffmpeg lägger den i moov/udta/meta).
    let meta =
        child(moov, b"meta").or_else(|| child(moov, b"udta").and_then(|u| child(u, b"meta")));
    if let Some((t, tz)) = meta.and_then(apple_creation_date) {
        info.created = Some(t);
        info.tz_offset = Some(tz);
    }
    have_video.then_some(info)
}

fn video_track(trak: &[u8], mdia: &[u8], info: &mut VideoInfo) {
    if let Some(t) = child(trak, b"tkhd") {
        // Version 1 har 64-bitars tider: allt efter dem förskjuts 12 byte.
        let off = if t.first() == Some(&1) { 12 } else { 0 };
        let m = |i: usize| be32(t, 40 + off + i * 4).map(|v| v as i32 as f64 / 65536.0);
        let (w, h) = (
            be32(t, 76 + off).unwrap_or(0) >> 16,
            be32(t, 80 + off).unwrap_or(0) >> 16,
        );
        let rot = match (m(0), m(1)) {
            (Some(a), Some(b)) => {
                let deg = b.atan2(a).to_degrees().round() as i32;
                (deg.rem_euclid(360) as u32 + 45) / 90 % 4 * 90
            }
            _ => 0,
        };
        info.rotation = rot;
        (info.width, info.height) = if rot == 90 || rot == 270 {
            (h, w)
        } else {
            (w, h)
        };
    }
    let Some(stbl) = child(mdia, b"minf").and_then(|m| child(m, b"stbl")) else {
        return;
    };
    // Bildfrekvens = antal bilder / spårets längd.
    if let (Some(md), Some(stts)) = (child(mdia, b"mdhd"), child(stbl, b"stts")) {
        let (ts, dur) = if md.first() == Some(&1) {
            (be32(md, 20), be64(md, 24))
        } else {
            (be32(md, 12), be32(md, 16).map(u64::from))
        };
        let n = be32(stts, 4).unwrap_or(0) as usize;
        let samples: u64 = (0..n.min(100_000))
            .filter_map(|i| be32(stts, 8 + i * 8))
            .map(u64::from)
            .sum();
        if let (Some(ts), Some(dur)) = (ts, dur)
            && ts > 0
            && dur > 0
        {
            info.fps = (samples as f64 / (dur as f64 / ts as f64)) as f32;
        }
    }
    // Kodek och färgöverföring från första provbeskrivningen.
    if let Some(stsd) = child(stbl, b"stsd")
        && let Some((fourcc, entry)) = children(stsd.get(8..).unwrap_or_default()).next()
    {
        info.codec = String::from_utf8_lossy(fourcc).into_owned();
        // VisualSampleEntry har 78 byte fasta fält före sina barnlådor.
        if let Some(colr) = entry.get(78..).and_then(|b| child(b, b"colr"))
            && matches!(colr.get(0..4), Some(b"nclx" | b"nclc"))
        {
            // 16 = PQ (HDR10/Dolby Vision), 18 = HLG (iPhone).
            info.hdr = matches!(be16(colr, 6), Some(16 | 18));
            info.pq = be16(colr, 6) == Some(16);
        }
    }
}

/// `com.apple.quicktime.creationdate` i en QuickTime-metadatalåda, t.ex.
/// "2026-07-12T14:03:22+0200". Returnerar (UTC-sekunder, tidszon i sekunder).
fn apple_creation_date(meta: &[u8]) -> Option<(i64, i32)> {
    // QuickTime-meta saknar version/flaggor, ISO-meta har 4 byte sådana.
    let body = if child(meta, b"hdlr").is_some() {
        meta
    } else {
        meta.get(4..)?
    };
    let keys = child(body, b"keys")?;
    let ilst = child(body, b"ilst")?;
    let n = be32(keys, 4)? as usize;
    let mut pos = 8;
    let mut index = None;
    for i in 1..=n {
        let size = be32(keys, pos)? as usize;
        let name = keys.get(pos + 8..pos + size)?;
        if name == b"com.apple.quicktime.creationdate" {
            index = Some(i as u32);
        }
        pos += size;
    }
    let index = index?;
    let (_, item) =
        children(ilst).find(|(k, _)| u32::from_be_bytes((*k).try_into().unwrap()) == index)?;
    let data = child(item, b"data")?;
    let text = std::str::from_utf8(data.get(8..)?).ok()?;
    parse_iso8601(text.trim_end_matches('\0'))
}

/// "2026-07-12T14:03:22+0200" / "...Z" / "...+02:00" → (UTC-sekunder, tidszon i sekunder).
pub fn parse_iso8601(s: &str) -> Option<(i64, i32)> {
    let s = s.trim();
    let (date, rest) = s.split_once('T').or_else(|| s.split_once(' '))?;
    let mut d = date.split('-').map(|x| x.parse::<i64>().ok());
    let (y, mo, da) = (d.next()??, d.next()??, d.next()??);
    let tz_at = rest.find(['+', '-', 'Z']).unwrap_or(rest.len());
    let (time, tz) = rest.split_at(tz_at);
    let mut t = time.split(':');
    let h: i64 = t.next()?.parse().ok()?;
    let mi: i64 = t.next()?.parse().ok()?;
    let sec: f64 = t.next().unwrap_or("0").parse().ok()?;
    let offset = match tz.chars().next() {
        Some(sign @ ('+' | '-')) => {
            let digits: String = tz[1..].chars().filter(char::is_ascii_digit).collect();
            let (hh, mm) = (
                digits.get(0..2)?.parse::<i32>().ok()?,
                digits.get(2..4).unwrap_or("00").parse::<i32>().ok()?,
            );
            let o = hh * 3600 + mm * 60;
            if sign == '-' { -o } else { o }
        }
        _ => 0,
    };
    let days = days_from_civil(y, mo, da);
    let local = days * 86400 + h * 3600 + mi * 60 + sec as i64;
    Some((local - offset as i64, offset))
}

/// Dagar sedan 1970-01-01 (Howard Hinnants algoritm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Tolka `ffmpeg -i fil` (stderr) för format som inte är ISO BMFF.
pub fn parse_ffmpeg_output(text: &str) -> Option<VideoInfo> {
    let mut info = VideoInfo::default();
    let mut have_video = false;
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("Duration:") {
            let d = rest.trim().split(',').next()?.trim();
            let mut p = d.split(':');
            if let (Some(h), Some(m), Some(s)) = (p.next(), p.next(), p.next())
                && let (Ok(h), Ok(m), Ok(s)) =
                    (h.parse::<f64>(), m.parse::<f64>(), s.parse::<f64>())
            {
                info.duration = h * 3600.0 + m * 60.0 + s;
            }
        } else if l.starts_with("creation_time") && info.created.is_none() {
            if let Some((_, v)) = l.split_once(':') {
                info.created = parse_iso8601(v.trim()).map(|(t, _)| t);
            }
        } else if l.contains("rotation of") {
            // "displaymatrix: rotation of -90.00 degrees"
            if let Some(deg) = l
                .split("rotation of")
                .nth(1)
                .and_then(|r| r.split_whitespace().next())
                .and_then(|v| v.parse::<f64>().ok())
            {
                info.rotation = ((-deg).round() as i32).rem_euclid(360) as u32;
            }
        } else if l.starts_with("Stream #") && l.contains(": Video:") && !have_video {
            have_video = true;
            let v = l.split(": Video:").nth(1)?;
            info.codec = v.split_whitespace().next().unwrap_or("").to_string();
            info.hdr = v.contains("smpte2084") || v.contains("arib-std-b67");
            info.pq = v.contains("smpte2084");
            for part in v.split(',') {
                let p = part.trim();
                if let Some(dim) = p.split_whitespace().next()
                    && let Some((w, h)) = dim.split_once('x')
                    && let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>())
                    && info.width == 0
                {
                    (info.width, info.height) = (w, h);
                }
                if let Some(f) = p.strip_suffix(" fps") {
                    info.fps = f.trim().parse().unwrap_or(0.0);
                }
            }
        } else if l.starts_with("Stream #") && l.contains(": Audio:") {
            info.has_audio = true;
        }
    }
    if info.rotation == 90 || info.rotation == 270 {
        (info.width, info.height) = (info.height, info.width);
    }
    have_video.then_some(info)
}

/// Läs metadata med ffmpeg (för MKV, WebM …).
pub fn read_with_ffmpeg(ffmpeg: &Path, path: &Path) -> Option<VideoInfo> {
    let out = super::command(ffmpeg).arg("-i").arg(path).output().ok()?;
    parse_ffmpeg_output(&String::from_utf8_lossy(&out.stderr))
}

/// Läs metadata: direkt för ISO BMFF, annars via ffmpeg om det finns.
pub fn read(path: &Path, ffmpeg: Option<&Path>) -> Option<VideoInfo> {
    read_bmff(path).or_else(|| read_with_ffmpeg(ffmpeg?, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso8601() {
        // 2026-07-12 14:03:22 i UTC+2 = 12:03:22 UTC.
        let (t, tz) = parse_iso8601("2026-07-12T14:03:22+0200").unwrap();
        assert_eq!(tz, 7200);
        assert_eq!(t, 1_783_857_802);
        assert_eq!(parse_iso8601("2026-07-12T12:03:22.000000Z").unwrap().0, t);
        assert_eq!(parse_iso8601("2026-07-12T07:03:22-05:00").unwrap().0, t);
    }

    #[test]
    fn ffmpeg_output() {
        let text = "\
Input #0, matroska,webm, from 'a.mkv':
  Metadata:
    creation_time   : 2026-07-12T12:03:22.000000Z
  Duration: 00:01:02.50, start: 0.000000, bitrate: 9000 kb/s
  Stream #0:0(eng): Video: hevc (Main 10), yuv420p10le(tv, bt2020nc/bt2020/arib-std-b67), 3840x2160, 29.97 fps, 29.97 tbr, 1k tbn
      Side data:
        displaymatrix: rotation of -90.00 degrees
  Stream #0:1(eng): Audio: aac (LC), 48000 Hz, stereo, fltp, 192 kb/s
";
        let i = parse_ffmpeg_output(text).unwrap();
        assert_eq!(i.duration, 62.5);
        assert_eq!((i.width, i.height, i.rotation), (2160, 3840, 90));
        assert!(i.hdr && i.has_audio);
        assert_eq!(i.codec, "hevc");
        assert!((i.fps - 29.97).abs() < 0.01);
        assert_eq!(i.created, Some(1_783_857_802));
    }
}
