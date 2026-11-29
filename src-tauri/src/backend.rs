//! Runs the Muse gadget (muse-gadget-macos) as a child process, keeps it alive,
//! and turns its loopback preview API into snapshots for the notch UI.
//!
//! The per-launch preview token is read from the child's stdout and kept only
//! in this process's memory. It is never logged, written to disk or sent to
//! the webview. Conversation history is saved to the app's own data directory.

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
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
}

#[derive(Serialize, Deserialize, Default)]
struct HistoryFile {
    version: u32,
    messages: Vec<Message>,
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
            text: raw.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            status: raw.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
            at: raw.get("at").and_then(Value::as_u64).unwrap_or_else(now_ms),
            mine: raw.get("mine").and_then(Value::as_bool),
            channel: raw.get("channel").and_then(Value::as_str).map(str::to_string),
            server_id: raw.get("server_id").and_then(Value::as_str).map(str::to_string),
        };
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
pub fn conversation(history: &[Message], limit: usize) -> Vec<Message> {
    let norm = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let local: Vec<&Message> = history.iter().filter(|m| !m.key.starts_with(ENDO_PREFIX)).collect();
    let ids: std::collections::HashSet<&str> = local.iter().filter_map(|m| m.server_id.as_deref()).collect();
    let texts: Vec<(&str, String, u64)> = local.iter().map(|m| (m.role.as_str(), norm(&m.text), m.at)).collect();
    let mut out: Vec<Message> = history
        .iter()
        .filter(|m| {
            if !m.key.starts_with(ENDO_PREFIX) {
                return true;
            }
            if m.server_id.as_deref().is_some_and(|id| ids.contains(id)) {
                return false;
            }
            let text = norm(&m.text);
            !texts.iter().any(|(role, t, at)| *role == m.role && *t == text && at.abs_diff(m.at) <= SAME_TURN_WINDOW_MS)
        })
        .cloned()
        .collect();
    out.sort_by_key(|m| m.at);
    let start = out.len().saturating_sub(limit);
    out.split_off(start)
}

/// Messages left mid-flight by a previous run can no longer change.
pub fn settle_loaded(history: &mut [Message]) {
    for m in history.iter_mut() {
        match m.status.as_str() {
            "streaming" => m.status = "done".into(),
            "sending" => m.status = "unknown".into(),
            _ => {}
        }
    }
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
    history: Vec<Message>,
    index: HashMap<String, usize>,
    history_dirty: bool,
    image_revision: i64,
    image: Option<String>,
    dev_send: Option<String>,
    last_emitted: String,
}

pub struct Backend {
    inner: Mutex<Inner>,
    endo_avatar_dirty: AtomicBool,
    endo_transcript_dirty: AtomicBool,
    quitting: AtomicBool,
    gadget_dir: PathBuf,
    data_dir: PathBuf,
    http: reqwest::blocking::Client,
}

