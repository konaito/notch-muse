//! Read-only access to the caches of Meta's official Muse desktop app
//! (`/Applications/Muse.app`, bundle id `com.meta.endo`).
//!
//! The cache format is private and undocumented, so every reader here is
//! defensive: a missing file, an unexpected shape or a half-written file yields
//! `None` / an empty `Vec`, never a panic. Nothing is ever written to, moved in
//! or locked inside the official app's directories, and nothing is fetched from
//! the network (the URLs and paths found in the cache are never requested).
//!
//! Files read (all under `~/Library/Caches/com.meta.endo/HatchEmbedDurableCache/`):
//! - `avatar-image.json`: `{ host, path, type, base64 }`; `base64` is the avatar image.
//! - `avatar-manifest.json`: `payload.avatarInfo.video_variants` maps a state name
//!   to a path of an `.mp4` on Meta's servers.
//! - `chat-main-transcript.json`: `messageIds` + `messagesById` with
//!   `role` / `content` / `createdAt` (ISO 8601). A recent window of the
//!   server-side transcript (`hasMore`), rewritten by the official app.
//!   The top-level `reactions` maps a messageId to Muse's emoji on it
//!   (`{"d262eda8-...": ["👍"]}`, seen 2026-12-01); messages without
//!   reactions have no key. `cachedAtMs` is when the app wrote the file.
//!   A link card is a message of its own with empty `content`,
//!   `presentationCarrier: true` and `presentations: [{ kind: "external_link",
//!   data: { url }, displayText: "[title](url)" }]` (seen 2026-12-02); the URL
//!   is not in any message's text.

use base64::Engine;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

const AVATAR_IMAGE: &str = "avatar-image.json";
const AVATAR_MANIFEST: &str = "avatar-manifest.json";
const TRANSCRIPT: &str = "chat-main-transcript.json";

/// How often [`watch`] looks at the cache files.
pub const WATCH_INTERVAL: Duration = Duration::from_secs(2);

/// Which cache file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// `avatar-image.json`: call [`avatar`] again.
    Avatar,
    /// `avatar-manifest.json`: call [`videos`] again.
    Manifest,
    /// `chat-main-transcript.json`: call [`transcript`] again.
    Transcript,
}

impl Kind {
    const ALL: [Kind; 3] = [Kind::Avatar, Kind::Manifest, Kind::Transcript];

    fn file(self) -> &'static str {
        match self {
            Kind::Avatar => AVATAR_IMAGE,
            Kind::Manifest => AVATAR_MANIFEST,
            Kind::Transcript => TRANSCRIPT,
        }
    }
}

/// One message of the official app's main conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EndoMessage {
    pub id: String,
    /// `"you"` (official role `user`) or `"muse"` (official role `assistant`).
    pub role: String,
    pub text: String,
    /// Unix time in milliseconds.
    pub at: u64,
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// `~/Library/Caches/com.meta.endo`
fn cache_root() -> Option<PathBuf> {
    home().map(|h| h.join("Library/Caches/com.meta.endo"))
}

/// `~/Library/Caches/com.meta.endo/HatchEmbedDurableCache`
pub fn durable_dir() -> Option<PathBuf> {
    cache_root().map(|d| d.join("HatchEmbedDurableCache"))
}

fn read_json(path: &Path) -> Option<Value> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

// ---------------------------------------------------------------- avatar

/// The avatar image from `avatar-image.json`, as `(mime, bytes)`.
/// The MIME type is taken from the image's magic bytes (currently `image/webp`).
pub fn avatar() -> Option<(String, Vec<u8>)> {
    avatar_in(&durable_dir()?)
}

fn avatar_in(dir: &Path) -> Option<(String, Vec<u8>)> {
    let v = read_json(&dir.join(AVATAR_IMAGE))?;
    let b64 = v.get("base64")?.as_str()?;
    // Tolerate a data: URL prefix and embedded whitespace.
    let b64 = b64.rsplit_once(";base64,").map_or(b64, |(_, rest)| rest);
    let cleaned: String = b64.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&cleaned)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(&cleaned))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(&cleaned))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&cleaned))
        .ok()?;
    let mime = sniff_image(&bytes)?;
    Some((mime.to_string(), bytes))
}

fn sniff_image(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
    }
}

// ---------------------------------------------------------------- videos

