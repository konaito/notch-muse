//! Runs the Muse gadget (the vendored muse-gadget-macos in `gadget/`) as a child
//! process, keeps it alive, and turns its loopback preview API into snapshots
//! for the notch UI. Until a pairing exists it drives the first-run setup:
//! SDK token (Keychain), disclosure, then `muse-mac pair`.
//!
//! The per-launch preview token is read from the child's stdout and kept only
//! in this process's memory. It is never logged, written to disk or sent to
//! the webview. The SDK token goes from the Keychain to the child's stdin and
//! nowhere else. Conversation history is saved to the app's own data directory.

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

const MAX_HISTORY: usize = 2000;
const POLL_INTERVAL: Duration = Duration::from_millis(400);
const DISPLAY_NAME: &str = "NotchMuse";
/// What the pairing child prints once it is advertising.
const ADD_DEVICE_PREFIX: &str = "In Muse: Settings > Devices > Add Device > ";

/// Where the gadget runtime lives and which pairing and Keychain item it uses.
#[derive(Clone, Debug)]
pub struct GadgetConfig {
    /// Holds `.venv/bin/muse-mac` and `Muse Mac Gadget.app` (scripts/install.sh).
    pub dir: PathBuf,
    /// The gadget's pairing state (`--state-dir`). Only file existence is checked here.
    pub state_dir: PathBuf,
    pub keychain_service: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    /// Read the official Muse app's local cache (avatar, transcript) and bundled videos.
    #[serde(default)]
    pub official_app_data: bool,
}

