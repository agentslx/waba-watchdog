//! The rule engine: a pure function from a Template draft and the rules of
//! its language to a [`LintReport`].
//!
//! - `phrase`: case-insensitive (simple Unicode case folding, one char to
//!   one char, so offsets stay exact); whole words in spaced languages.
//! - `pattern`: regular expressions, case-insensitive for ASCII letters.
//! - `emoji`: more than `threshold` emojis in the draft flags each one
//!   (a cluster: skin tones, variation selectors, ZWJ sequences, flags).
//! - `url`: links (`https://`, `www.`, `host.tld/path`) holding a term.
//! - `variable_sample`: each `{{n}}` / `{{name}}` without a sample.
//!
//! Variable samples are linted like the text (part `sample`). A finding
//! inside a stronger or equal finding at the same place is dropped.

use regex_lite::{Regex, RegexBuilder};

use crate::domain::entities::lint::{
    Finding, LintLanguage, LintReport, LintRule, Location, Part, RuleKind, Source, TemplateDraft,
    Verdict,
};

/// One text of the draft and where it sits.
struct Text<'a> {
    part: Part,
    index: Option<usize>,
    variable: Option<&'a str>,
    chars: Vec<char>,
}

impl Text<'_> {
    fn location(&self, start: usize, end: usize) -> Location {
        Location {
            part: self.part,
            index: self.index,
            variable: self.variable.map(str::to_owned),
            start,
            end,
        }
    }

    fn slice(&self, start: usize, end: usize) -> String {
        self.chars[start..end].iter().collect()
    }
}

fn texts(draft: &TemplateDraft) -> Vec<Text<'_>> {
    let mut out = Vec::new();
    let text = |part, index, variable, s: &str| Text {
        part,
        index,
        variable,
        chars: s.chars().collect(),
    };
    if let Some(h) = &draft.header {
        out.push(text(Part::Header, None, None, h));
    }
    out.push(text(Part::Body, None, None, &draft.body));
    if let Some(f) = &draft.footer {
        out.push(text(Part::Footer, None, None, f));
    }
    for (i, b) in draft.buttons.iter().enumerate() {
        out.push(text(Part::Button, Some(i), None, b));
    }
    for (name, sample) in &draft.samples {
        out.push(text(Part::Sample, None, Some(name.as_str()), sample));
    }
    out
}

/// Runs every enabled rule of `rules` over every part of `draft` (header,
/// body, footer, buttons, variable samples).
pub fn run_lint(language: LintLanguage, draft: &TemplateDraft, rules: &[LintRule]) -> LintReport {
    let texts = texts(draft);
    let mut found: Vec<(usize, Finding)> = Vec::new();
    for (order, rule) in rules.iter().enumerate().filter(|(_, r)| r.enabled) {
        let spans = match rule.kind {
            RuleKind::Phrase => phrase_spans(language, rule, &texts),
            RuleKind::Pattern => pattern_spans(rule, &texts),
            RuleKind::Emoji => emoji_spans(rule, &texts),
            RuleKind::Url => url_spans(rule, &texts),
            RuleKind::VariableSample => missing_sample_spans(draft, &texts),
        };
        for (t, start, end) in spans {
            let text = &texts[t];
            found.push((
                order,
                Finding {
                    source: Source::Rules,
                    rule_id: Some(rule.id.clone()),
                    signal: rule.signal,
                    severity: rule.severity,
                    location: text.location(start, end),
                    text: text.slice(start, end),
                    rewrite: rule.rewrite.clone(),
                    note: rule.note.clone(),
                },
            ));
        }
    }
    let findings = drop_contained(found);
    LintReport {
        language,
        verdict: Verdict::of(&findings),
        findings,
    }
}

/// (text index, start, end) in chars.
type Span = (usize, usize, usize);

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn phrase_spans(language: LintLanguage, rule: &LintRule, texts: &[Text]) -> Vec<Span> {
    let mut out = Vec::new();
    for (t, text) in texts.iter().enumerate() {
        let hay: Vec<char> = text.chars.iter().copied().map(fold).collect();
        for term in &rule.terms {
            let needle: Vec<char> = term.trim().chars().map(fold).collect();
            if needle.is_empty() || needle.len() > hay.len() {
                continue;
            }
            for start in 0..=hay.len() - needle.len() {
                let end = start + needle.len();
                if hay[start..end] != needle[..] {
                    continue;
                }
                if language.spaced() {
                    let open = !is_word(needle[0]) || start == 0 || !is_word(hay[start - 1]);
                    let close = !is_word(needle[needle.len() - 1])
                        || end == hay.len()
                        || !is_word(hay[end]);
                    if !(open && close) {
                        continue;
                    }
                }
                out.push((t, start, end));
            }
        }
    }
    out
}

/// Byte offset -> char offset in `s`.
fn char_offset(s: &str, byte: usize) -> usize {
    s[..byte].chars().count()
}

fn regex_spans(re: &Regex, texts: &[Text], out: &mut Vec<Span>) {
    for (t, text) in texts.iter().enumerate() {
        let s: String = text.chars.iter().collect();
        for m in re.find_iter(&s) {
            if m.start() < m.end() {
                out.push((t, char_offset(&s, m.start()), char_offset(&s, m.end())));
            }
        }
    }
}

