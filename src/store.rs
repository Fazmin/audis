//! Persisted state, in `~/.audis/audis-data.json`. The app used to be called Voxa; on first run the
//! data is imported from `~/.voxa/voxa-data.json`. The JSON layout matches the old Electron build's,
//! so existing history, dictionary, snippets and settings carry over unchanged. Fields this
//! version does not know about are kept and written back.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub engine: String,
    pub groq_key: String,
    pub local_cmd: String,
    pub hold_keys: Vec<String>,
    pub mic: String,
    pub mode: String,
    pub auto_paste: bool,
    pub ai_clean: bool,
    pub notify: bool,
    pub custom: String,
    pub wake: String,
    pub lang: String,
    pub hands: bool,
    /// "dark" or "light".
    pub theme: String,
    /// Where the recording pill shows; one of `PILL_SPOTS`.
    pub pill: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            engine: "groq".into(),
            groq_key: String::new(),
            local_cmd: default_local_cmd().into(),
            hold_keys: vec!["ControlLeft".into(), "AltLeft".into()],
            mic: String::new(),
            mode: "clean".into(),
            auto_paste: true,
            ai_clean: true,
            notify: false,
            custom: "Write like a confident founder: short sentences, no fluff.".into(),
            wake: "Audis".into(),
            lang: "en".into(),
            hands: true,
            theme: "dark".into(),
            pill: "bottom-center".into(),
            extra: Map::new(),
        }
    }
}

/// Places for the recording pill: saved id, then the name shown in Settings.
pub const PILL_SPOTS: [(&str, &str); 5] = [
    ("top-left", "Top left"),
    ("top-right", "Top right"),
    ("bottom-left", "Bottom left"),
    ("bottom-center", "Bottom center"),
    ("bottom-right", "Bottom right"),
];

impl Config {
    pub fn light(&self) -> bool {
        self.theme == "light"
    }

    pub fn flip_theme(&mut self) {
        self.theme = if self.light() { "dark" } else { "light" }.into();
    }
}

fn default_local_cmd() -> &'static str {
    if cfg!(windows) {
        r#"whisper-cli -m "%USERPROFILE%\whisper\ggml-base.en.bin" -f "{file}" -nt -np"#
    } else {
        r#"whisper-cli -m "$HOME/whisper/ggml-base.en.bin" -f "{file}" -nt -np"#
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HistEntry {
    /// Unix time in milliseconds; also the entry's id.
    pub t: i64,
    pub raw: String,
    pub out: String,
    pub words: u32,
    /// Word count of the raw transcript (used for words-per-minute).
    pub rw: u32,
    pub secs: f64,
    pub mode: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DictEntry {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    pub trigger: String,
    pub text: String,
}

/// Seconds of audio sent to Groq at time `t`, for the rolling usage bars.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub t: i64,
    pub secs: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub cfg: Config,
    pub hist: Vec<HistEntry>,
    pub dict: Vec<DictEntry>,
    pub snips: Vec<Snippet>,
    #[serde(rename = "use")]
    pub usage: Vec<Usage>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            cfg: Config::default(),
            hist: Vec::new(),
            dict: vec![
                DictEntry { from: "claude code".into(), to: "Claude Code".into() },
                DictEntry { from: "n eight n".into(), to: "n8n".into() },
                DictEntry { from: "go high level".into(), to: "GoHighLevel".into() },
            ],
            snips: vec![Snippet {
                trigger: "my booking link".into(),
                text: "You can grab a time that works for you here: https://cal.com/your-link".into(),
            }],
            usage: Vec::new(),
            extra: Map::new(),
        }
    }
}

pub const MAX_HISTORY: usize = 500;

impl Store {
    /// First run under the new name: import the old app's data, leaving the original untouched.
    /// Returns a note for the log if anything was imported.
    pub fn import_voxa(dir: &Path, old_dir: &Path) -> Option<String> {
        let old = old_dir.join("voxa-data.json");
        if data_file(dir).exists() || !old.exists() {
            return None;
        }
        if let Err(e) = std::fs::copy(&old, data_file(dir)) {
            return Some(format!("could not import {}: {e}", old.display()));
        }
        let (mut s, err) = Self::load(dir);
        if err.is_none() && s.cfg.wake.eq_ignore_ascii_case("voxa") {
            // The old default wake name; people who chose their own keep it.
            s.cfg.wake = Config::default().wake;
            let _ = s.write(dir);
        }
        Some(format!("imported settings and history from {}", old.display()))
    }