impl Settings {
    /// No settings file yet: the official app's data stays off until the user turns it on.
    pub fn load(data_dir: &Path) -> Self {
        fs::read(data_dir.join("settings.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Settings { official_app_data: false })
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Message {
    /// "<backend run id>:<message id>"; ids restart with every backend launch.
    pub key: String,
    pub role: String,
    pub text: String,
    pub status: String,
    pub at: u64,
    #[serde(default)]
    pub mine: Option<bool>,
    #[serde(default)]
    pub channel: Option<String>,
    /// Muse's own message id, when known: the same reply from the stream and
    /// from the official app's transcript is one message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    /// Muse's emoji reactions to this message. Never stored in the history:
    /// [`conversation`] fills it from the reaction maps on the way out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<String>,
}

/// The emoji on one message and when that set was observed (Unix ms).
/// An empty `emoji` means "no reactions" and still counts as an observation,
/// so a removal seen later wins over an older set.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Reaction {
    pub emoji: Vec<String>,
    pub at: u64,
}

/// Reactions by Muse's message id.
pub type Reactions = HashMap<String, Reaction>;

/// Stream reactions kept across launches; the oldest are dropped beyond this.
pub const MAX_REACTIONS: usize = 500;
const MAX_EMOJI_PER_MESSAGE: usize = 20;
const MAX_EMOJI_BYTES: usize = 32;

#[derive(Serialize, Deserialize, Default)]
struct HistoryFile {
    version: u32,
    messages: Vec<Message>,
    /// Reactions from the gadget's stream.
    #[serde(default)]
    reactions: Reactions,
    /// Reactions read from the official app's cache. Saved because the cache
    /// only holds a recent window of the conversation.
    #[serde(default)]
    endo_reactions: Reactions,
}

/// The saved history and reactions in `data_dir`; empty when missing or unreadable.
fn load_saved(data_dir: &Path) -> HistoryFile {
    fs::read(data_dir.join("history.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<HistoryFile>(&b).ok())
        .unwrap_or_default()
}

/// Sets the reactions of the cache's window (`endo::Transcript::reactions`),
/// observed at `at`. Ids outside the window keep what was read before.
/// Returns true if anything changed.
pub fn merge_endo_reactions(map: &mut Reactions, window: HashMap<String, Vec<String>>, at: u64) -> bool {
    let mut changed = false;
    for (id, emoji) in window {
        if map.get(&id).is_some_and(|r| r.emoji == emoji) {
            continue;
        }
        map.insert(id, Reaction { emoji, at });
        changed = true;
    }
    drop_oldest(map);
    changed
}

fn drop_oldest(map: &mut Reactions) {
    if map.len() > MAX_REACTIONS {
        let mut by_age: Vec<(u64, String)> = map.iter().map(|(k, r)| (r.at, k.clone())).collect();
        by_age.sort();
        for (_, k) in by_age.into_iter().take(map.len() - MAX_REACTIONS) {
            map.remove(&k);
        }
    }
}

/// Emoji that look like emoji: short non-blank strings, at most a handful.
pub fn clean_emoji<'a>(items: impl IntoIterator<Item = &'a Value>) -> Vec<String> {
    items
        .into_iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|e| !e.is_empty() && e.len() <= MAX_EMOJI_BYTES)
        .take(MAX_EMOJI_PER_MESSAGE)
        .map(str::to_string)
        .collect()
}

/// Folds the gadget's `/chat` `reactions` object (`{ message id: { emoji, at } }`)
/// into `map`. An entry replaces the stored one only when it is newer, so a
/// restarted gadget cannot undo what was seen before. Returns true if anything changed.
pub fn merge_stream_reactions(map: &mut Reactions, incoming: &Value) -> bool {
    let Some(obj) = incoming.as_object() else { return false };
    let mut changed = false;
    for (id, raw) in obj {
        let (Some(list), Some(at)) = (raw.get("emoji").and_then(Value::as_array), raw.get("at").and_then(Value::as_u64)) else {
            continue;
        };
        if id.is_empty() || id.len() > 128 || map.get(id).is_some_and(|r| r.at >= at) {
            continue;
        }
        map.insert(id.clone(), Reaction { emoji: clean_emoji(list), at });
        changed = true;
    }
    drop_oldest(map);
    changed
}

/// One map from the official app's cache and the gadget's stream: per message,
/// the more recently observed set wins (the stream on a tie).
pub fn resolve_reactions(endo: &Reactions, stream: &Reactions) -> Reactions {
    let mut out = endo.clone();
    for (id, r) in stream {
        if out.get(id).is_none_or(|e| r.at >= e.at) {
            out.insert(id.clone(), r.clone());
        }
    }
    out
}

/// Parses `Preview: http://127.0.0.1:<port>/#k=<token>` from the gadget's stdout.
pub fn parse_preview_line(line: &str) -> Option<(u16, String)> {
    let rest = line.trim().strip_prefix("Preview: http://127.0.0.1:")?;
    let (port, rest) = rest.split_once('/')?;
    let port: u16 = port.parse().ok()?;
    let token = rest.strip_prefix("#k=")?;
    if token.is_empty() || !token.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    Some((port, token.to_string()))
}

/// Folds one /chat snapshot into the saved history. Returns true if anything changed.
pub fn merge_messages(history: &mut Vec<Message>, index: &mut HashMap<String, usize>, run_id: u64, incoming: &[Value]) -> bool {
    let mut changed = false;
    for raw in incoming {
        let Some(id) = raw.get("id").and_then(Value::as_u64) else { continue };
        let role = raw.get("role").and_then(Value::as_str).unwrap_or("");
        if role != "you" && role != "muse" {
            continue;
        }
        let message = Message {
            key: format!("{run_id}:{id}"),
            role: role.to_string(),
            text: match raw.get("status").and_then(Value::as_str) {
                // Links go after the text, so adding them mid-stream would make the
                // page redraw the whole reply on every chunk.
                Some("streaming") => raw.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
                _ => text_with_links(raw.get("text").and_then(Value::as_str).unwrap_or(""), raw.get("presentations")),
            },
            status: raw.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
            at: raw.get("at").and_then(Value::as_u64).unwrap_or_else(now_ms),
            mine: raw.get("mine").and_then(Value::as_bool),
            channel: raw.get("channel").and_then(Value::as_str).map(str::to_string),
            server_id: raw.get("server_id").and_then(Value::as_str).map(str::to_string),
            reactions: Vec::new(),
        };
        if is_empty_reply(&message) {
            // Not a bubble: the owner message of a link card that has not arrived,
            // or a reply that ended with nothing. One already kept leaves.
            if let Some(i) = index.get(&message.key).copied() {
                history.remove(i);
                rebuild_index(history, index);
                changed = true;
            }
            continue;
        }
        match index.get(&message.key) {
            Some(&i) => {
                if history[i] != message {
                    history[i] = message;
                    changed = true;
                }
            }
            None => {
                index.insert(message.key.clone(), history.len());
                history.push(message);
                changed = true;
            }
        }
    }
    if history.len() > MAX_HISTORY {
        let drop = history.len() - MAX_HISTORY;
        history.drain(..drop);
        rebuild_index(history, index);
    }
    changed
}

/// A reply's text followed by its link cards' links, except links whose URL
/// the text already has. Muse's app shows these cards in place of the URL, so
/// the text alone can end where the link was ("これだね：").
fn text_with_links(text: &str, presentations: Option<&Value>) -> String {
    let missing: Vec<Value> = presentations
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|p| {
            p.get("data").and_then(|d| d.get("url")).and_then(Value::as_str).is_none_or(|url| !text.contains(url))
        })
        .cloned()
        .collect();
    match crate::endo::presentation_links(&Value::Array(missing)) {
        Some(links) if text.trim().is_empty() => links,
        Some(links) => format!("{}\n\n{links}", text.trim_end()),
        None => text.to_string(),
    }
}

/// A finished Muse reply with neither text nor links.
fn is_empty_reply(m: &Message) -> bool {
    m.role == "muse" && m.status != "streaming" && m.text.trim().is_empty()
}

/// The URLs of a message that is nothing but links in the form
/// [`crate::endo::presentation_links`] writes (`<url>` or `[title](<url>)`).
fn link_only_urls(text: &str) -> Option<Vec<&str>> {
    let urls: Vec<&str> = text
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| {
            let url = match p.strip_prefix('[') {
                Some(rest) => rest.rsplit_once("](<")?.1.strip_suffix(">)")?,
                None => p.strip_prefix('<')?.strip_suffix('>')?,
            };
            (url.starts_with("https://") || url.starts_with("http://")).then_some(url)
        })
        .collect::<Option<_>>()?;
    (!urls.is_empty()).then_some(urls)
}

fn rebuild_index(history: &[Message], index: &mut HashMap<String, usize>) {
    index.clear();
    for (i, m) in history.iter().enumerate() {
        index.insert(m.key.clone(), i);
    }
}

const ENDO_PREFIX: &str = "endo:";
/// A turn NotchMuse sent and the same turn in the official app's transcript are one message.
const SAME_TURN_WINDOW_MS: u64 = 10 * 60 * 1000;

/// Upserts the official app's transcript into the history under "endo:<id>" keys.
pub fn merge_endo(history: &mut Vec<Message>, index: &mut HashMap<String, usize>, incoming: &[crate::endo::EndoMessage]) -> bool {
    let mut changed = false;
    for m in incoming {
        let message = Message {
            key: format!("{ENDO_PREFIX}{}", m.id),
            role: m.role.clone(),
            text: m.text.clone(),
            status: "done".into(),
            at: m.at,
            mine: None,
            channel: Some("muse_app".into()),
            // In the transcript, `id` is the messageId (checked: equal for every message).
            server_id: Some(m.id.clone()),
            reactions: Vec::new(),
        };
        match index.get(&message.key) {
            Some(&i) if history[i] == message => {}
            Some(&i) => {
                history[i] = message;
                changed = true;
            }
            None => {
                index.insert(message.key.clone(), history.len());
                history.push(message);
                changed = true;
            }
        }
    }
    changed
}

/// The last `limit` messages in time order, without transcript copies of turns
/// that NotchMuse itself already has: same messageId, or (for turns typed here,
/// whose server id the gadget never learns) same role and text close in time.
///
/// Each message carries its reactions from `reactions`. A turn typed here has no
/// server id of its own, so it uses the id of the transcript copy it replaced
/// (the copy nearest in time, when several have the same text).
pub fn conversation(history: &[Message], reactions: &Reactions, limit: usize) -> Vec<Message> {
    let norm = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let local: Vec<(&Message, String)> =
        history.iter().filter(|m| !m.key.starts_with(ENDO_PREFIX)).map(|m| (m, norm(&m.text))).collect();
    let ids: HashSet<&str> = local.iter().filter_map(|(m, _)| m.server_id.as_deref()).collect();
    // Local key -> (time distance, server id of the transcript copy it replaced).
    let mut alias: HashMap<&str, (u64, &str)> = HashMap::new();
    let mut out: Vec<Message> = Vec::new();
    for m in history {
        if m.key.starts_with(ENDO_PREFIX) {
            if m.server_id.as_deref().is_some_and(|id| ids.contains(id)) {
                continue;
            }
            // A link card of the official app whose links the reply it came with
            // (the nearest reply here in time) already shows. An earlier reply that
            // happens to have the same URL does not count.
            if let Some(urls) = link_only_urls(&m.text) {
                let nearest = local
                    .iter()
                    .filter(|(l, _)| l.role == m.role && l.at.abs_diff(m.at) <= SAME_TURN_WINDOW_MS)
                    .min_by_key(|(l, _)| l.at.abs_diff(m.at));
                if nearest.is_some_and(|(l, _)| urls.iter().all(|u| l.text.contains(u))) {
                    continue;
                }
            }
            let text = norm(&m.text);
            let twin = local
                .iter()
                .filter(|(l, t)| l.role == m.role && *t == text && l.at.abs_diff(m.at) <= SAME_TURN_WINDOW_MS)
                .min_by_key(|(l, _)| l.at.abs_diff(m.at));
            if let Some((l, _)) = twin {
                if let (None, Some(id)) = (&l.server_id, m.server_id.as_deref()) {
                    let d = l.at.abs_diff(m.at);
                    if alias.get(l.key.as_str()).is_none_or(|(best, _)| d < *best) {
                        alias.insert(l.key.as_str(), (d, id));
                    }
                }
                continue;
            }
        }
        out.push(m.clone());
    }
    for m in &mut out {
        let id = m.server_id.as_deref().or_else(|| alias.get(m.key.as_str()).map(|(_, id)| *id));
        if let Some(r) = id.and_then(|id| reactions.get(id)) {
            m.reactions = r.emoji.clone();
        }
    }
    out.sort_by_key(|m| m.at);
    let start = out.len().saturating_sub(limit);
    out.split_off(start)
}

/// Messages left mid-flight by a previous run can no longer change. Replies
/// that ended empty (saved by older versions) are dropped.
pub fn settle_loaded(history: &mut Vec<Message>) {
    for m in history.iter_mut() {
        match m.status.as_str() {
            "streaming" => m.status = "done".into(),
            "sending" => m.status = "unknown".into(),
            _ => {}
        }
    }
    history.retain(|m| !is_empty_reply(m));
}

struct Inner {
    /// Muse's avatar from the official app's cache, as a data URL.
    endo_avatar: Option<String>,
    /// Muse's state videos bundled with the official app, by state name.
    endo_videos: Vec<(String, String)>,
    port: Option<u16>,
    token: Option<String>,
    run_id: u64,
    child_pid: Option<u32>,
    backend: String,
    state: Value,
    activity: String,
    /// When `activity` last changed; a stale activity text is not "thinking".
    activity_at: u64,
    /// Last `agent.status` activity code (a short label such as "online").
    activity_code: Option<String>,
    /// Pending approvals in the last `approvals.snapshot`, when one arrived.
    pending_approvals: Option<i64>,
    /// The pending approvals themselves (title, app, expiry), for the panel's list.
    approvals: Vec<Approval>,
    history: Vec<Message>,
    index: HashMap<String, usize>,
    history_dirty: bool,
    /// Reactions read from the official app's cache (saved with the history).
    endo_reactions: Reactions,
    /// Reactions from the gadget's `reactions.updated` events (saved with the history).
    stream_reactions: Reactions,
    image_revision: i64,
    image: Option<String>,
    dev_send: Option<String>,
    last_emitted: String,
    settings: Settings,
    setup: Setup,
}

#[derive(Default)]
struct Setup {
    has_token: bool,
    paired: bool,
    /// Public BLE discovery name, shown under Add Device in the phone app.
    gadget_name: Option<String>,
    /// Set by the UI: advertisement mode to start `pair` with.
    requested: Option<String>,
    /// The pair child is running.
    pairing: bool,
    pairing_started_at: u64,
    error: Option<String>,
}

pub struct Backend {
    inner: Mutex<Inner>,
    endo_avatar_dirty: AtomicBool,
    endo_transcript_dirty: AtomicBool,
    quitting: AtomicBool,
    gadget: GadgetConfig,
    data_dir: PathBuf,
    http: reqwest::blocking::Client,
}

impl Backend {
    pub fn new(gadget: GadgetConfig, data_dir: PathBuf, dev_send: Option<String>) -> Arc<Self> {
        let _ = fs::create_dir_all(&data_dir);
        let _ = fs::set_permissions(&data_dir, fs::Permissions::from_mode(0o700));
        let saved = load_saved(&data_dir);
        let (mut history, stream_reactions, endo_reactions) = (saved.messages, saved.reactions, saved.endo_reactions);
        settle_loaded(&mut history);
        let mut index = HashMap::new();
        rebuild_index(&history, &mut index);
        let image = fs::read(data_dir.join("avatar.png")).ok().map(|b| png_data_url(&b));
        let settings = Settings::load(&data_dir);
        let setup = Setup {
            has_token: crate::keychain::get(&gadget.keychain_service).is_some(),
            paired: gadget.state_dir.join("pairing.json").is_file(),
            ..Setup::default()
        };
        Arc::new(Self {
            inner: Mutex::new(Inner {
                endo_avatar: None,
                endo_videos: Vec::new(),
                port: None,
                token: None,
                run_id: 0,
                child_pid: None,
                backend: "starting".into(),
                state: json!({}),
                activity: String::new(),
                activity_at: 0,
                activity_code: None,
                pending_approvals: None,
                approvals: Vec::new(),
                history,
                index,
                history_dirty: false,
                endo_reactions,
                stream_reactions,
                image_revision: 0,
                image,
                dev_send,
                last_emitted: String::new(),
                settings,
                setup,
            }),
            quitting: AtomicBool::new(false),
            endo_avatar_dirty: AtomicBool::new(true),
            endo_transcript_dirty: AtomicBool::new(true),
            gadget,
            data_dir,
            http: reqwest::blocking::Client::builder().timeout(Duration::from_secs(5)).build().expect("http client"),
        })
    }