/// State videos (`idle`, `connecting`, `working`, ...) whose files exist on this
/// Mac, as `(state, path)`. Only files that are actually present are returned.
///
/// The manifest names each video by a server path. The official app streams
/// them and, as of 2026-11-29 on this Mac, keeps no local copy (its URL cache
/// `Cache.db` has no rows and `fsCachedData/` is empty), so this is usually
/// empty. It looks for a file with the same name under the official app's
/// cache and data folders and accepts it only if it starts like an MP4.
pub fn videos() -> Vec<(String, PathBuf)> {
    let (Some(dir), Some(home)) = (durable_dir(), home()) else {
        return Vec::new();
    };
    let roots = [
        home.join("Library/Caches/com.meta.endo"),
        home.join("Library/WebKit/com.meta.endo"),
        home.join("Library/Application Support/com.meta.endo"),
    ];
    videos_in(&dir, &roots)
}

/// `(state, server path)` pairs from `payload.avatarInfo.video_variants`.
fn video_variants(dir: &Path) -> Vec<(String, String)> {
    let Some(v) = read_json(&dir.join(AVATAR_MANIFEST)) else {
        return Vec::new();
    };
    let Some(map) = v
        .pointer("/payload/avatarInfo/video_variants")
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    map.iter()
        .filter_map(|(state, p)| Some((state.clone(), p.as_str()?.to_string())))
        .collect()
}

fn videos_in(dir: &Path, roots: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let variants = video_variants(dir);
    if variants.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (state, remote) in variants {
        let name = remote
            .split(['?', '#'])
            .next()
            .unwrap_or("")
            .rsplit('/')
            .next()
            .unwrap_or("");
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        if let Some(found) = roots.iter().find_map(|r| find_file(r, name, 8)) {
            out.push((state, found));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Depth-limited search for a regular file called `name` that looks like an MP4.
fn find_file(root: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    let mut subdirs = Vec::new();
    for e in entries.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            subdirs.push(e.path());
        } else if ft.is_file() && e.file_name() == name && looks_like_mp4(&e.path()) {
            return Some(e.path());
        }
    }
    if depth == 0 {
        return None;
    }
    subdirs.into_iter().find_map(|d| find_file(&d, name, depth - 1))
}

fn looks_like_mp4(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 12];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head[4..8] == b"ftyp"
}

/// The generic animations bundled inside `/Applications/Muse.app`
/// (`Contents/Resources/Hatch*.mp4`, H.264 512x512 without alpha), as
/// `(file stem, path)`, e.g. `("HatchIdle", ...)`. These are not the user's
/// avatar videos and are not mapped to states here; that is up to the caller.
pub fn bundled_videos() -> Vec<(String, PathBuf)> {
    bundled_videos_in(Path::new("/Applications/Muse.app/Contents/Resources"))
}

fn bundled_videos_in(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let stem = path.file_stem()?.to_str()?.to_string();
            let is_mp4 = path.extension().is_some_and(|x| x.eq_ignore_ascii_case("mp4"));
            (is_mp4 && stem.starts_with("Hatch") && looks_like_mp4(&path)).then_some((stem, path))
        })
        .collect();
    out.sort();
    out
}

// ---------------------------------------------------------------- transcript

/// The transcript window: messages, reactions and when the file was written.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transcript {
    pub messages: Vec<EndoMessage>,
    /// Emoji for every message id in `messageIds` (empty when it has none).
    /// Ids outside the window are absent: their reactions are unknown, not removed.
    pub reactions: HashMap<String, Vec<String>>,
    /// `cachedAtMs`, when present.
    pub cached_at: Option<u64>,
}

/// The official app's main conversation, oldest first.
///
/// Returns an empty `Vec` when the file is missing or cannot be parsed. The
/// official app rewrites the file while it runs, so a read can land on a
/// half-written file; one retry is made after 150 ms. Callers that already
/// show a transcript should keep it when this returns empty.
///
/// Link cards become their links (see [`presentation_links`]). Other messages
/// whose content has no text (for example, assistant messages that only carry
/// a browser-task widget) and messages with other roles are skipped.
pub fn transcript() -> Transcript {
    let Some(dir) = durable_dir() else {
        return Transcript::default();
    };
    let path = dir.join(TRANSCRIPT);
    if !path.exists() {
        return Transcript::default();
    }
    match parse_transcript_file(&path) {
        Some(v) => v,
        None => {
            std::thread::sleep(Duration::from_millis(150));
            parse_transcript_file(&path).unwrap_or_default()
        }
    }
}

