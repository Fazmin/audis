//! Text clean-up that runs on every dictation: voice commands, dictionary, snippets,
//! filler-word removal and the prompts used for AI clean-up and Command Mode.

use crate::store::{DictEntry, Snippet};
use regex::{NoExpand, Regex, RegexBuilder};
use std::sync::LazyLock;

pub struct Mode {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub prompt: &'static str,
}

pub const MODES: [Mode; 7] = [
    Mode {
        id: "clean",
        name: "Clean",
        desc: "Removes ums and repeats, fixes punctuation. Keeps your words.",
        prompt: "Clean up this dictated text: remove filler words (um, uh, like, you know), false starts and repetitions, fix punctuation, capitalization and obvious mis-hearings. Keep the speaker's wording, tone and meaning. If the speaker corrects themselves (\"no wait, I mean…\"), keep only the correction.",
    },
    Mode {
        id: "email",
        name: "Email",
        desc: "Polished, friendly and professional, with paragraphs.",
        prompt: "Turn this dictated text into a polished, friendly, professional email body. Use short paragraphs. Keep every fact and request. Do not invent a subject, names or a signature that were not said.",
    },
    Mode {
        id: "chat",
        name: "Chat",
        desc: "Short and casual for Slack, Discord or texts.",
        prompt: "Turn this dictated text into a short, casual chat message for Slack or a text. Lowercase is fine, no greeting or sign-off, keep it brief and natural.",
    },
    Mode {
        id: "prompt",
        name: "AI prompt",
        desc: "Clear, structured instructions for Claude Code, Cursor or ChatGPT.",
        prompt: "Turn this dictated text into a clear, well-structured prompt for an AI coding assistant. Keep every requirement, file name and technical term exactly. Use short paragraphs or a numbered list of steps where it helps. Do not add requirements that were not said.",
    },
    Mode {
        id: "notes",
        name: "Notes",
        desc: "Bullet points you can scan later.",
        prompt: "Turn this dictated text into concise bullet-point notes using \"- \" bullets. Keep every fact, number, name and action item.",
    },
    Mode { id: "custom", name: "Custom", desc: "Your own instructions, below.", prompt: "" },
    Mode { id: "raw", name: "Raw", desc: "Exactly what the engine heard. No AI.", prompt: "" },
];

pub fn mode(id: &str) -> Option<&'static Mode> {
    MODES.iter().find(|m| m.id == id)
}

pub fn mode_name(id: &str) -> &str {
    mode(id).map_or(id, |m| m.name)
}

pub const SMART: &str = "Also: if the speaker corrects themselves (\"actually\", \"I mean\", \"no wait\", \"scratch that\"), keep only the corrected version. If they list things with number or sequence words (\"one … two …\", \"first … second …\"), format them as a numbered list with one item per line. Keep the tokens [[NL]] and [[NP]] exactly as written.";

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid regex")
}

static FILL: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)\b(um+|uh+|erm|uhm|you know|i mean|sort of|kind of)\b[,.]?\s*"));
static NEEDAI: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)\b(actually|i mean|no wait|scratch that|rather)\b|\b(one|first)\b.*\b(two|second)\b")
});
static SPACE_BEFORE_PUNCT: LazyLock<Regex> = LazyLock::new(|| re(r"\s+([,.!?])"));
static MULTI_SPACE: LazyLock<Regex> = LazyLock::new(|| re(r"\s{2,}"));
static PRESS_ENTER: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)[\s,.]*\b(press|hit)\s+enter\b[\s.!]*$"));
static NEW_PARAGRAPH: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)[\s,.]*\bnew\s+paragraph\b[\s,.]*"));
static NEW_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)[\s,.]*\b(new\s+line|next\s+line)\b[\s,.]*"));
static TOKEN_NP: LazyLock<Regex> = LazyLock::new(|| re(r"\s*\[\[NP\]\]\s*"));
static TOKEN_NL: LazyLock<Regex> = LazyLock::new(|| re(r"\s*\[\[NL\]\]\s*"));
static LOWER_AFTER_NL: LazyLock<Regex> = LazyLock::new(|| re(r"\n([a-z])"));
static TRAILING_TOKENS: LazyLock<Regex> = LazyLock::new(|| re(r"(\[\[N[PL]\]\]\s*)+$"));
static TIMESTAMPS: LazyLock<Regex> = LazyLock::new(|| re(r"\[[\d:.\s\->]+\]"));
static WHITESPACE: LazyLock<Regex> = LazyLock::new(|| re(r"\s+"));

