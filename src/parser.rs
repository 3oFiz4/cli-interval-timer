use crate::timer::TimerSpec;
use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    EmptyInput,
    InvalidTimeFormat(String),
    ZeroOrMissingDuration(String),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyInput => write!(f, "No timer intervals provided."),
            Self::InvalidTimeFormat(arg) => write!(f, "Invalid time format in: {arg}"),
            Self::ZeroOrMissingDuration(arg) => {
                write!(f, "No valid h/m/s duration components found in: {arg}")
            }
        }
    }
}

impl std::error::Error for ParseError {}

/// Object-oriented parser encapsulating template expansion and forgiving interval syntax parsing.
///
/// Handles both quoted and shell-stripped forms (e.g., `5h'Break'`, `5hBreak`, `5h Break`,
/// `1h 20m 'Focus' [bowl]`, `1.5h'Study'`, `05:30'Stretch'`, `5m[bowl]'Break'`).
#[derive(Debug, Default)]
pub struct TimerParser;

impl TimerParser {
    pub fn new() -> Self {
        Self
    }

    /// Expands `{template_name}` placeholders using saved templates.
    pub fn expand_templates(&self, input: &str, templates: &BTreeMap<String, String>) -> String {
        let mut expanded = input.to_string();
        for (key, value) in templates {
            let tag = format!("{{{key}}}");
            if expanded.contains(&tag) {
                expanded = expanded.replace(&tag, value);
            }
        }
        expanded
    }

    /// Parses a `-`-separated sequence like `1h20m'X'[bowl] - 5m'Y'[bell]`.
    /// Hyphens inside `'...'`, `"..."`, or `[...]` are preserved as part of labels/ringtones.
    pub fn parse_sequence(&self, input: &str) -> Result<Vec<TimerSpec>, ParseError> {
        let mut specs = Vec::new();
        for raw_item in split_outside_delimiters(input, '-') {
            let item = raw_item.trim();
            if item.is_empty() {
                continue;
            }
            specs.push(self.parse_argument(item)?);
        }
        if specs.is_empty() {
            return Err(ParseError::EmptyInput);
        }
        Ok(specs)
    }

    /// Parses a single interval token: `<duration>['label' | "label" | label] [[ringtone]]`.
    pub fn parse_argument(&self, arg: &str) -> Result<TimerSpec, ParseError> {
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            return Err(ParseError::InvalidTimeFormat(arg.to_string()));
        }

        let (duration, consumed) = self
            .parse_leading_colon_duration(trimmed)
            .or_else(|| self.parse_leading_unit_duration(trimmed))
            .ok_or_else(|| {
                if trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                    ParseError::ZeroOrMissingDuration(arg.to_string())
                } else {
                    ParseError::InvalidTimeFormat(arg.to_string())
                }
            })?;

        let rest = &trimmed[consumed..];
        let (ringtone, without_ringtone) = extract_and_strip_brackets(rest);
        let label = extract_label(&without_ringtone);

        Ok(TimerSpec::new(duration, label, ringtone))
    }

    /// Parses leading `MM:SS` or `HH:MM:SS` durations (e.g., `05:30'Stretch'`, `1:20:00 Break`).
    fn parse_leading_colon_duration(&self, s: &str) -> Option<(u64, usize)> {
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b':') {
            i += 1;
        }
        let token = &s[..i];
        if !token.contains(':') {
            return None;
        }
        let parts: Vec<&str> = token.split(':').collect();
        if parts.len() != 2 && parts.len() != 3 {
            return None;
        }
        if parts.iter().any(|p| p.is_empty()) {
            return None;
        }
        let nums: Vec<u64> = parts.iter().map(|p| p.parse::<u64>().ok()).collect::<Option<_>>()?;
        let total = match nums.as_slice() {
            [m, sec] => m.saturating_mul(60).saturating_add(*sec),
            [h, m, sec] => h
                .saturating_mul(3600)
                .saturating_add(m.saturating_mul(60))
                .saturating_add(*sec),
            _ => return None,
        };
        Some((total, i))
    }

    /// Greedily parses one or more `<number><h|m|s>` chunks from the start of `s`.
    ///
    /// Supports decimal numbers (e.g., `1.5h`), uppercase units (`5H`), compact labels
    /// resulting from shell quote stripping (`5hBreak`, `1h20mX[bowl]`), and space-separated
    /// duration chunks (`1h 20m Break`) without misinterpreting labels like `5m 1st Session`.
    fn parse_leading_unit_duration(&self, s: &str) -> Option<(u64, usize)> {
        let mut total_secs: f64 = 0.0;
        let mut pos = 0;
        let mut chunks = 0usize;

        loop {
            let after_ws = skip_ws(s, pos);
            let had_ws = after_ws > pos;

            // If there was whitespace after a valid chunk, only consume the next chunk
            // if it is a standalone duration token (not something like `1st`).
            let Some((chunk_secs, next_pos)) = parse_single_unit_chunk(s, after_ws, had_ws) else {
                break;
            };

            total_secs += chunk_secs;
            pos = next_pos;
            chunks += 1;
        }

        if chunks == 0 {
            return None;
        }

        Some((total_secs.round() as u64, pos))
    }
}