fn parse_transcript_file(path: &Path) -> Option<Transcript> {
    read_json(path).map(|v| Transcript {
        messages: parse_transcript(&v),
        reactions: parse_reactions(&v),
        cached_at: v.get("cachedAtMs").and_then(parse_time_ms),
    })
}

/// `reactions` for every id in `messageIds`; a missing key means no reactions.
/// An unexpected `reactions` shape yields nothing at all rather than "none".
fn parse_reactions(root: &Value) -> HashMap<String, Vec<String>> {
    let Some(ids) = root.get("messageIds").and_then(Value::as_array) else {
        return HashMap::new();
    };
    let map = match root.get("reactions") {
        Some(Value::Object(o)) => o,
        None | Some(Value::Null) => &serde_json::Map::new(),
        Some(_) => return HashMap::new(),
    };
    ids.iter()
        .filter_map(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(|id| {
            let emoji = match map.get(id) {
                Some(Value::Array(list)) => crate::backend::clean_emoji(list),
                _ => Vec::new(),
            };
            (id.to_string(), emoji)
        })
        .collect()
}

fn parse_transcript(root: &Value) -> Vec<EndoMessage> {
    let Some(by_id) = root.get("messagesById").and_then(Value::as_object) else {
        return Vec::new();
    };
    // Canonical order from messageIds; fall back to the map's order.
    let mut order: Vec<(&str, &Value)> = match root.get("messageIds").and_then(Value::as_array) {
        Some(ids) => ids
            .iter()
            .filter_map(|id| {
                let id = id.as_str()?;
                Some((id, by_id.get(id)?))
            })
            .collect(),
        None => by_id.iter().map(|(k, v)| (k.as_str(), v)).collect(),
    };
    if order.is_empty() && !by_id.is_empty() {
        order = by_id.iter().map(|(k, v)| (k.as_str(), v)).collect();
    }

    let mut seen = HashSet::new();
    let mut out: Vec<(u64, i64, usize, EndoMessage)> = Vec::new();
    for (idx, (key, m)) in order.into_iter().enumerate() {
        let Some(role) = m.get("role").and_then(Value::as_str).and_then(map_role) else {
            continue;
        };
        // A link card is a message of its own whose text is empty.
        let Some(text) = m
            .get("content")
            .and_then(extract_text)
            .or_else(|| m.get("presentations").and_then(presentation_links))
        else {
            continue;
        };
        let Some(at) = ["createdAt", "clientSentAt"]
            .iter()
            .find_map(|k| m.get(*k).and_then(parse_time_ms))
        else {
            continue;
        };
        let id = m
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(key)
            .to_string();
        if !seen.insert(id.clone()) {
            continue;
        }
        let seq = m.get("sortSeq").and_then(Value::as_i64).unwrap_or(i64::MAX);
        out.push((at, seq, idx, EndoMessage { id, role: role.to_string(), text, at }));
    }
    out.sort_by_key(|(at, seq, idx, _)| (*at, *seq, *idx));
    out.into_iter().map(|(.., m)| m).collect()
}

fn map_role(role: &str) -> Option<&'static str> {
    match role.to_ascii_lowercase().as_str() {
        "user" | "human" => Some("you"),
        "assistant" | "muse" | "model" | "bot" => Some("muse"),
        _ => None,
    }
}

/// The text of a `content` value: a string as is, the texts of an array's
/// elements joined by newlines, or an object's `text` / `content` / `value`.
/// `None` when nothing non-blank can be found.
fn extract_text(v: &Value) -> Option<String> {
    fn walk(v: &Value, depth: u32) -> Option<String> {
        if depth > 4 {
            return None;
        }
        match v {
            Value::String(s) => Some(s.clone()),
            Value::Array(items) => {
                let parts: Vec<String> = items
                    .iter()
                    .filter_map(|x| walk(x, depth + 1))
                    .filter(|s| !s.trim().is_empty())
                    .collect();
                (!parts.is_empty()).then(|| parts.join("\n"))
            }
            Value::Object(o) => ["text", "content", "value"]
                .iter()
                .find_map(|k| o.get(*k).and_then(|x| walk(x, depth + 1))),
            _ => None,
        }
    }
    walk(v, 0).filter(|s| !s.trim().is_empty())
}