pub fn words(s: &str) -> u32 {
    s.split_whitespace().count() as u32
}

fn whole_word(phrase: &str, suffix: &str) -> Option<Regex> {
    RegexBuilder::new(&format!(r"\b{}\b{suffix}", regex::escape(phrase)))
        .case_insensitive(true)
        .build()
        .ok()
}

/// Replace "heard as" phrases with their dictionary spelling. Replacement text is literal.
pub fn apply_dict(s: &str, dict: &[DictEntry]) -> String {
    let mut s = s.to_string();
    for d in dict.iter().filter(|d| !d.from.trim().is_empty()) {
        if let Some(r) = whole_word(d.from.trim(), "") {
            s = r.replace_all(&s, NoExpand(&d.to)).into_owned();
        }
    }
    s
}

/// Expand spoken snippet triggers (and swallow a full stop right after the trigger).
pub fn apply_snips(s: &str, snips: &[Snippet]) -> String {
    let mut s = s.to_string();
    for n in snips.iter().filter(|n| !n.trigger.trim().is_empty()) {
        if let Some(r) = whole_word(n.trigger.trim(), "[.!]?") {
            s = r.replace_all(&s, NoExpand(&n.text)).into_owned();
        }
    }
    s
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Offline clean-up: drop fillers, tidy spacing, capitalise, end with punctuation.
pub fn basic(s: &str) -> String {
    let s = FILL.replace_all(s, "");
    let s = SPACE_BEFORE_PUNCT.replace_all(&s, "$1");
    let s = MULTI_SPACE.replace_all(&s, " ");
    let s = s.trim();
    if s.is_empty() {
        return String::new();
    }
    let mut s = upper_first(s);
    if !s.ends_with(['.', '!', '?']) {
        s.push('.');
    }
    s
}

/// "new line" / "new paragraph" become tokens; a trailing "press enter" is removed and reported.
pub fn voice_cmds(s: &str) -> (String, bool) {
    let enter = PRESS_ENTER.is_match(s);
    let s = PRESS_ENTER.replace(s, "");
    let s = NEW_PARAGRAPH.replace_all(&s, " [[NP]] ");
    let s = NEW_LINE.replace_all(&s, " [[NL]] ");
    (s.trim().to_string(), enter)
}

/// Remove line-break tokens at the very end and return the break they asked for.
pub fn split_trailing_breaks(s: &str) -> (String, &'static str) {
    match TRAILING_TOKENS.find(s) {
        Some(m) => {
            let trail = if m.as_str().contains("NP") { "\n\n" } else { "\n" };
            (s[..m.start()].to_string(), trail)
        }
        None => (s.to_string(), ""),
    }
}

pub fn fix_tokens(s: &str) -> String {
    let s = TOKEN_NP.replace_all(s, "\n\n");
    let s = TOKEN_NL.replace_all(&s, "\n");
    let s = LOWER_AFTER_NL.replace_all(&s, |c: &regex::Captures<'_>| format!("\n{}", c[1].to_uppercase()));
    s.trim().to_string()
}

pub fn needs_ai(s: &str) -> bool {
    NEEDAI.is_match(s)
}

/// If the transcript starts with "Hey <wake>", return the instruction after it.
pub fn wake_instruction(raw: &str, wake: &str) -> Option<String> {
    let name: String = wake.chars().filter(|c| c.is_alphanumeric() || *c == '_').collect();
    if name.is_empty() {
        return None;
    }
    // Speech-to-text can write "Audis" as "Audi's", so allow an apostrophe between any two letters.
    let name = name.chars().map(|c| regex::escape(&c.to_string())).collect::<Vec<_>>().join("['’]?");
    let r = RegexBuilder::new(&format!(r"^\s*(hey|ok|okay)[,]?\s+{name}\b[,.!]?\s*"))
        .case_insensitive(true)
        .build()
        .ok()?;
    r.find(raw).map(|m| raw[m.end()..].to_string())
}

pub fn clean_prompt(instructions: &str, dict: &[DictEntry], text: &str) -> String {
    let terms = dict.iter().map(|d| d.to.as_str()).collect::<Vec<_>>().join(", ");
    let terms = if terms.is_empty() { "(none)".to_string() } else { terms };
    format!(
        "{instructions}\nSpell these terms exactly: {terms}.\nKeep any URLs or snippet text exactly as written. {SMART}\nReturn ONLY the final text with no preamble, quotes or explanation.\nDictated text:\n\"\"\"{text}\"\"\""
    )
}

pub fn command_prompt(instruction: &str, selection: &str) -> String {
    if selection.is_empty() {
        format!(
            "You are a writing assistant inside a dictation app. Do what this spoken instruction asks and return ONLY the text to insert at the cursor, nothing else (no preamble, no quotes).\nInstruction: {instruction}"
        )
    } else {
        format!(
            "You are a writing assistant inside a dictation app. Apply this spoken instruction to the selected text and return ONLY the rewritten text, nothing else.\nInstruction: {instruction}\nSelected text:\n\"\"\"{selection}\"\"\""
        )
    }
}

/// Vocabulary hint for Whisper: the wake name and the dictionary's spellings, capped at 400 characters.
pub fn whisper_hint(wake: &str, dict: &[DictEntry]) -> String {
    let names = std::iter::once(wake).chain(dict.iter().map(|d| d.to.as_str()));
    let s = names.filter(|n| !n.trim().is_empty()).collect::<Vec<_>>().join(", ");
    s.chars().take(400).collect()
}

/// whisper.cpp-style output: drop "[00:00.000 --> 00:02.000]" stamps and join lines.
pub fn strip_timestamps(s: &str) -> String {
    let s = TIMESTAMPS.replace_all(s, "");
    WHITESPACE.replace_all(&s, " ").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dict() -> Vec<DictEntry> {
        vec![
            DictEntry { from: "claude code".into(), to: "Claude Code".into() },
            DictEntry { from: "n eight n".into(), to: "n8n".into() },
            DictEntry { from: "dollar".into(), to: "$1".into() },
        ]
    }

    #[test]
    fn basic_cleanup() {
        assert_eq!(basic("um so like send it tomorrow"), "So like send it tomorrow.");
        assert_eq!(basic("uh, hello , world  again"), "Hello, world again.");
        assert_eq!(basic("is it done?"), "Is it done?");
        assert_eq!(basic("   "), "");
    }

    #[test]
    fn dictionary_is_whole_word_case_insensitive_and_literal() {
        assert_eq!(apply_dict("open Claude code and n eight n", &dict()), "open Claude Code and n8n");
        assert_eq!(apply_dict("dollars and dollar", &dict()), "dollars and $1");
    }

    #[test]
    fn snippets_expand_and_eat_full_stop() {
        let snips = vec![Snippet { trigger: "my booking link".into(), text: "https://cal.com/x".into() }];
        assert_eq!(apply_snips("Here is my booking link.", &snips), "Here is https://cal.com/x");
    }

    #[test]
    fn voice_commands() {
        let (s, enter) = voice_cmds("Sounds good new line thanks, press enter.");
        assert!(enter);
        assert_eq!(s, "Sounds good [[NL]] thanks");
        assert_eq!(fix_tokens(&basic(&s)), "Sounds good\nThanks.");
        let (s, enter) = voice_cmds("first part new paragraph second part");
        assert!(!enter);
        assert_eq!(fix_tokens(&s), "first part\n\nSecond part");
    }

    #[test]
    fn trailing_breaks() {
        let (s, _) = voice_cmds("hello new line");
        let (s, trail) = split_trailing_breaks(&s);
        assert_eq!(s, "hello ");
        assert_eq!(trail, "\n");
        let (s, trail) = split_trailing_breaks("hi [[NL]] [[NP]] ");
        assert_eq!((s.as_str(), trail), ("hi ", "\n\n"));
    }

    #[test]
    fn wake_phrase() {
        assert_eq!(wake_instruction("Hey Audis, make this formal", "Audis").as_deref(), Some("make this formal"));
        assert_eq!(wake_instruction("okay audis. write a haiku", "Audis").as_deref(), Some("write a haiku"));
        assert_eq!(wake_instruction("hey there audis", "Audis"), None);
        assert_eq!(wake_instruction("hey anything", "!!"), None);
        assert_eq!(wake_instruction("Hey Audi's, make this formal", "Audis").as_deref(), Some("make this formal"));
        assert_eq!(wake_instruction("hey audison is late", "Audis"), None);
    }

    #[test]
    fn needs_ai_detection() {
        assert!(needs_ai("coffee at 2, actually 3"));
        assert!(needs_ai("one eggs two milk"));
        assert!(!needs_ai("send it tomorrow"));
    }

    #[test]
    fn local_output() {
        assert_eq!(
            strip_timestamps("[00:00:00.000 --> 00:00:02.000]  Hello there.\n[00:00:02.000 --> 00:00:03.000] Bye."),
            "Hello there. Bye."
        );
    }
}