    pub fn start(self: &Arc<Self>, app: AppHandle) {
        let me = self.clone();
        crate::endo::watch(move |kind| match kind {
            crate::endo::Kind::Avatar | crate::endo::Kind::Manifest => me.endo_avatar_dirty.store(true, Ordering::SeqCst),
            crate::endo::Kind::Transcript => me.endo_transcript_dirty.store(true, Ordering::SeqCst),
        });
        let me = self.clone();
        thread::spawn(move || me.supervise());
        let me = self.clone();
        thread::spawn(move || me.poll(app));
    }

    fn set_backend(&self, status: &str) {
        self.inner.lock().unwrap().backend = status.to_string();
    }

    fn pidfile(&self) -> PathBuf {
        self.data_dir.join("gadget.pid")
    }

    fn exe(&self) -> PathBuf {
        self.gadget.dir.join(".venv/bin/muse-mac")
    }

    fn pairing_exists(&self) -> bool {
        self.gadget.state_dir.join("pairing.json").is_file()
    }

    /// The discovery name is public (it is advertised over BLE); reading it creates
    /// the gadget identity in the state directory if there is none yet.
    fn read_gadget_name(&self) -> Option<String> {
        let out = Command::new(self.exe())
            .arg("identity")
            .arg("--state-dir")
            .arg(&self.gadget.state_dir)
            .current_dir(&self.gadget.dir)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        parse_identity(&String::from_utf8_lossy(&out.stdout))
    }

    /// Keeps exactly one gadget process for this pairing alive. Without a pairing,
    /// waits for the UI to ask for one and then runs `pair`, which continues into
    /// the live session in the same process when the phone confirms.
    fn supervise(self: Arc<Self>) {
        let mut failures: u32 = 0;
        while !self.quitting.load(Ordering::SeqCst) {
            self.stop_orphan();
            let exe = self.exe();
            if !exe.is_file() {
                self.set_backend("gadget not installed");
                thread::sleep(Duration::from_secs(3));
                continue;
            }
            let paired = self.pairing_exists();
            let (advertisement, has_token) = {
                let mut inner = self.inner.lock().unwrap();
                inner.setup.paired = paired;
                let advertisement = if paired {
                    inner.setup.requested = None;
                    None
                } else {
                    inner.setup.requested.clone()
                };
                (advertisement, inner.setup.has_token)
            };
            if !paired {
                let need_name = self.inner.lock().unwrap().setup.gadget_name.is_none();
                if need_name {
                    let name = self.read_gadget_name();
                    self.inner.lock().unwrap().setup.gadget_name = name;
                }
                if advertisement.is_none() || !has_token {
                    self.set_backend("setup");
                    thread::sleep(Duration::from_millis(400));
                    continue;
                }
            } else if foreign_gadget_running(&self.gadget.state_dir) {
                // Two processes on one pairing would fight over token rotation.
                self.set_backend("another muse-mac is running");
                thread::sleep(Duration::from_secs(10));
                continue;
            }
            // Read the Keychain only right before launching, not on every loop.
            let token = crate::keychain::get(&self.gadget.keychain_service);
            let pairing = advertisement.is_some();
            if pairing && token.is_none() {
                let mut inner = self.inner.lock().unwrap();
                inner.setup.has_token = false;
                inner.setup.requested = None;
                inner.setup.error = Some("keychain_read".into());
                continue;
            }
            let mut command = Command::new(&exe);
            command.arg(if pairing { "pair" } else { "run" });
            command.args(["--no-browser", "--name", DISPLAY_NAME, "--token-stdin", "--state-dir"]);
            command.arg(&self.gadget.state_dir);
            command.arg("--native-app").arg(self.gadget.dir.join("Muse Mac Gadget.app"));
            if let Some(mode) = &advertisement {
                command.args(["--advertisement", mode, "--timeout", "600"]);
            }
            let started = Instant::now();
            let spawned = command
                .current_dir(&self.gadget.dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            let mut child = match spawned {
                Ok(c) => c,
                Err(_) => {
                    self.set_backend("gadget failed to start");
                    thread::sleep(Duration::from_secs(10));
                    continue;
                }
            };
            if let Some(mut stdin) = child.stdin.take() {
                // One line, then EOF. An empty line runs an existing pairing without a token.
                let _ = writeln!(stdin, "{}", token.as_deref().unwrap_or(""));
            }
            drop(token);
            let pid = child.id();
            let _ = fs::write(self.pidfile(), pid.to_string());
            {
                let mut inner = self.inner.lock().unwrap();
                inner.child_pid = Some(pid);
                inner.run_id = now_ms();
                inner.backend = "launching".into();
                if pairing {
                    inner.setup.pairing = true;
                    inner.setup.pairing_started_at = now_ms();
                    inner.setup.error = None;
                }
            }
            let mut last_line = String::new();
            if let Some(stdout) = child.stdout.take() {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if let Some((port, token)) = parse_preview_line(&line) {
                        let mut inner = self.inner.lock().unwrap();
                        inner.port = Some(port);
                        inner.token = Some(token);
                        inner.backend = "running".into();
                    } else if let Some(name) = line.strip_prefix(ADD_DEVICE_PREFIX) {
                        self.inner.lock().unwrap().setup.gadget_name = Some(name.trim().to_string());
                    } else {
                        // The gadget prints only its own validation messages, never credentials.
                        last_line = line.chars().take(200).collect();
                    }
                }
            }
            let _ = child.wait();
            let _ = fs::remove_file(self.pidfile());
            let paired_now = self.pairing_exists();
            {
                let mut inner = self.inner.lock().unwrap();
                let window_closed = inner.state.get("bluetooth").and_then(Value::as_str) == Some("pairing window closed");
                inner.port = None;
                inner.token = None;
                inner.child_pid = None;
                inner.backend = "restarting".into();
                inner.setup.paired = paired_now;
                if pairing {
                    inner.setup.pairing = false;
                    inner.setup.requested = None;
                    if !paired_now && !self.quitting.load(Ordering::SeqCst) {
                        inner.setup.error = Some(pairing_error(window_closed, &last_line));
                    }
                    inner.state = json!({});
                }
            }
            if self.quitting.load(Ordering::SeqCst) {
                break;
            }
            if pairing {
                failures = 0;
                continue;
            }
            failures = if started.elapsed() > Duration::from_secs(60) { 0 } else { failures + 1 };
            thread::sleep(Duration::from_secs((2u64 << failures.min(5)).min(60)));
        }
        self.set_backend("stopped");
    }