fn pattern_spans(rule: &LintRule, texts: &[Text]) -> Vec<Span> {
    let mut out = Vec::new();
    for term in &rule.terms {
        // Rules are validated when saved; a broken one is skipped.
        if let Ok(re) = RegexBuilder::new(term).case_insensitive(true).build() {
            regex_spans(&re, texts, &mut out);
        }
    }
    out
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF   // pictographs, emoticons, transport, flags, supplemental
        | 0x2600..=0x27BF   // misc symbols, dingbats
        | 0x2B00..=0x2BFF   // stars, arrows (⭐)
        | 0x2300..=0x23FF   // ⌚ ⏰
        | 0x3030 | 0x303D | 0x3297 | 0x3299)
}

/// Joins a cluster: variation selector, keycap, skin tone, tag, ZWJ.
fn is_emoji_modifier(c: char) -> bool {
    matches!(c as u32, 0xFE0F | 0x20E3 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F)
}

fn emoji_spans(rule: &LintRule, texts: &[Text]) -> Vec<Span> {
    let mut out = Vec::new();
    for (t, text) in texts.iter().enumerate() {
        let c = &text.chars;
        let mut i = 0;
        while i < c.len() {
            if !is_emoji(c[i]) || (0x1F3FB..=0x1F3FF).contains(&(c[i] as u32)) {
                i += 1;
                continue;
            }
            let start = i;
            let flag = (0x1F1E6..=0x1F1FF).contains(&(c[i] as u32));
            i += 1;
            if flag && i < c.len() && (0x1F1E6..=0x1F1FF).contains(&(c[i] as u32)) {
                i += 1;
            }
            loop {
                if i < c.len() && is_emoji_modifier(c[i]) {
                    i += 1;
                } else if i + 1 < c.len() && c[i] == '\u{200D}' && is_emoji(c[i + 1]) {
                    i += 2;
                } else {
                    break;
                }
            }
            out.push((t, start, i));
        }
    }
    if out.len() > rule.threshold as usize {
        out
    } else {
        Vec::new()
    }
}

/// Trailing characters that end a sentence, not a link.
fn trim_link(token: &[char]) -> (usize, usize) {
    let mut start = 0;
    let mut end = token.len();
    while start < end && matches!(token[start], '(' | '[' | '<' | '"' | '\'' | '“' | '«') {
        start += 1;
    }
    while end > start
        && matches!(
            token[end - 1],
            '.' | ','
                | ';'
                | ':'
                | '!'
                | '?'
                | ')'
                | ']'
                | '>'
                | '"'
                | '\''
                | '”'
                | '»'
                | '。'
                | '，'
                | '！'
        )
    {
        end -= 1;
    }
    (start, end)
}

fn looks_like_link(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.") {
        return true;
    }
    // host.tld/path
    let Some(slash) = lower.find('/') else {
        return false;
    };
    let host = &lower[..slash];
    host.contains('.')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

fn url_spans(rule: &LintRule, texts: &[Text]) -> Vec<Span> {
    let terms: Vec<String> = rule
        .terms
        .iter()
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    let mut out = Vec::new();
    for (t, text) in texts.iter().enumerate() {
        let c = &text.chars;
        let mut i = 0;
        while i < c.len() {
            if c[i].is_whitespace() {
                i += 1;
                continue;
            }
            let token_start = i;
            while i < c.len() && !c[i].is_whitespace() {
                i += 1;
            }
            let (s, e) = trim_link(&c[token_start..i]);
            let (start, end) = (token_start + s, token_start + e);
            let token: String = c[start..end].iter().collect();
            if !looks_like_link(&token) {
                continue;
            }
            let lower = token.to_lowercase();
            if terms.iter().any(|term| lower.contains(term.as_str())) {
                out.push((t, start, end));
            }
        }
    }
    out
}

fn missing_sample_spans(draft: &TemplateDraft, texts: &[Text]) -> Vec<Span> {
    let Ok(re) = Regex::new(r"\{\{\s*([A-Za-z0-9_]+)\s*\}\}") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (t, text) in texts.iter().enumerate() {
        if !matches!(text.part, Part::Header | Part::Body | Part::Button) {
            continue;
        }
        let s: String = text.chars.iter().collect();
        for caps in re.captures_iter(&s) {
            let (Some(whole), Some(name)) = (caps.get(0), caps.get(1)) else {
                continue;
            };
            let has_sample = draft
                .samples
                .get(name.as_str())
                .is_some_and(|v| !v.trim().is_empty());
            if !has_sample {
                out.push((
                    t,
                    char_offset(&s, whole.start()),
                    char_offset(&s, whole.end()),
                ));
            }
        }
    }
    out
}

/// Drops a finding that lies inside another one at the same place with at
/// least its severity (stronger first, then longer, then rule order), and
/// sorts the rest by place and offset.
fn drop_contained(mut found: Vec<(usize, Finding)>) -> Vec<Finding> {
    found.sort_by(|(oa, a), (ob, b)| {
        b.severity
            .cmp(&a.severity)
            .then((b.location.end - b.location.start).cmp(&(a.location.end - a.location.start)))
            .then(oa.cmp(ob))
            .then(a.location.start.cmp(&b.location.start))
    });
    let mut kept: Vec<Finding> = Vec::new();
    for (_, f) in found {
        let l = &f.location;
        let inside = kept.iter().any(|k| {
            let kl = &k.location;
            kl.part == l.part
                && kl.index == l.index
                && kl.variable == l.variable
                && kl.start <= l.start
                && l.end <= kl.end
        });
        if !inside {
            kept.push(f);
        }
    }
    kept.sort_by(|a, b| a.location.cmp(&b.location).then(a.rule_id.cmp(&b.rule_id)));
    kept
}