/// The `external_link` presentations of a message as Markdown links, one per
/// paragraph: `[title](<url>)` when `displayText` is `[title](url)` for the
/// same URL, otherwise the bare `<url>`. Only http(s) URLs are kept, and each
/// once. `None` when there are none.
///
/// The official app shows these as link cards and keeps the URL out of the
/// message text (a card is a message of its own with empty `content`), so
/// without this the link disappears. Keys may be camelCase (cache) or
/// snake_case (reply stream).
pub fn presentation_links(v: &Value) -> Option<String> {
    let mut seen = HashSet::new();
    let lines: Vec<String> = v
        .as_array()?
        .iter()
        .filter(|p| p.get("kind").and_then(Value::as_str) == Some("external_link"))
        .filter_map(|p| {
            let url = p.get("data").and_then(|d| d.get("url")).and_then(Value::as_str).filter(|u| web_url(u))?;
            if !seen.insert(url) {
                return None;
            }
            let display = ["displayText", "display_text"].iter().find_map(|k| p.get(*k).and_then(Value::as_str));
            Some(match display.and_then(|d| markdown_title(d, url)) {
                Some(title) => format!("[{}](<{url}>)", escape_markdown(title)),
                None => format!("<{url}>"),
            })
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n\n"))
}

fn web_url(u: &str) -> bool {
    (u.starts_with("https://") || u.starts_with("http://"))
        && u.len() <= 2048
        && !u.chars().any(|c| c.is_whitespace() || c.is_control() || c == '<' || c == '>')
}

/// `title` from `[title](url)` (or `[title](<url>)`) whose target is `url`.
fn markdown_title<'a>(display: &'a str, url: &str) -> Option<&'a str> {
    let inner = display.trim().strip_prefix('[')?.strip_suffix(')')?;
    let (title, target) = inner.rsplit_once("](")?;
    let target = target.strip_prefix('<').and_then(|t| t.strip_suffix('>')).unwrap_or(target);
    let title = title.trim();
    (target == url && !title.is_empty()).then_some(title)
}

fn escape_markdown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '[' | ']' | '(' | ')' | '*' | '_' | '`' | '<' | '>' | '~') {
            out.push('\\');
        }
        out.push(if c.is_control() { ' ' } else { c });
    }
    out
}

/// Milliseconds since the Unix epoch from an ISO 8601 string
/// (`2026-11-29T05:19:44.544Z`, `+09:00` offsets, no fraction) or a number
/// (milliseconds, or seconds when it is below 1e11).
fn parse_time_ms(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => {
            let f = n.as_f64()?;
            if !f.is_finite() || f < 0.0 {
                return None;
            }
            Some(if f < 1e11 { (f * 1000.0) as u64 } else { f as u64 })
        }
        Value::String(s) => parse_iso_ms(s.trim()),
        _ => None,
    }
}

fn parse_iso_ms(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !(b[10] == b'T' || b[10] == b' ') {
        return None;
    }
    if b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let part = s.get(r)?;
        part.bytes().all(|c| c.is_ascii_digit()).then(|| part.parse().ok())?
    };
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    let mut rest = &s[19..];
    let mut ms = 0i64;
    if let Some(frac) = rest.strip_prefix('.') {
        let digits = frac.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let first3: String = frac[..digits].chars().chain("000".chars()).take(3).collect();
        ms = first3.parse().ok()?;
        rest = &frac[digits..];
    }
    let offset_min = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let hm = rest[1..].replace(':', "");
            if hm.len() != 4 || !hm.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            sign * (hm[0..2].parse::<i64>().ok()? * 60 + hm[2..4].parse::<i64>().ok()?)
        }
    };
    let days = days_from_civil(y, mo, d);
    let secs = days * 86_400 + h * 3600 + mi * 60 + sec - offset_min * 60;
    let total = secs.checked_mul(1000)?.checked_add(ms)?;
    u64::try_from(total).ok()
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

// ---------------------------------------------------------------- watch