    /// Saves the SDK token in the Keychain. Only the shape is checked here; Muse
    /// checks the token itself when the phone confirms the pairing.
    pub fn save_token(&self, token: &str) -> Result<(), String> {
        let token = token.trim();
        if !is_sdk_token(token) {
            return Err("token_shape".into());
        }
        crate::keychain::set(&self.gadget.keychain_service, token).map_err(|_| "keychain_write".to_string())?;
        let mut inner = self.inner.lock().unwrap();
        inner.setup.has_token = true;
        inner.setup.error = None;
        Ok(())
    }

    /// Starts the pairing window. `advertisement` is name-only (iPhone) or
    /// name-and-service (some Android phones need the service UUID).
    pub fn start_pairing(&self, advertisement: &str) -> Result<(), String> {
        if !matches!(advertisement, "name-only" | "name-and-service") {
            return Err("unknown advertisement".into());
        }
        let mut inner = self.inner.lock().unwrap();
        if inner.setup.paired {
            return Err("already_paired".into());
        }
        if !inner.setup.has_token {
            return Err("no_token".into());
        }
        inner.setup.requested = Some(advertisement.to_string());
        inner.setup.error = None;
        Ok(())
    }

    /// Stops a running pairing window. Never touches an existing pairing.
    pub fn cancel_pairing(&self) {
        let pid = {
            let mut inner = self.inner.lock().unwrap();
            inner.setup.requested = None;
            if !inner.setup.pairing || inner.setup.paired {
                return;
            }
            inner.child_pid
        };
        if let Some(pid) = pid {
            terminate(pid as i32, Duration::from_secs(5));
        }
        self.inner.lock().unwrap().setup.error = None;
    }

    pub fn settings(&self) -> Settings {
        self.inner.lock().unwrap().settings.clone()
    }

    pub fn set_settings(&self, settings: Settings) {
        {
            let mut inner = self.inner.lock().unwrap();
            if !settings.official_app_data {
                inner.endo_avatar = None;
                inner.endo_videos.clear();
                inner.endo_reactions.clear();
            }
            inner.settings = settings.clone();
        }
        if let Ok(body) = serde_json::to_vec_pretty(&settings) {
            let _ = write_private(&self.data_dir.join("settings.json"), &body);
        }
        self.endo_avatar_dirty.store(true, Ordering::SeqCst);
        self.endo_transcript_dirty.store(true, Ordering::SeqCst);
    }

    /// A gadget left behind by a previous run of this app (crash, SIGKILL).
    fn stop_orphan(&self) {
        let Ok(text) = fs::read_to_string(self.pidfile()) else { return };
        if let Ok(pid) = text.trim().parse::<i32>() {
            if process_command(pid).map(|c| is_gadget_command(&c)).unwrap_or(false) {
                terminate(pid, Duration::from_secs(8));
            }
        }
        let _ = fs::remove_file(self.pidfile());
    }

    /// Called when the app quits: stop the gadget gracefully.
    pub fn shutdown(&self) {
        self.quitting.store(true, Ordering::SeqCst);
        let pid = self.inner.lock().unwrap().child_pid;
        if let Some(pid) = pid {
            terminate(pid as i32, Duration::from_secs(5));
        }
        self.save_history();
    }

    /// Reads what the official Muse app has cached, when it changed. Read-only;
    /// a missing or reshaped cache leaves the current values in place.
    fn refresh_endo(&self) {
        if !self.inner.lock().unwrap().settings.official_app_data {
            return;
        }
        if self.endo_avatar_dirty.swap(false, Ordering::SeqCst) {
            let avatar = crate::endo::avatar().map(|(mime, bytes)| {
                format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
            });
            let videos: Vec<(String, String)> = crate::endo::bundled_videos()
                .into_iter()
                .filter_map(|(stem, path)| Some((stem, path.to_str()?.to_string())))
                .collect();
            let mut inner = self.inner.lock().unwrap();
            if avatar.is_some() {
                inner.endo_avatar = avatar;
            }
            inner.endo_videos = videos;
        }
        if self.endo_transcript_dirty.swap(false, Ordering::SeqCst) {
            let transcript = crate::endo::transcript();
            if !transcript.messages.is_empty() {
                let mut inner = self.inner.lock().unwrap();
                let Inner { history, index, .. } = &mut *inner;
                if merge_endo(history, index, &transcript.messages) {
                    inner.history_dirty = true;
                }
                let at = transcript.cached_at.unwrap_or_else(now_ms);
                if merge_endo_reactions(&mut inner.endo_reactions, transcript.reactions, at) {
                    inner.history_dirty = true;
                }
            }
        }
    }

    fn poll(self: Arc<Self>, app: AppHandle) {
        let mut last_save = Instant::now();
        while !self.quitting.load(Ordering::SeqCst) {
            // A successful `pair` keeps running as the live session; the form goes away
            // as soon as the pairing is saved, not when the process exits.
            let pairing = self.inner.lock().unwrap().setup.pairing;
            if pairing && self.pairing_exists() {
                let mut inner = self.inner.lock().unwrap();
                inner.setup.paired = true;
                inner.setup.requested = None;
            }
            self.refresh_endo();
            self.poll_once();
            if last_save.elapsed() > Duration::from_secs(1) {
                self.save_history();
                last_save = Instant::now();
            }
            let snapshot = self.snapshot();
            let text = snapshot.to_string();
            let changed = {
                let mut inner = self.inner.lock().unwrap();
                if inner.last_emitted != text {
                    inner.last_emitted = text;
                    true
                } else {
                    false
                }
            };
            if changed {
                let _ = app.emit("muse://update", snapshot);
            }
            thread::sleep(POLL_INTERVAL);
        }
    }