impl Backend {
    pub fn new(gadget_dir: PathBuf, data_dir: PathBuf, dev_send: Option<String>) -> Arc<Self> {
        let _ = fs::create_dir_all(&data_dir);
        let _ = fs::set_permissions(&data_dir, fs::Permissions::from_mode(0o700));
        let mut history = fs::read(data_dir.join("history.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<HistoryFile>(&b).ok())
            .map(|h| h.messages)
            .unwrap_or_default();
        settle_loaded(&mut history);
        let mut index = HashMap::new();
        rebuild_index(&history, &mut index);
        let image = fs::read(data_dir.join("avatar.png")).ok().map(|b| png_data_url(&b));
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
                history,
                index,
                history_dirty: false,
                image_revision: 0,
                image,
                dev_send,
                last_emitted: String::new(),
            }),
            quitting: AtomicBool::new(false),
            endo_avatar_dirty: AtomicBool::new(true),
            endo_transcript_dirty: AtomicBool::new(true),
            gadget_dir,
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

    /// Keeps exactly one gadget process for this pairing alive.
    fn supervise(self: Arc<Self>) {
        let mut failures: u32 = 0;
        let exe = self.gadget_dir.join(".venv/bin/muse-mac");
        while !self.quitting.load(Ordering::SeqCst) {
            self.stop_orphan();
            if !exe.is_file() {
                self.set_backend("gadget not installed");
                thread::sleep(Duration::from_secs(10));
                continue;
            }
            if foreign_gadget_running() {
                // Two processes on one pairing would fight over token rotation.
                self.set_backend("another muse-mac is running");
                thread::sleep(Duration::from_secs(10));
                continue;
            }
            let started = Instant::now();
            let spawned = Command::new(&exe)
                .args(["run", "--no-browser", "--name", DISPLAY_NAME, "--env-file"])
                .arg(self.gadget_dir.join(".env"))
                .arg("--native-app")
                .arg(self.gadget_dir.join("build/Muse Mac Gadget.app"))
                .current_dir(&self.gadget_dir)
                .stdin(Stdio::null())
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
            let pid = child.id();
            let _ = fs::write(self.pidfile(), pid.to_string());
            {
                let mut inner = self.inner.lock().unwrap();
                inner.child_pid = Some(pid);
                inner.run_id = now_ms();
                inner.backend = "launching".into();
            }
            if let Some(stdout) = child.stdout.take() {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if let Some((port, token)) = parse_preview_line(&line) {
                        let mut inner = self.inner.lock().unwrap();
                        inner.port = Some(port);
                        inner.token = Some(token);
                        inner.backend = "running".into();
                    }
                    // Other lines are deliberate validation messages; not kept.
                }
            }
            let _ = child.wait();
            let _ = fs::remove_file(self.pidfile());
            {
                let mut inner = self.inner.lock().unwrap();
                inner.port = None;
                inner.token = None;
                inner.child_pid = None;
                inner.backend = "restarting".into();
            }
            if self.quitting.load(Ordering::SeqCst) {
                break;
            }
            failures = if started.elapsed() > Duration::from_secs(60) { 0 } else { failures + 1 };
            thread::sleep(Duration::from_secs((2u64 << failures.min(5)).min(60)));
        }
        self.set_backend("stopped");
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
            let messages = crate::endo::transcript();
            if !messages.is_empty() {
                let mut inner = self.inner.lock().unwrap();
                let Inner { history, index, .. } = &mut *inner;
                if merge_endo(history, index, &messages) {
                    inner.history_dirty = true;
                }
            }
        }
    }

    fn poll(self: Arc<Self>, app: AppHandle) {
        let mut last_save = Instant::now();
        while !self.quitting.load(Ordering::SeqCst) {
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
                if let Some(list) = c.get("messages").and_then(Value::as_array) {
                    let Inner { history, index, .. } = &mut *inner;
                    if merge_messages(history, index, run_id, list) {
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
            return Err("メッセージは1〜2000文字にしてください".into());
        }
        let (port, token) = {
            let inner = self.inner.lock().unwrap();
            match (inner.port, inner.token.clone()) {
                (Some(p), Some(t)) => (p, t),
                _ => return Err("Muse とまだつながっていません".into()),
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
            .map_err(|_| "送信できませんでした".to_string())?;
        match response.status().as_u16() {
            202 => Ok(()),
            409 => Err("Muse とまだつながっていません".into()),
            _ => Err("送信できませんでした".into()),
        }
    }

    pub fn snapshot(&self) -> Value {
        let inner = self.inner.lock().unwrap();
        let messages = conversation(&inner.history, 300);
        let videos: serde_json::Map<String, Value> =
            inner.endo_videos.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect();
        json!({
            "backend": inner.backend,
            "state": inner.state,
            "activity": inner.activity,
            "activity_at": inner.activity_at,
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
            serde_json::to_vec(&HistoryFile { version: 1, messages: inner.history.clone() })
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

fn png_data_url(bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(path)?;
    f.write_all(bytes)
}

fn process_command(pid: i32) -> Option<String> {
    let out = Command::new("/bin/ps").args(["-o", "command=", "-p", &pid.to_string()]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// True for `<python> <...>/muse-mac run ...`, judged by argv position so that
/// other processes merely mentioning the command (shells, editors) do not count.
pub fn is_gadget_command(args: &str) -> bool {
    let mut tokens = args.split_whitespace();
    let (Some(interpreter), Some(script), Some(mode)) = (tokens.next(), tokens.next(), tokens.next()) else {
        return false;
    };
    let interpreter = interpreter.rsplit('/').next().unwrap_or("");
    let script_ok = script == "muse-mac" || script.ends_with("/muse-mac");
    let direct = interpreter == "muse-mac" && script == "run";
    direct || (interpreter.starts_with("python") && script_ok && mode == "run")
}

fn foreign_gadget_running() -> bool {
    let Ok(out) = Command::new("/bin/ps").args(["-axo", "args="]).output() else { return false };
    String::from_utf8_lossy(&out.stdout).lines().any(|line| is_gadget_command(line.trim()))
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
        let shown: Vec<_> = conversation(&history, 10).into_iter().map(|m| m.key).collect();
        // b and c are the same turns as 7:1 and 7:2; d is far apart in time, so it stays.
        assert_eq!(shown, vec!["endo:a", "7:1", "7:2", "7:3", "endo:d"]);
        assert_eq!(conversation(&history, 2).len(), 2);
    }

    #[test]
    fn loaded_history_settles_unfinished_messages() {
        let mut history = vec![
            Message { key: "1:1".into(), role: "muse".into(), text: "x".into(), status: "streaming".into(), at: 0, mine: None, channel: None, server_id: None },
            Message { key: "1:2".into(), role: "you".into(), text: "y".into(), status: "sending".into(), at: 0, mine: None, channel: None, server_id: None },
        ];
        settle_loaded(&mut history);
        assert_eq!(history[0].status, "done");
        assert_eq!(history[1].status, "unknown");
    }
}