/// Calls `on_change` on a background thread whenever one of the three cache
/// files changes (modification time or size), checking every
/// [`WATCH_INTERVAL`]. A file appearing or disappearing also counts as a
/// change. Nothing is reported for the state at start. Runs for the life of
/// the process.
///
/// Polling `stat` on three files every 2 s was chosen over a file-system event
/// crate: no new dependency, it keeps working when the directory does not exist
/// yet or when the official app replaces a file instead of writing it in place,
/// and the cost while idle is three `stat` calls every 2 s.
pub fn watch(on_change: impl Fn(Kind) + Send + 'static) {
    let Some(dir) = durable_dir() else { return };
    // Nobody sets the flag: the watcher lives as long as the app.
    let stop = Arc::new(AtomicBool::new(false));
    // If the thread cannot be created, there is simply no watching.
    let _ = spawn_watch(dir, WATCH_INTERVAL, stop, on_change);
}

type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let md = fs::metadata(path).ok()?;
    Some((md.modified().ok()?, md.len()))
}

fn spawn_watch(
    dir: PathBuf,
    interval: Duration,
    stop: Arc<AtomicBool>,
    on_change: impl Fn(Kind) + Send + 'static,
) -> Option<std::thread::JoinHandle<()>> {
    // Snapshot before spawning so a change right after `watch` returns is seen.
    let mut last: Vec<Stamp> = Kind::ALL.iter().map(|k| stamp(&dir.join(k.file()))).collect();
    std::thread::Builder::new()
        .name("endo-watch".into())
        .spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(interval);
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                for (i, kind) in Kind::ALL.iter().enumerate() {
                    let now = stamp(&dir.join(kind.file()));
                    if now != last[i] {
                        last[i] = now;
                        on_change(*kind);
                    }
                }
            }
        })
        .ok()
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;

    /// A fresh, empty directory under the system temp dir.
    fn tmpdir(tag: &str) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "endo-test-{}-{}-{}",
            std::process::id(),
            tag,
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(dir: &Path, name: &str, body: &str) {
        fs::write(dir.join(name), body).unwrap();
    }

    /// 1x1 PNG made up for the tests.
    const PNG_1X1: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0, 1, 0, 0, 0,
        1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89,
    ];

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn avatar_reads_png_and_webp() {
        let d = tmpdir("avatar");
        write(&d, AVATAR_IMAGE, &json!({"host": "h", "path": "p", "type": "image/jpeg", "base64": b64(PNG_1X1)}).to_string());
        let (mime, bytes) = avatar_in(&d).unwrap();
        assert_eq!(mime, "image/png", "MIME comes from the bytes, not the type field");
        assert_eq!(bytes, PNG_1X1);

        let mut webp = b"RIFF\x10\0\0\0WEBPVP8 ".to_vec();
        webp.extend_from_slice(&[0; 8]);
        write(&d, AVATAR_IMAGE, &json!({"base64": format!("data:image/webp;base64,{}", b64(&webp))}).to_string());
        assert_eq!(avatar_in(&d).unwrap().0, "image/webp");
    }

    #[test]
    fn avatar_none_when_missing_or_malformed() {
        let d = tmpdir("avatar-bad");
        assert!(avatar_in(&d).is_none(), "missing file");
        write(&d, AVATAR_IMAGE, "{not json");
        assert!(avatar_in(&d).is_none(), "broken JSON");
        write(&d, AVATAR_IMAGE, r#"{"base64": 42}"#);
        assert!(avatar_in(&d).is_none(), "base64 not a string");
        write(&d, AVATAR_IMAGE, r#"{"base64": "!!!not base64!!!"}"#);
        assert!(avatar_in(&d).is_none(), "undecodable");
        write(&d, AVATAR_IMAGE, &json!({"base64": b64(b"plain text, not an image")}).to_string());
        assert!(avatar_in(&d).is_none(), "not an image");
        write(&d, AVATAR_IMAGE, "[]");
        assert!(avatar_in(&d).is_none(), "array root");
    }

    fn fake_manifest(d: &Path) {
        write(
            d,
            AVATAR_MANIFEST,
            &json!({"payload": {"name": "Fake", "avatarInfo": {"video_variants": {
                "idle": "a/b/idle-fake.mp4",
                "working": "a/b/working-fake.mp4?x=1",
                "connecting": "a/b/connecting-fake.mp4",
                "bad": 7
            }}}})
            .to_string(),
        );
    }

    #[test]
    fn videos_only_returns_local_mp4_files() {
        let d = tmpdir("videos");
        fake_manifest(&d);
        let root = tmpdir("videos-root");
        fs::create_dir_all(root.join("x/y")).unwrap();
        let mut mp4 = vec![0, 0, 0, 0x18];
        mp4.extend_from_slice(b"ftypisom\0\0\0\0");
        fs::write(root.join("x/y/idle-fake.mp4"), &mp4).unwrap();
        fs::write(root.join("x/working-fake.mp4"), &mp4).unwrap();
        fs::write(root.join("connecting-fake.mp4"), b"not a video at all").unwrap();

        let got = videos_in(&d, &[tmpdir("videos-empty"), root.clone()]);
        assert_eq!(
            got,
            vec![
                ("idle".to_string(), root.join("x/y/idle-fake.mp4")),
                ("working".to_string(), root.join("x/working-fake.mp4")),
            ]
        );
    }

    #[test]
    fn videos_empty_when_manifest_missing_or_odd() {
        let d = tmpdir("videos-bad");
        let roots = [d.clone()];
        assert!(videos_in(&d, &roots).is_empty(), "missing manifest");
        write(&d, AVATAR_MANIFEST, r#"{"payload": {"avatarInfo": {"video_variants": ["idle"]}}}"#);
        assert!(videos_in(&d, &roots).is_empty(), "variants is an array");
        write(&d, AVATAR_MANIFEST, "garbage");
        assert!(videos_in(&d, &roots).is_empty(), "broken JSON");
        fake_manifest(&d);
        assert!(videos_in(&d, &[d.join("nope")]).is_empty(), "no local files");
    }

    #[test]
    fn bundled_videos_lists_hatch_mp4s() {
        let d = tmpdir("bundle");
        let mut mp4 = vec![0, 0, 0, 0x18];
        mp4.extend_from_slice(b"ftypisom");
        fs::write(d.join("HatchIdle.mp4"), &mp4).unwrap();
        fs::write(d.join("HatchFake.mp4"), b"nope").unwrap();
        fs::write(d.join("Other.mp4"), &mp4).unwrap();
        fs::write(d.join("HatchMicOn.m4a"), &mp4).unwrap();
        assert_eq!(bundled_videos_in(&d), vec![("HatchIdle".to_string(), d.join("HatchIdle.mp4"))]);
        assert!(bundled_videos_in(&d.join("missing")).is_empty());
    }

    #[test]
    fn transcript_orders_maps_roles_and_extracts_text() {
        let v = json!({
            "messageIds": ["m3", "m1", "m2", "m4", "m5", "m6", "missing", "m7", "m1"],
            "messagesById": {
                "m1": {"id": "m1", "role": "user", "content": "hello", "createdAt": "2026-01-02T03:04:05.006Z", "sortSeq": 1},
                "m2": {"id": "m2", "role": "assistant", "content": [{"type": "text", "text": "part one"}, {"type": "image"}, "part two"], "createdAt": "2026-01-02T03:04:06.000Z"},
                "m3": {"id": "m3", "role": "assistant", "content": {"text": "object text"}, "createdAt": 1767323047000u64},
                "m4": {"id": "m4", "role": "assistant", "content": "", "createdAt": "2026-01-02T03:04:08.000Z", "widgets": [{"kind": "html"}]},
                "m5": {"id": "m5", "role": "system", "content": "ignored", "createdAt": "2026-01-02T03:04:09.000Z"},
                "m6": {"id": "m6", "role": "user", "content": {"kind": "no text here"}, "createdAt": "2026-01-02T03:04:10.000Z"},
                "m7": {"role": "user", "content": "no time"}
            }
        });
        let got = parse_transcript(&v);
        let summary: Vec<(&str, &str, &str, u64)> =
            got.iter().map(|m| (m.id.as_str(), m.role.as_str(), m.text.as_str(), m.at)).collect();
        assert_eq!(
            summary,
            vec![
                ("m1", "you", "hello", 1767323045006),
                ("m2", "muse", "part one\npart two", 1767323046000),
                ("m3", "muse", "object text", 1767323047000),
            ]
        );
    }

    /// The shape of a link card in the official app's cache (seen 2026-12-02,
    /// contents replaced): a separate assistant message with empty `content`,
    /// `presentationCarrier: true` and one `external_link` presentation.
    fn link_card(id: &str, display: &str, url: &str) -> Value {
        json!({
            "id": id, "messageId": id, "role": "assistant", "content": "",
            "createdAt": "2026-12-02T02:15:25.885Z", "presentationCarrier": true,
            "isTextStreaming": false, "sortSeq": 24166, "sortSeqSource": "canonical",
            "presentations": [{
                "presentationId": "widget-00000000-0000-0000-0000-000000000000",
                "kind": "external_link", "presentationMessageId": id, "hostMessageId": id,
                "displayText": display, "replyToText": display,
                "state": {"version": 0, "data": {}}, "fromHistory": true,
                "data": {"url": url}, "createdAt": "2026-12-02T02:15:25.885Z"
            }]
        })
    }

    #[test]
    fn transcript_keeps_link_cards_as_links() {
        let v = json!({
            "messageIds": ["host", "card", "bare", "browser"],
            "messagesById": {
                "host": {"id": "host", "role": "assistant", "content": "これだね：\n\n", "createdAt": "2026-12-02T02:15:25.329Z"},
                "card": link_card("card", "[Someone (@someone) on X](https://x.com/someone/status/1)", "https://x.com/someone/status/1"),
                "bare": link_card("bare", "", "https://example.com/a_(b)"),
                "browser": {"id": "browser", "role": "assistant", "content": "", "presentationCarrier": true,
                    "createdAt": "2026-12-02T02:15:27.000Z", "widgets": [{"kind": "browser_task", "data": {}}]}
            }
        });
        let texts: Vec<(String, String)> = parse_transcript(&v).into_iter().map(|m| (m.id, m.text)).collect();
        assert_eq!(
            texts,
            vec![
                ("host".to_string(), "これだね：\n\n".to_string()),
                ("card".to_string(), "[Someone \\(@someone\\) on X](<https://x.com/someone/status/1>)".to_string()),
                ("bare".to_string(), "<https://example.com/a_(b)>".to_string()),
            ]
        );
    }

    #[test]
    fn presentation_links_only_take_web_urls() {
        let item = |kind: &str, url: &str, display: &str| {
            json!({"kind": kind, "data": {"url": url}, "displayText": display})
        };
        assert_eq!(presentation_links(&json!([item("external_link", "javascript:alert(1)", "[x](javascript:alert(1))")])), None);
        assert_eq!(presentation_links(&json!([item("external_link", "https://a.example/x y", "")])), None);
        assert_eq!(presentation_links(&json!([item("browser_task", "https://a.example/", "")])), None);
        assert_eq!(presentation_links(&json!({"kind": "external_link"})), None);
        // A title whose link points elsewhere is not trusted: the URL itself is shown.
        assert_eq!(
            presentation_links(&json!([item("external_link", "https://a.example/", "[t](https://b.example/)")])).as_deref(),
            Some("<https://a.example/>")
        );
        // snake_case keys (the reply stream's spelling) and duplicates.
        assert_eq!(
            presentation_links(&json!([
                {"kind": "external_link", "data": {"url": "https://a.example/"}, "display_text": "[A [1]](https://a.example/)"},
                item("external_link", "https://a.example/", "")
            ]))
            .as_deref(),
            Some("[A \\[1\\]](<https://a.example/>)")
        );
    }

    #[test]
    fn transcript_falls_back_to_map_order_and_key_as_id() {
        let v = json!({"messagesById": {
            "k2": {"role": "assistant", "content": "b", "createdAt": "2026-01-02T00:00:02Z"},
            "k1": {"role": "user", "content": "a", "createdAt": "2026-01-02T00:00:01Z"}
        }});
        let ids: Vec<String> = parse_transcript(&v).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, vec!["k1", "k2"]);
    }

    #[test]
    fn transcript_empty_when_shape_is_wrong() {
        for v in [json!(null), json!([]), json!({}), json!({"messagesById": []}), json!({"messagesById": {"a": 1}})] {
            assert!(parse_transcript(&v).is_empty(), "{v}");
        }
        let d = tmpdir("transcript-bad");
        write(&d, TRANSCRIPT, "{\"messagesById\": {");
        assert!(parse_transcript_file(&d.join(TRANSCRIPT)).is_none(), "half-written file");
        assert!(parse_transcript_file(&d.join("missing.json")).is_none());
    }

    #[test]
    fn transcript_file_reads_reactions_for_the_window() {
        let d = tmpdir("reactions");
        write(
            &d,
            TRANSCRIPT,
            &json!({
                "cachedAtMs": 1796115434664u64,
                "messageIds": ["a", "b", "c"],
                "messagesById": {"a": {"role": "user", "content": "いいね", "createdAt": "2026-12-01T08:57:08.003Z"}},
                "reactions": {"a": ["👍"], "c": ["🎉", 3, ""], "outside": ["👀"]}
            })
            .to_string(),
        );
        let t = parse_transcript_file(&d.join(TRANSCRIPT)).unwrap();
        assert_eq!(t.cached_at, Some(1796115434664));
        assert_eq!(t.messages.len(), 1);
        let mut got: Vec<_> = t.reactions.into_iter().collect();
        got.sort();
        assert_eq!(
            got,
            vec![("a".into(), vec!["👍".to_string()]), ("b".into(), vec![]), ("c".into(), vec!["🎉".to_string()])],
            "ids in the window only; b has none"
        );
        assert!(parse_reactions(&json!({"messageIds": ["a"], "reactions": [1]})).is_empty(), "odd shape: unknown, not none");
        assert_eq!(parse_reactions(&json!({"messageIds": ["a"]})).get("a"), Some(&vec![]), "no reactions key at all");
    }

    #[test]
    fn iso_times() {
        let t = |s: &str| parse_iso_ms(s);
        assert_eq!(t("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(t("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(t("2000-02-29T12:00:00.5Z"), Some(951_825_600_500), "leap day, short fraction");
        assert_eq!(t("2024-03-01T00:00:00.000Z"), Some(1_709_251_200_000), "month after a leap February");
        assert_eq!(t("2026-11-29T09:00:00.123+09:00"), t("2026-11-29T00:00:00.123Z"));
        assert_eq!(t("2026-11-28T19:00:00-0500"), t("2026-11-29T00:00:00Z"));
        assert_eq!(t("2026-12-31T23:59:59.999999Z"), Some(1_798_761_599_999), "microseconds truncated");
        for bad in ["", "2026-11-29", "2026-13-01T00:00:00Z", "2026-11-29T25:00:00Z", "2026-11-29T00:00:00.Z", "2026-11-29T00:00:00X", "1960-01-01T00:00:00Z", "２０２６-11-29T00:00:00Z"] {
            assert_eq!(t(bad), None, "{bad}");
        }
        assert_eq!(parse_time_ms(&json!(1_767_323_047)), Some(1_767_323_047_000), "seconds");
        assert_eq!(parse_time_ms(&json!(1_767_323_047_123u64)), Some(1_767_323_047_123), "milliseconds");
        assert_eq!(parse_time_ms(&json!(-1)), None);
        assert_eq!(parse_time_ms(&json!(true)), None);
    }

    #[test]
    fn watch_reports_each_changed_file() {
        let d = tmpdir("watch");
        write(&d, TRANSCRIPT, "{}");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let sink = Arc::clone(&seen);
        let h = spawn_watch(d.clone(), Duration::from_millis(30), Arc::clone(&stop), move |k| {
            sink.lock().unwrap().push(k)
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(seen.lock().unwrap().is_empty(), "no event for the initial state");

        write(&d, TRANSCRIPT, "{\"longer\": true}");
        write(&d, AVATAR_IMAGE, "{}");
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while seen.lock().unwrap().len() < 2 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        stop.store(true, Ordering::Relaxed);
        h.join().unwrap();
        let mut got = seen.lock().unwrap().clone();
        got.sort_by_key(|k| *k as u8);
        // A poll can land between the truncate and the write of fs::write and
        // report the same file twice; that is harmless, so compare the kinds.
        got.dedup();
        assert_eq!(got, vec![Kind::Avatar, Kind::Transcript]);
    }

    #[test]
    fn watch_survives_missing_dir() {
        let d = tmpdir("watch-missing").join("does-not-exist");
        let stop = Arc::new(AtomicBool::new(false));
        let h = spawn_watch(d.clone(), Duration::from_millis(20), Arc::clone(&stop), |_| {}).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        stop.store(true, Ordering::Relaxed);
        h.join().unwrap();
    }
}