    fn poll_once(&self) {
        let (port, token, run_id, known_revision) = {
            let inner = self.inner.lock().unwrap();
            match (inner.port, inner.token.clone()) {
                (Some(p), Some(t)) => (p, t, inner.run_id, inner.image_revision),
                _ => return,
            }
        };
        let base = format!("http://127.0.0.1:{port}");
        let state: Option<Value> = self.http.get(format!("{base}/state")).send().ok().and_then(|r| r.json().ok());
        let chat: Option<Value> = self
            .http
            .get(format!("{base}/chat"))
            .header("X-Preview-Token", &token)
            .send()
            .ok()
            .filter(|r| r.status().is_success())
            .and_then(|r| r.json().ok());
        let revision = state.as_ref().and_then(|s| s.get("image_revision")).and_then(Value::as_i64).unwrap_or(0);
        let image = if revision > 0 && revision != known_revision {
            self.http
                .get(format!("{base}/image"))
                .send()
                .ok()
                .filter(|r| r.status().is_success())
                .and_then(|r| r.bytes().ok())
        } else {
            None
        };
        let mut send_now = None;
        {
            let mut inner = self.inner.lock().unwrap();
            if let Some(mut s) = state {
                if let Some(obj) = s.as_object_mut() {
                    // The command log repeats caption text; the UI does not need it.
                    obj.remove("command_log");
                }
                inner.state = s;
            }
            if let Some(c) = chat {
                let activity = c.get("activity").and_then(Value::as_str).unwrap_or("").to_string();
                if activity != inner.activity {
                    inner.activity = activity;
                    inner.activity_at = now_ms();
                }
                inner.pending_approvals = c.get("pending_approvals").and_then(Value::as_i64);
                inner.approvals = parse_approvals(c.get("approvals"));
                inner.activity_code = c
                    .pointer("/stats/last_activity_code")
                    .and_then(Value::as_str)
                    .filter(|code| code.len() <= 40 && code.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.'))
                    .map(str::to_string);
                if let Some(list) = c.get("messages").and_then(Value::as_array) {
                    let Inner { history, index, .. } = &mut *inner;
                    if merge_messages(history, index, run_id, list) {
                        inner.history_dirty = true;
                    }
                }
                if let Some(r) = c.get("reactions") {
                    if merge_stream_reactions(&mut inner.stream_reactions, r) {
                        inner.history_dirty = true;
                    }
                }
            }
            if let Some(bytes) = image {
                inner.image_revision = revision;
                inner.image = Some(png_data_url(&bytes));
                let _ = write_private(&self.data_dir.join("avatar.png"), &bytes);
            }
            let connected = inner.state.get("connection").and_then(Value::as_str) == Some("connected");
            if connected && inner.dev_send.is_some() {
                send_now = inner.dev_send.take();
            }
        }
        if let Some(text) = send_now {
            let _ = self.send(&text);
        }
    }

    pub fn send(&self, text: &str) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > 2000 {
            return Err("send_length".into());
        }
        let (port, token) = {
            let inner = self.inner.lock().unwrap();
            match (inner.port, inner.token.clone()) {
                (Some(p), Some(t)) => (p, t),
                _ => return Err("not_connected".into()),
            }
        };
        let origin = format!("http://127.0.0.1:{port}");
        let response = self
            .http
            .post(format!("{origin}/chat"))
            .header("Origin", &origin)
            .header("X-Preview-Token", token)
            .json(&json!({ "text": text }))
            .send()
            .map_err(|_| "send_failed".to_string())?;
        match response.status().as_u16() {
            202 => Ok(()),
            409 => Err("not_connected".into()),
            _ => Err("send_failed".into()),
        }
    }

    pub fn snapshot(&self) -> Value {
        let inner = self.inner.lock().unwrap();
        let reactions = resolve_reactions(&inner.endo_reactions, &inner.stream_reactions);
        let messages = conversation(&inner.history, &reactions, 300);
        let videos: serde_json::Map<String, Value> =
            inner.endo_videos.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect();
        let setup = &inner.setup;
        let phase = if setup.paired {
            "none"
        } else if setup.pairing || setup.requested.is_some() {
            "pairing"
        } else if !setup.has_token {
            "token"
        } else {
            "disclose"
        };
        json!({
            "setup": {
                "phase": phase,
                "has_token": setup.has_token,
                "gadget_name": setup.gadget_name,
                "error": setup.error,
                "advertisement": setup.requested,
                "started_at": setup.pairing_started_at,
            },
            "settings": inner.settings,
            "backend": inner.backend,
            "state": inner.state,
            "activity": inner.activity,
            "activity_at": inner.activity_at,
            "activity_code": inner.activity_code,
            "pending_approvals": inner.pending_approvals,
            "approvals": inner.approvals,
            "messages": messages,
            "image": inner.image,
            "avatar": inner.endo_avatar.as_ref().map(|src| json!({ "kind": "image", "src": src })),
            "videos": videos,
        })
    }

    fn save_history(&self) {
        let body = {
            let mut inner = self.inner.lock().unwrap();
            if !inner.history_dirty {
                return;
            }
            inner.history_dirty = false;
            serde_json::to_vec(&HistoryFile {
                version: 1,
                messages: inner.history.clone(),
                reactions: inner.stream_reactions.clone(),
                endo_reactions: inner.endo_reactions.clone(),
            })
        };
        if let Ok(body) = body {
            let path = self.data_dir.join("history.json");
            let tmp = self.data_dir.join("history.json.tmp");
            if write_private(&tmp, &body).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }
}

const MAX_APPROVALS: usize = 20;
const MAX_APPROVAL_TEXT: usize = 300;

/// One pending approval as the gadget's `/chat` reports it (see `_approval` in live.py).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Approval {
    pub id: String,
    pub title: Option<String>,
    pub app: Option<String>,
    /// `request_expires_at_ms`: after this Muse no longer takes a decision.
    pub expires_at: Option<u64>,
    pub requested_at: Option<u64>,
}

/// Reads the gadget's `approvals` list defensively: entries without an id are dropped,
/// texts and the list are capped.
pub fn parse_approvals(value: Option<&Value>) -> Vec<Approval> {
    let text = |item: &Value, key: &str| {
        item.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.chars().take(MAX_APPROVAL_TEXT).collect::<String>())
    };
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item.get("id").and_then(Value::as_str).filter(|id| !id.is_empty() && id.len() <= 128)?;
                    Some(Approval {
                        id: id.to_string(),
                        title: text(item, "title"),
                        app: text(item, "app"),
                        expires_at: item.get("expires_at").and_then(Value::as_u64),
                        requested_at: item.get("requested_at").and_then(Value::as_u64),
                    })
                })
                .take(MAX_APPROVALS)
                .collect()
        })
        .unwrap_or_default()
}

fn png_data_url(bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(path)?;
    f.write_all(bytes)
}

/// `mgst_` + 42 URL-safe base64 characters + one final character with the low bits clear,
/// the same shape the gadget checks.
pub fn is_sdk_token(token: &str) -> bool {
    let Some(rest) = token.strip_prefix("mgst_") else { return false };
    let bytes = rest.as_bytes();
    bytes.len() == 43
        && bytes[..42].iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
        && b"AEIMQUYcgkosw048".contains(&bytes[42])
}

