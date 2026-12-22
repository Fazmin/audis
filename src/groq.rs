//! Speech-to-text and text clean-up back ends: Groq's Whisper and chat APIs, or any local
//! command that prints a transcript.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const TRANSCRIBE_URL: &str = "https://api.groq.com/openai/v1/audio/transcriptions";
const CHAT_URL: &str = "https://api.groq.com/openai/v1/chat/completions";
pub const WHISPER_MODEL: &str = "whisper-large-v3-turbo";
pub const SMALL_MODEL: &str = "openai/gpt-oss-20b";
pub const BIG_MODEL: &str = "openai/gpt-oss-120b";

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .http_status_as_error(false)
        .user_agent("Audis/2")
        .build()
        .into()
});

pub fn key_looks_valid(key: &str) -> bool {
    key.len() >= 20 && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn api_error(status: u16, body: &str) -> String {
    let msg = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| body.chars().take(200).collect());
    match status {
        401 => format!("Groq rejected the API key ({msg})"),
        429 => format!("Groq rate limit reached ({msg})"),
        _ => format!("Groq error {status}: {msg}"),
    }
}

fn post(url: &str, key: &str, content_type: &str, body: &[u8], timeout: Duration) -> Result<String, String> {
    let mut resp = AGENT
        .post(url)
        .header("Authorization", &format!("Bearer {key}"))
        .header("Content-Type", content_type)
        .config()
        .timeout_global(Some(timeout))
        .build()
        .send(body)
        .map_err(|e| format!("Could not reach Groq: {e}"))?;
    let status = resp.status().as_u16();
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Could not read Groq's reply: {e}"))?;
    if (200..300).contains(&status) { Ok(text) } else { Err(api_error(status, &text)) }
}

pub fn transcribe(key: &str, wav: &[u8], lang: &str, hint: &str) -> Result<String, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let boundary = format!("----audis{nanos:x}{:x}", std::process::id());
    let mut body = Vec::with_capacity(wav.len() + 1024);
    let mut field = |name: &str, value: &str| {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes(),
        );
    };
    field("model", WHISPER_MODEL);
    field("response_format", "text");
    if lang != "auto" && !lang.is_empty() {
        field("language", lang);
    }
    if !hint.is_empty() {
        field("prompt", hint);
    }
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes(),
    );
    body.extend_from_slice(wav);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let text = post(
        TRANSCRIBE_URL,
        key,
        &format!("multipart/form-data; boundary={boundary}"),
        &body,
        Duration::from_secs(60),
    )?;
    Ok(text.trim().to_string())
}

pub fn chat(key: &str, model: &str, prompt: &str) -> Result<String, String> {
    let req = serde_json::json!({
        "model": model,
        "temperature": 0.2,
        "reasoning_effort": "low",
        "max_completion_tokens": 2000,
        "messages": [{ "role": "user", "content": prompt }],
    });
    let text = post(CHAT_URL, key, "application/json", req.to_string().as_bytes(), Duration::from_secs(25))?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|_| "bad reply from Groq".to_string())?;
    match v["choices"][0]["message"]["content"].as_str() {
        Some(t) if !t.trim().is_empty() => Ok(t.trim().to_string()),
        _ => Err(v["error"]["message"].as_str().unwrap_or("empty reply").to_string()),
    }
}

/// Run the user's local command with `{file}` replaced by the WAV path; stdout is the transcript.
pub fn transcribe_local(template: &str, wav_path: &Path) -> Result<String, String> {
    let cmd = template.split("{file}").collect::<Vec<_>>().join(&wav_path.display().to_string());
    let (code, stdout, stderr) = run_shell(&cmd, Duration::from_secs(180))?;
    if code != 0 && stdout.trim().is_empty() {
        let err = if stderr.trim().is_empty() { "Local command failed".to_string() } else { stderr };
        return Err(err.chars().take(200).collect());
    }
    Ok(crate::text::strip_timestamps(&stdout))
}

fn run_shell(cmd: &str, timeout: Duration) -> Result<(i32, String, String), String> {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd");
        c.raw_arg(format!("/S /C \"{cmd}\"")).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(cmd);
        c
    };
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not run the local command: {e}"))?;
    let mut out = child.stdout.take().expect("piped stdout");
    let mut err = child.stderr.take().expect("piped stderr");
    let out_t = std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = out.read_to_end(&mut s);
        String::from_utf8_lossy(&s).into_owned()
    });
    let err_t = std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = err.read_to_end(&mut s);
        String::from_utf8_lossy(&s).into_owned()
    });
    let started = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            break st;
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("The local command took longer than {} s and was stopped.", timeout.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stdout = out_t.join().unwrap_or_default();
    let stderr = err_t.join().unwrap_or_default();
    Ok((status.code().unwrap_or(1), stdout, stderr))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_format() {
        assert!(key_looks_valid("gsk_abcdefghijklmnopqrstuvwxyz0123"));
        assert!(!key_looks_valid("short"));
        assert!(!key_looks_valid("gsk_abcdefghijklmnop qrstuvwxyz"));
    }

    #[test]
    fn errors_are_readable() {
        let e = api_error(401, r#"{"error":{"message":"Invalid API Key","type":"invalid_request_error"}}"#);
        assert_eq!(e, "Groq rejected the API key (Invalid API Key)");
    }

    /// Talks to the real API with a bogus key: checks TLS, the multipart body and error handling.
    #[test]
    #[ignore = "needs the network"]
    fn groq_rejects_a_bogus_key() {
        let key = "gsk_not_a_real_key_000000000000";
        let e = transcribe(key, &[0; 44], "en", "").unwrap_err();
        assert!(e.contains("rejected the API key"), "{e}");
        let e = chat(key, SMALL_MODEL, "hi").unwrap_err();
        assert!(e.contains("rejected the API key"), "{e}");
    }

    #[cfg(unix)]
    #[test]
    fn local_command_runs_with_file() {
        let out = transcribe_local("printf '[00:00.000 --> 00:01.000] hello from %s' {file}", Path::new("x.wav")).unwrap();
        assert_eq!(out, "hello from x.wav");
    }
}