    pub fn load(dir: &Path) -> (Self, Option<String>) {
        let path = data_file(dir);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(_) => return (Self::default(), None),
        };
        match serde_json::from_str::<Store>(&text) {
            Ok(mut s) => {
                // The artifact-only "Claude built-in dictation" engine does not exist here.
                if s.cfg.engine != "groq" && s.cfg.engine != "local" {
                    s.cfg.engine = "groq".into();
                }
                if s.cfg.hold_keys.is_empty() {
                    s.cfg.hold_keys = Config::default().hold_keys;
                }
                if !crate::text::MODES.iter().any(|m| m.id == s.cfg.mode) {
                    s.cfg.mode = "clean".into();
                }
                (s, None)
            }
            Err(e) => {
                // Keep the unreadable file instead of overwriting it with defaults.
                let backup = dir.join("audis-data.broken.json");
                let _ = std::fs::copy(&path, &backup);
                (
                    Self::default(),
                    Some(format!("could not read {} ({e}); a copy was saved as {}", path.display(), backup.display())),
                )
            }
        }
    }

    pub fn write(&self, dir: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string(self).map_err(std::io::Error::other)?;
        let tmp = dir.join("audis-data.json.tmp");
        write_private(&tmp, json.as_bytes())?;
        std::fs::rename(&tmp, data_file(dir))
    }
}

/// The data file holds the Groq key and everything dictated, so only the user may read it.
/// (On Windows the profile folder is already private.)
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path)?;
    f.write_all(bytes)
}

pub fn data_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".audis")
}

pub fn voxa_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".voxa")
}

fn data_file(dir: &Path) -> PathBuf {
    dir.join("audis-data.json")
}

/// Writes the store on a background thread, 250 ms after the last change.
pub fn spawn_saver(write: impl Fn() + Send + 'static) -> Sender<()> {
    let (tx, rx) = mpsc::channel::<()>();
    std::thread::Builder::new()
        .name("audis-saver".into())
        .spawn(move || {
            while rx.recv().is_ok() {
                loop {
                    match rx.recv_timeout(Duration::from_millis(250)) {
                        Ok(()) => continue,
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => {
                            write();
                            return;
                        }
                    }
                }
                write();
            }
        })
        .expect("spawn saver thread");
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_old_voxa_data_once() {
        let root = std::env::temp_dir().join(format!("audis-import-{}", std::process::id()));
        let (new, old) = (root.join(".audis"), root.join(".voxa"));
        std::fs::create_dir_all(&new).unwrap();
        std::fs::create_dir_all(&old).unwrap();
        assert!(Store::import_voxa(&new, &old).is_none(), "nothing to import");
        let json = r#"{"cfg":{"groqKey":"gsk_x","wake":"Voxa"},"hist":[{"t":5,"out":"Hi."}]}"#;
        std::fs::write(old.join("voxa-data.json"), json).unwrap();
        assert!(Store::import_voxa(&new, &old).is_some());
        let (mut s, _) = Store::load(&new);
        assert_eq!((s.cfg.groq_key.as_str(), s.cfg.wake.as_str(), s.hist[0].t), ("gsk_x", "Audis", 5));
        assert_eq!(std::fs::read_to_string(old.join("voxa-data.json")).unwrap(), json);
        s.cfg.wake = "Bob".into();
        s.write(&new).unwrap();
        assert!(Store::import_voxa(&new, &old).is_none(), "never overwrites newer data");
        assert_eq!(Store::load(&new).0.cfg.wake, "Bob");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn reads_electron_data_and_keeps_unknown_fields() {
        let json = r#"{"cfg":{"engine":"builtin","groqKey":"gsk_x","hotkey":"CmdOrCtrl+Shift+Space","holdKeys":["F9"],"hands":false},
            "hist":[{"t":1734000000000,"raw":"hi","out":"Hi.","words":1,"rw":1,"secs":1.5,"mode":"clean"}],
            "dict":[],"snips":[],"use":[{"t":1,"secs":2.5}],"later":42}"#;
        let dir = std::env::temp_dir().join(format!("audis-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("audis-data.json"), json).unwrap();
        let (s, err) = Store::load(&dir);
        assert!(err.is_none());
        assert_eq!(s.cfg.engine, "groq");
        assert_eq!(s.cfg.hold_keys, vec!["F9"]);
        assert!(!s.cfg.hands);
        assert!(s.cfg.auto_paste, "missing fields take defaults");
        assert_eq!(s.hist[0].out, "Hi.");
        assert!(s.dict.is_empty(), "an empty list in the file stays empty");
        assert_eq!(s.usage[0].secs, 2.5);
        assert!(!s.cfg.light(), "old data opens in dark mode");
        let mut s = s;
        s.cfg.flip_theme();
        s.write(&dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("audis-data.json")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "the file holds an API key");
        }
        let back: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("audis-data.json")).unwrap()).unwrap();
        assert_eq!(back["later"], 42);
        assert_eq!(back["cfg"]["theme"], "light");
        assert_eq!(back["cfg"]["hotkey"], "CmdOrCtrl+Shift+Space");
        assert_eq!(back["use"][0]["secs"], 2.5);
        std::fs::remove_dir_all(&dir).ok();
    }
}