pub fn parse_identity(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix("Gadget: "))
        .map(|n| n.trim().to_string())
        .filter(|n| n.starts_with("MuseGadget") && n.len() <= 32 && n.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Error codes, not sentences: the page shows them in the user's language (src/i18n.ts).
fn pairing_error(window_closed: bool, last_line: &str) -> String {
    if window_closed {
        return "window_closed".into();
    }
    if last_line.contains("Build the native adapter") {
        return "native_missing".into();
    }
    if last_line.is_empty() {
        return "pairing_stopped".into();
    }
    format!("pairing_stopped_detail:{last_line}")
}

fn process_command(pid: i32) -> Option<String> {
    let out = Command::new("/bin/ps").args(["-o", "command=", "-p", &pid.to_string()]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// True for `<python> <...>/muse-mac run|pair ...` as `ps` prints it: an absolute
/// interpreter path (spaces allowed, as in "Application Support") running the
/// `muse-mac` script. Processes merely mentioning the command (shells, editors,
/// prompts) start with another program and do not count.
pub fn is_gadget_command(args: &str) -> bool {
    gadget_args(args).is_some()
}

/// The arguments after `muse-mac <mode>` of a gadget command line.
fn gadget_args(args: &str) -> Option<&str> {
    let args = args.trim();
    if !args.starts_with('/') {
        return gadget_args_direct(args);
    }
    let marker = args.find("/python")?;
    let after = &args[marker + "/python".len()..];
    let space = after.find(' ')?;
    if !after[..space].chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let rest = after[space..].trim_start();
    for mode in [" run", " pair"] {
        let needle = format!("/muse-mac{mode}");
        if let Some(at) = rest.find(&needle) {
            let tail = &rest[at + needle.len()..];
            if tail.is_empty() || tail.starts_with(' ') {
                return Some(tail);
            }
        }
    }
    None
}

fn gadget_args_direct(args: &str) -> Option<&str> {
    for mode in ["muse-mac run", "muse-mac pair"] {
        if let Some(tail) = args.strip_prefix(mode) {
            if tail.is_empty() || tail.starts_with(' ') {
                return Some(tail);
            }
        }
    }
    None
}

/// The `--state-dir` of a gadget command line, or the gadget's default.
pub fn gadget_state_dir(args: &str) -> Option<PathBuf> {
    let tail = gadget_args(args)?;
    let default = || dirs_home().join("Library/Application Support/MuseMacGadget");
    let Some(at) = tail.find(" --state-dir ") else { return Some(default()) };
    let value = &tail[at + " --state-dir ".len()..];
    let end = value.find(" --").unwrap_or(value.len());
    Some(PathBuf::from(value[..end].trim()))
}

fn dirs_home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// Another gadget (not ours) running on the same pairing state.
fn foreign_gadget_running(state_dir: &Path) -> bool {
    let Ok(out) = Command::new("/bin/ps").args(["-axo", "args="]).output() else { return false };
    let ours = fs::canonicalize(state_dir).unwrap_or_else(|_| state_dir.to_path_buf());
    String::from_utf8_lossy(&out.stdout).lines().any(|line| {
        gadget_state_dir(line).map(|dir| fs::canonicalize(&dir).unwrap_or(dir) == ours).unwrap_or(false)
    })
}

fn terminate(pid: i32, grace: Duration) {
    unsafe {
        libc::kill(pid, libc::SIGTERM);
    }
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline {
        if unsafe { libc::kill(pid, 0) } != 0 {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    unsafe {
        libc::kill(pid, libc::SIGKILL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_line_yields_port_and_token() {
        assert_eq!(parse_preview_line("Preview: http://127.0.0.1:56049/#k=abc_DEF-1"), Some((56049, "abc_DEF-1".into())));
        assert_eq!(parse_preview_line("Preview: http://127.0.0.1:56049/"), None);
        assert_eq!(parse_preview_line("Preview: http://evil:1/#k=x"), None);
        assert_eq!(parse_preview_line("Preview: http://127.0.0.1:1/#k=a b"), None);
    }

    #[test]
    fn gadget_command_is_judged_by_argv_position() {
        assert!(is_gadget_command("/Users/x/muse-gadget-macos/.venv/bin/python3 .venv/bin/muse-mac run --no-browser --name MacMuse"));
        assert!(is_gadget_command("/opt/python3.12 /Users/x/.venv/bin/muse-mac run --name MacMuse"));
        assert!(!is_gadget_command("claude --append-system-prompt pid 43616 で `.venv/bin/muse-mac run --no-browser`"));
        assert!(!is_gadget_command("/bin/zsh -c pgrep -f muse-mac run"));
        assert!(!is_gadget_command("/x/.venv/bin/python3 .venv/bin/muse-mac preview"));
        let spaced = "/Users/x/Library/Application Support/NotchMuse/gadget/.venv/bin/python3 /Users/x/Library/Application Support/NotchMuse/gadget/.venv/bin/muse-mac pair --no-browser --name NotchMuse --token-stdin --state-dir /Users/x/Library/Application Support/MuseMacGadget --native-app /Users/x/Library/Application Support/NotchMuse/gadget/Muse Mac Gadget.app";
        assert!(is_gadget_command(spaced));
        assert_eq!(gadget_state_dir(spaced), Some(PathBuf::from("/Users/x/Library/Application Support/MuseMacGadget")));
        let old = "/Users/x/Documents/muse-gadget-macos/.venv/bin/python3 /Users/x/Documents/muse-gadget-macos/.venv/bin/muse-mac run --no-browser --name NotchMuse --env-file /Users/x/Documents/muse-gadget-macos/.env";
        assert_eq!(gadget_state_dir(old), Some(dirs_home().join("Library/Application Support/MuseMacGadget")));
        assert!(!is_gadget_command("/x/.venv/bin/python3 /x/.venv/bin/muse-mac identity --state-dir /tmp/s"));
        assert!(!is_gadget_command("/x/bin/pythonista /x/.venv/bin/muse-mac run"));
        // The exact `ps -axo args=` line of the installed runtime (uv"s venv runs `python`).
        let installed = "/Users/x/Library/Application Support/NotchMuse/gadget/.venv/bin/python /Users/x/Library/Application Support/NotchMuse/gadget/.venv/bin/muse-mac run --no-browser --name NotchMuse --token-stdin --state-dir /Users/x/Library/Application Support/MuseMacGadget --native-app /Users/x/Library/Application Support/NotchMuse/gadget/Muse Mac Gadget.app";
        assert!(is_gadget_command(installed));
        assert_eq!(gadget_state_dir(installed), Some(PathBuf::from("/Users/x/Library/Application Support/MuseMacGadget")));
    }

    #[test]
    fn sdk_token_shape_and_identity_line() {
        assert!(is_sdk_token(&format!("mgst_{}A", "a".repeat(42))));
        assert!(!is_sdk_token(&format!("mgst_{}B", "a".repeat(42))));
        assert!(!is_sdk_token(&format!("mgst_{}A", "a".repeat(41))));
        assert!(!is_sdk_token(&format!("mgst_{}+A", "a".repeat(41))));
        assert_eq!(parse_identity("Gadget: MuseGadgetA1B2C3\nPaired: no\n"), Some("MuseGadgetA1B2C3".into()));
        assert_eq!(parse_identity("Gadget: rm -rf\n"), None);
    }

    #[test]
    fn approvals_keep_id_title_app_and_times_and_drop_entries_without_an_id() {
        let long = "t".repeat(400);
        let list = json!([
            { "id": "apr-1", "title": "Allow {assistant} to place a trade?", "app": "Robinhood", "expires_at": 601000, "requested_at": 1000 },
            { "id": "apr-2", "title": long, "app": "  ", "expires_at": null },
            { "title": "no id" },
            "junk",
            { "id": "x".repeat(200) },
        ]);
        let parsed = parse_approvals(Some(&list));
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0], Approval { id: "apr-1".into(), title: Some("Allow {assistant} to place a trade?".into()), app: Some("Robinhood".into()), expires_at: Some(601000), requested_at: Some(1000) });
        assert_eq!(parsed[1].title.as_ref().map(|t| t.chars().count()), Some(300));
        assert_eq!(parsed[1].app, None);
        assert!(parse_approvals(None).is_empty());
        assert!(parse_approvals(Some(&json!({ "id": "a" }))).is_empty());
    }

    #[test]
    fn fresh_install_starts_with_official_app_data_off() {
        let dir = std::env::temp_dir().join(format!("notchmuse-settings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(!Settings::load(&dir).official_app_data);
        fs::write(dir.join("history.json"), "{}").unwrap();
        assert!(!Settings::load(&dir).official_app_data);
        fs::write(dir.join("settings.json"), r#"{"official_app_data":true}"#).unwrap();
        assert!(Settings::load(&dir).official_app_data);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn merge_upserts_streaming_text_and_separates_runs() {
        let mut history = Vec::new();
        let mut index = HashMap::new();
        let first = vec![json!({"id": 1, "role": "you", "text": "hi", "status": "sending", "at": 1})];
        assert!(merge_messages(&mut history, &mut index, 7, &first));
        let second = vec![
            json!({"id": 1, "role": "you", "text": "hi", "status": "sent", "at": 1}),
            json!({"id": 2, "role": "muse", "text": "Hel", "status": "streaming", "at": 2, "mine": true}),
        ];
        assert!(merge_messages(&mut history, &mut index, 7, &second));
        assert!(!merge_messages(&mut history, &mut index, 7, &second));
        let third = vec![json!({"id": 2, "role": "muse", "text": "Hello", "status": "done", "at": 2, "mine": true})];
        assert!(merge_messages(&mut history, &mut index, 7, &third));
        // A restarted gadget numbers from 1 again; it must not overwrite the old turn.
        let restarted = vec![json!({"id": 1, "role": "you", "text": "again", "status": "sent", "at": 3})];
        assert!(merge_messages(&mut history, &mut index, 8, &restarted));
        let texts: Vec<_> = history.iter().map(|m| (m.key.as_str(), m.text.as_str(), m.status.as_str())).collect();
        assert_eq!(texts, vec![("7:1", "hi", "sent"), ("7:2", "Hello", "done"), ("8:1", "again", "sent")]);
    }

    /// A finished reply with neither text nor links (the empty owner message of a
    /// card that has not arrived yet) is not a bubble and is not saved. Once its
    /// card arrives it is the link.
    #[test]
    fn merge_skips_finished_replies_with_no_text_and_no_links() {
        let mut history = Vec::new();
        let mut index = HashMap::new();
        let card = json!({"kind": "external_link", "data": {"url": "https://x.com/someone/status/1"}, "displayText": "https://x.com/someone/status/1"});
        let empty = vec![
            json!({"id": 3, "role": "you", "text": "URL を貼って", "status": "sent", "at": 1}),
            json!({"id": 4, "role": "muse", "text": "", "status": "done", "at": 2, "server_id": "owner"}),
            json!({"id": 5, "role": "muse", "text": " \n", "status": "done", "at": 3, "presentations": [{"kind": "browser_task"}]}),
            json!({"id": 6, "role": "muse", "text": "", "status": "streaming", "at": 4}),
        ];
        assert!(merge_messages(&mut history, &mut index, 7, &empty));
        assert_eq!(history.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), vec!["7:3", "7:6"]);
        // The reply that was streaming ends empty: it leaves the history.
        let ended = vec![json!({"id": 6, "role": "muse", "text": "", "status": "done", "at": 4})];
        assert!(merge_messages(&mut history, &mut index, 7, &ended));
        assert_eq!(history.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), vec!["7:3"]);
        assert_eq!(index.get("7:3"), Some(&0));
        let with_card = vec![json!({"id": 4, "role": "muse", "text": "", "status": "done", "at": 2, "server_id": "owner", "presentations": [card]})];
        assert!(merge_messages(&mut history, &mut index, 7, &with_card));
        assert_eq!(history[1].text, "<https://x.com/someone/status/1>");
        // Empty replies an older version saved are dropped on load.
        let mut loaded = vec![
            Message { key: "1:1".into(), role: "muse".into(), text: "".into(), status: "done".into(), at: 0, mine: Some(false), channel: None, server_id: None, reactions: vec![] },
            Message { key: "1:2".into(), role: "you".into(), text: "".into(), status: "sent".into(), at: 0, mine: None, channel: None, server_id: None, reactions: vec![] },
        ];
        settle_loaded(&mut loaded);
        assert_eq!(loaded.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), vec!["1:2"]);
    }

    /// The gadget passes link cards on as `presentations` in the official app's
    /// cached shape; the URL is not in the reply's text.
    #[test]
    fn merge_shows_link_cards_as_links() {
        let card = |url: &str| json!({"kind": "external_link", "data": {"url": url}, "displayText": format!("[Someone (@someone) on X]({url})")});
        let x = "https://x.com/someone/status/1";
        let incoming = vec![
            json!({"id": 51, "role": "muse", "text": "これだね、君が最初に共有してくれたやつ：\n\n", "status": "done", "at": 1, "server_id": "host", "presentations": [card(x)]}),
            json!({"id": 52, "role": "muse", "text": "", "status": "done", "at": 2, "server_id": "card-1", "presentations": [card("https://example.com/a")]}),
            json!({"id": 53, "role": "muse", "text": format!("もう貼ってある {x}"), "status": "done", "at": 3, "presentations": [card(x)]}),
            json!({"id": 54, "role": "muse", "text": "ただの返事", "status": "done", "at": 4, "presentations": [{"kind": "browser_task"}]}),
            json!({"id": 55, "role": "muse", "text": "まだ途中", "status": "streaming", "at": 5, "presentations": [card(x)]}),
        ];
        let mut history = Vec::new();
        let mut index = HashMap::new();
        assert!(merge_messages(&mut history, &mut index, 7, &incoming));
        let texts: Vec<_> = history.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(
            texts,
            vec![
                "これだね、君が最初に共有してくれたやつ：\n\n[Someone \\(@someone\\) on X](<https://x.com/someone/status/1>)",
                "[Someone \\(@someone\\) on X](<https://example.com/a>)",
                "もう貼ってある https://x.com/someone/status/1",
                "ただの返事",
                "まだ途中",
            ]
        );
    }

    /// When the stream put the card on the reply itself, the official app's
    /// separate card message is the same link and is not shown twice.
    #[test]
    fn transcript_card_is_hidden_when_the_reply_already_shows_its_link() {
        let mut history = Vec::new();
        let mut index = HashMap::new();
        let card = json!({"kind": "external_link", "data": {"url": "https://x.com/someone/status/1"}, "displayText": ""});
        merge_messages(&mut history, &mut index, 7, &[json!({"id": 51, "role": "muse", "text": "これだね：", "status": "done",
            "at": 1_000_000, "server_id": "host", "presentations": [card]})]);
        let endo = |id: &str, text: &str, at: u64| crate::endo::EndoMessage { id: id.into(), role: "muse".into(), text: text.into(), at };
        merge_endo(&mut history, &mut index, &[
            endo("host", "これだね：", 1_000_000),
            endo("card", "[Someone on X](<https://x.com/someone/status/1>)", 1_000_500),
            endo("other-card", "<https://example.com/b>", 1_000_600),
            endo("late-card", "<https://x.com/someone/status/1>", 1_000_000 + SAME_TURN_WINDOW_MS + 1),
        ]);
        let shown: Vec<_> = conversation(&history, &Reactions::new(), 10).into_iter().map(|m| m.key).collect();
        assert_eq!(shown, vec!["7:51", "endo:other-card", "endo:late-card"]);
    }

    /// The reported conversation: an earlier reply lists the URL in its text,
    /// the next reply's card (same URL) never reached the stream. Only the reply
    /// nearest to the card counts, so the card stays.
    #[test]
    fn transcript_card_stays_when_only_an_earlier_reply_has_its_url() {
        let mut history = Vec::new();
        let mut index = HashMap::new();
        let url = "https://x.com/someone/status/1";
        merge_messages(&mut history, &mut index, 7, &[
            json!({"id": 49, "role": "muse", "text": format!("これだよ：\n\n{url}"), "status": "done", "at": 1_000_000, "server_id": "a"}),
            json!({"id": 51, "role": "muse", "text": "これだね：\n\n", "status": "done", "at": 1_016_000, "server_id": "host"}),
        ]);
        let endo = |id: &str, text: &str, at: u64| crate::endo::EndoMessage { id: id.into(), role: "muse".into(), text: text.into(), at };
        merge_endo(&mut history, &mut index, &[endo("card", &format!("<{url}>"), 1_016_500)]);
        let shown: Vec<_> = conversation(&history, &Reactions::new(), 10).into_iter().map(|m| m.key).collect();
        assert_eq!(shown, vec!["7:49", "7:51", "endo:card"]);
    }

    #[test]
    fn transcript_joins_history_in_time_order_without_duplicate_turns() {
        let mut history = Vec::new();
        let mut index = HashMap::new();
        let local = vec![
            json!({"id": 1, "role": "you", "text": "hello  there", "status": "sent", "at": 100_000}),
            json!({"id": 2, "role": "muse", "text": "hi", "status": "done", "at": 101_000}),
            json!({"id": 3, "role": "muse", "text": "streamed", "status": "done", "at": 200_000, "server_id": "srv-9"}),
        ];
        merge_messages(&mut history, &mut index, 7, &local);
        let endo = |id: &str, role: &str, text: &str, at: u64| crate::endo::EndoMessage { id: id.into(), role: role.into(), text: text.into(), at };
        let transcript = vec![
            endo("a", "you", "from the phone", 50_000),
            endo("b", "you", "hello there", 100_400),
            endo("c", "muse", "hi", 101_200),
            endo("d", "muse", "hi", 900_000_000),
            // Same reply as 7:3 by messageId, even with different text and time.
            endo("srv-9", "muse", "streamed, then edited", 700_000),
        ];
        assert!(merge_endo(&mut history, &mut index, &transcript));
        assert!(!merge_endo(&mut history, &mut index, &transcript));
        let shown: Vec<_> = conversation(&history, &Reactions::new(), 10).into_iter().map(|m| m.key).collect();
        // b and c are the same turns as 7:1 and 7:2; d is far apart in time, so it stays.
        assert_eq!(shown, vec!["endo:a", "7:1", "7:2", "7:3", "endo:d"]);
        assert_eq!(conversation(&history, &Reactions::new(), 2).len(), 2);
    }

    /// The shape seen on 2026-12-01: "いいね" typed in NotchMuse has no server id;
    /// the official app's copy of the same turn carries the id Muse reacted to.
    #[test]
    fn reactions_reach_the_shown_copy_of_a_turn_typed_here() {
        let mut history = Vec::new();
        let mut index = HashMap::new();
        let local = vec![
            json!({"id": 9, "role": "you", "text": "いいね", "status": "sent", "at": 1_796_115_428_541u64}),
            json!({"id": 10, "role": "muse", "text": "streamed", "status": "done", "at": 1_796_115_500_000u64, "server_id": "assistant-msg-x"}),
        ];
        merge_messages(&mut history, &mut index, 7, &local);
        let endo = |id: &str, role: &str, text: &str, at: u64| crate::endo::EndoMessage { id: id.into(), role: role.into(), text: text.into(), at };
        merge_endo(&mut history, &mut index, &[
            endo("e7099263", "you", "もう送ったよ", 1_796_030_030_122),
            endo("older-same-text", "you", "いいね", 1_796_115_000_000),
            endo("d262eda8", "you", "いいね", 1_796_115_428_003),
        ]);
        let reaction = |emoji: &[&str]| Reaction { emoji: emoji.iter().map(|e| e.to_string()).collect(), at: 1 };
        let reactions: Reactions = [
            ("d262eda8".to_string(), reaction(&["👍"])),
            ("e7099263".to_string(), reaction(&["🎉"])),
            ("assistant-msg-x".to_string(), reaction(&["❤️", "😂"])),
            ("older-same-text".to_string(), reaction(&["👀"])),
        ]
        .into();
        let shown: Vec<_> = conversation(&history, &reactions, 10)
            .into_iter()
            .map(|m| (m.key, m.reactions.join("")))
            .collect();
        assert_eq!(
            shown,
            vec![
                ("endo:e7099263".to_string(), "🎉".to_string()),
                // Both copies of "いいね" are hidden behind 7:9 (existing rule); the
                // nearer one in time, d262eda8, gives 7:9 its reactions, not 👀.
                ("7:9".to_string(), "👍".to_string()),
                ("7:10".to_string(), "❤️😂".to_string()),
            ]
        );
    }

    #[test]
    fn newer_reaction_source_wins_and_empty_means_removed() {
        let r = |emoji: &[&str], at: u64| Reaction { emoji: emoji.iter().map(|e| e.to_string()).collect(), at };
        let endo: Reactions = [("a".to_string(), r(&["👍"], 100)), ("b".to_string(), r(&["🎉"], 300)), ("c".to_string(), r(&[], 100))].into();
        let stream: Reactions = [("a".to_string(), r(&[], 200)), ("b".to_string(), r(&["😂"], 200)), ("d".to_string(), r(&["👀"], 50))].into();
        let got = resolve_reactions(&endo, &stream);
        assert_eq!(got.get("a").map(|x| x.emoji.clone()), Some(vec![]), "removed on the stream after the cache");
        assert_eq!(got.get("b").map(|x| x.emoji.clone()), Some(vec!["🎉".to_string()]), "cache is newer");
        assert_eq!(got.get("d").map(|x| x.emoji.clone()), Some(vec!["👀".to_string()]));
    }

    #[test]
    fn stream_reactions_upsert_only_newer_entries_and_stay_bounded() {
        let mut map = Reactions::new();
        let snap = json!({
            "m1": {"emoji": ["👍"], "at": 10},
            "m2": {"emoji": ["x".repeat(100), 5, "🎉"], "at": 20},
            "bad": {"emoji": "👍", "at": 1},
            "m3": {"emoji": ["👀"]}
        });
        assert!(merge_stream_reactions(&mut map, &snap));
        assert!(!merge_stream_reactions(&mut map, &snap), "same snapshot again changes nothing");
        assert_eq!(map["m1"].emoji, vec!["👍"]);
        assert_eq!(map["m2"].emoji, vec!["🎉"], "over-long and non-string entries dropped");
        assert!(!map.contains_key("bad") && !map.contains_key("m3"));
        // An older snapshot after a gadget restart does not undo a newer value.
        assert!(!merge_stream_reactions(&mut map, &json!({"m1": {"emoji": [], "at": 5}})));
        assert!(merge_stream_reactions(&mut map, &json!({"m1": {"emoji": [], "at": 30}})));
        assert!(map["m1"].emoji.is_empty());
        for i in 0..(MAX_REACTIONS + 10) {
            merge_stream_reactions(&mut map, &json!({ format!("n{i}"): {"emoji": ["👍"], "at": 100 + i} }));
        }
        assert_eq!(map.len(), MAX_REACTIONS);
        assert!(!map.contains_key("m1"), "oldest entries go first");
    }

    /// The cache only holds a recent window; reactions read from it earlier must
    /// survive a restart after their message has left that window.
    #[test]
    fn cache_reactions_are_saved_and_kept_outside_the_window() {
        let dir = std::env::temp_dir().join(format!("notchmuse-reactions-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let old = Reaction { emoji: vec!["🎉".into()], at: 1 };
        let saved = HistoryFile {
            version: 1,
            messages: vec![],
            reactions: Reactions::new(),
            endo_reactions: [("left-the-window".to_string(), old.clone())].into(),
        };
        fs::write(dir.join("history.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        let mut loaded = load_saved(&dir);
        assert_eq!(loaded.endo_reactions.get("left-the-window"), Some(&old));

        let window: HashMap<String, Vec<String>> = [("a".to_string(), vec!["👍".to_string()]), ("b".to_string(), vec![])].into();
        assert!(merge_endo_reactions(&mut loaded.endo_reactions, window.clone(), 5));
        assert!(!merge_endo_reactions(&mut loaded.endo_reactions, window, 5), "same window again changes nothing");
        assert_eq!(loaded.endo_reactions.get("left-the-window"), Some(&old), "not in the window: kept");
        assert_eq!(loaded.endo_reactions["a"].emoji, vec!["👍"]);
        assert!(loaded.endo_reactions["b"].emoji.is_empty());
        // A file from before this field existed still loads.
        fs::write(dir.join("history.json"), r#"{"version":1,"messages":[]}"#).unwrap();
        assert!(load_saved(&dir).endo_reactions.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn loaded_history_settles_unfinished_messages() {
        let mut history = vec![
            Message { key: "1:1".into(), role: "muse".into(), text: "x".into(), status: "streaming".into(), at: 0, mine: None, channel: None, server_id: None, reactions: vec![] },
            Message { key: "1:2".into(), role: "you".into(), text: "y".into(), status: "sending".into(), at: 0, mine: None, channel: None, server_id: None, reactions: vec![] },
        ];
        settle_loaded(&mut history);
        assert_eq!(history[0].status, "done");
        assert_eq!(history[1].status, "unknown");
    }
}