fn skip_ws(s: &str, mut pos: usize) -> usize {
    while let Some(ch) = s[pos..].chars().next() {
        if ch.is_whitespace() {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    pos
}

/// Parses `<digits>[.<digits>]<h|m|s>` starting at `start`.
/// When `require_clean_boundary` is true (after whitespace), the character following the
/// unit must not be an alphabetic character (prevents `5m 1st Session` from eating `1s`).
fn parse_single_unit_chunk(
    s: &str,
    start: usize,
    require_clean_boundary: bool,
) -> Option<(f64, usize)> {
    let bytes = s.as_bytes();
    let mut i = start;
    let mut has_digits = false;
    let mut seen_dot = false;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() {
            has_digits = true;
            i += 1;
        } else if b == b'.' && !seen_dot && has_digits {
            // Only consume '.' if followed by at least one digit.
            if i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
                seen_dot = true;
                i += 1;
            } else {
                break;
            }
        } else {
            break;
        }
    }

    if !has_digits || i >= bytes.len() {
        return None;
    }

    let num: f64 = s[start..i].parse().ok()?;
    let unit = bytes[i].to_ascii_lowercase();
    let multiplier = match unit {
        b'h' => 3600.0,
        b'm' => 60.0,
        b's' => 1.0,
        _ => return None,
    };

    let after_unit = i + 1;
    if require_clean_boundary {
        if let Some(next_ch) = s[after_unit..].chars().next() {
            if next_ch.is_alphabetic() {
                return None;
            }
        }
    }

    Some((num * multiplier, after_unit))
}

fn extract_and_strip_brackets(text: &str) -> (Option<String>, String) {
    if let Some(open_idx) = text.find('[') {
        let content_start = open_idx + 1;
        if let Some(rel_close) = text[content_start..].find(']') {
            let close_idx = content_start + rel_close;
            let ringtone = text[content_start..close_idx].trim();
            let mut stripped = String::with_capacity(text.len());
            stripped.push_str(&text[..open_idx]);
            stripped.push_str(&text[close_idx + 1..]);
            let ringtone_opt = if ringtone.is_empty() {
                None
            } else {
                Some(ringtone.to_string())
            };
            return (ringtone_opt, stripped);
        }
    }
    (None, text.to_string())
}

fn extract_label(text: &str) -> String {
    if let Some(quoted) = extract_between(text, '\'', '\'') {
        let trimmed = quoted.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Some(quoted) = extract_between(text, '"', '"') {
        let trimmed = quoted.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let unquoted = text.trim().trim_matches(|c| c == '\'' || c == '"').trim();
    if unquoted.is_empty() {
        "Timer".to_string()
    } else {
        unquoted.to_string()
    }
}

fn split_outside_delimiters(input: &str, sep: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut in_single = false;
    let mut in_double = false;
    let mut bracket_depth: usize = 0;

    for (idx, ch) in input.char_indices() {
        match ch {
            '\'' if !in_double && bracket_depth == 0 => in_single = !in_single,
            '"' if !in_single && bracket_depth == 0 => in_double = !in_double,
            '[' if !in_single && !in_double => bracket_depth += 1,
            ']' if !in_single && !in_double && bracket_depth > 0 => bracket_depth -= 1,
            c if c == sep && !in_single && !in_double && bracket_depth == 0 => {
                parts.push(&input[start..idx]);
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&input[start..]);
    parts
}

fn extract_between(text: &str, open: char, close: char) -> Option<&str> {
    let start = text.find(open)? + open.len_utf8();
    let end = text[start..].find(close)?;
    Some(&text[start..start + end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_interval_with_label_and_ringtone() {
        let parser = TimerParser::new();
        let spec = parser.parse_argument("1h20m'X'[bowl]").unwrap();
        assert_eq!(spec.duration_secs(), 4800);
        assert_eq!(spec.label(), "X");
        assert_eq!(spec.ringtone(), Some("bowl"));
    }

    #[test]
    fn parses_space_before_ringtone() {
        let parser = TimerParser::new();
        let spec = parser.parse_argument("1m20s'TEST' [bowl]").unwrap();
        assert_eq!(spec.duration_secs(), 80);
        assert_eq!(spec.label(), "TEST");
        assert_eq!(spec.ringtone(), Some("bowl"));
    }

    #[test]
    fn parses_shell_stripped_quoted_labels() {
        let parser = TimerParser::new();

        // Simulates PowerShell/bash stripping single quotes from: tm 5h'Break'
        let spec = parser.parse_argument("5hBreak").unwrap();
        assert_eq!(spec.duration_secs(), 5 * 3600);
        assert_eq!(spec.label(), "Break");
        assert_eq!(spec.ringtone(), None);

        // Label starting with 'S' (same letter as seconds unit)
        let sleep = parser.parse_argument("5hSleep").unwrap();
        assert_eq!(sleep.duration_secs(), 5 * 3600);
        assert_eq!(sleep.label(), "Sleep");

        // Shell-stripped with ringtone
        let combo = parser.parse_argument("1h20mFocus[bowl]").unwrap();
        assert_eq!(combo.duration_secs(), 4800);
        assert_eq!(combo.label(), "Focus");
        assert_eq!(combo.ringtone(), Some("bowl"));
    }

    #[test]
    fn parses_space_separated_units_and_unquoted_labels() {
        let parser = TimerParser::new();

        let spec = parser.parse_argument("1h 20m Deep Work [bowl]").unwrap();
        assert_eq!(spec.duration_secs(), 4800);
        assert_eq!(spec.label(), "Deep Work");
        assert_eq!(spec.ringtone(), Some("bowl"));

        // Must not mistake "1st" for "1s" + "t"
        let ordinal = parser.parse_argument("5m 1st Session").unwrap();
        assert_eq!(ordinal.duration_secs(), 300);
        assert_eq!(ordinal.label(), "1st Session");
    }

    #[test]
    fn parses_double_quotes_reordered_ringtone_decimals_and_colon_times() {
        let parser = TimerParser::new();

        let dq = parser.parse_argument("5h\"Break\"").unwrap();
        assert_eq!(dq.duration_secs(), 18000);
        assert_eq!(dq.label(), "Break");

        let reordered = parser.parse_argument("5m[bowl]'Break'").unwrap();
        assert_eq!(reordered.duration_secs(), 300);
        assert_eq!(reordered.label(), "Break");
        assert_eq!(reordered.ringtone(), Some("bowl"));

        let decimal = parser.parse_argument("1.5h'Study'[bell]").unwrap();
        assert_eq!(decimal.duration_secs(), 5400);
        assert_eq!(decimal.label(), "Study");
        assert_eq!(decimal.ringtone(), Some("bell"));

        let mmss = parser.parse_argument("05:30'Stretch'[bell]").unwrap();
        assert_eq!(mmss.duration_secs(), 330);
        assert_eq!(mmss.label(), "Stretch");

        let hhmmss = parser.parse_argument("1:20:00 Deep Work").unwrap();
        assert_eq!(hhmmss.duration_secs(), 4800);
        assert_eq!(hhmmss.label(), "Deep Work");

        let upper = parser.parse_argument("2H15M'Work'").unwrap();
        assert_eq!(upper.duration_secs(), 8100);
        assert_eq!(upper.label(), "Work");
    }

    #[test]
    fn parses_defaults_when_label_and_ringtone_omitted() {
        let parser = TimerParser::new();
        let spec = parser.parse_argument("45s").unwrap();
        assert_eq!(spec.duration_secs(), 45);
        assert_eq!(spec.label(), "Timer");
        assert_eq!(spec.ringtone(), None);
    }

    #[test]
    fn expands_and_parses_template_sequence() {
        let parser = TimerParser::new();
        let mut templates = BTreeMap::new();
        templates.insert(
            "meditation_hour".to_string(),
            "10s'Ready'[bowl]-30m'1st Session'[bowl]-30m'2nd Session'[tingle]".to_string(),
        );
        let expanded = parser.expand_templates("{meditation_hour}", &templates);
        let specs = parser.parse_sequence(&expanded).unwrap();
        assert_eq!(specs.len(), 3);
        assert_eq!(specs[0].duration_secs(), 10);
        assert_eq!(specs[1].label(), "1st Session");
        assert_eq!(specs[2].ringtone(), Some("tingle"));
    }

    #[test]
    fn preserves_hyphens_inside_quotes_and_brackets() {
        let parser = TimerParser::new();
        let specs = parser
            .parse_sequence("5m'Warm-up'[hi-bell] - 10m'Cool-down'[bowl]")
            .unwrap();
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].label(), "Warm-up");
        assert_eq!(specs[0].ringtone(), Some("hi-bell"));
        assert_eq!(specs[1].label(), "Cool-down");
        assert_eq!(specs[1].ringtone(), Some("bowl"));
    }

    #[test]
    fn rejects_invalid_format() {
        let parser = TimerParser::new();
        assert!(parser.parse_argument("abc'Test'").is_err());
        assert!(parser.parse_argument("10").is_err());
        assert!(parser.parse_argument("5x'Break'").is_err());
    }
}
