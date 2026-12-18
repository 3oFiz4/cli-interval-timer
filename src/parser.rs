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

/// Object-oriented parser encapsulating template expansion and interval syntax parsing.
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

    /// Parses a semicolon-separated sequence like `1h20m'X'[bowl]; 5m'Y'[bell]`.
    pub fn parse_sequence(&self, input: &str) -> Result<Vec<TimerSpec>, ParseError> {
        let mut specs = Vec::new();
        for raw_item in input.split(';') {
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

    /// Parses a single interval token: `<duration>['label'] [[ringtone]]`.
    pub fn parse_argument(&self, arg: &str) -> Result<TimerSpec, ParseError> {
        let trimmed = arg.trim();
        let time_end = trimmed
            .find(|c: char| c == '\'' || c == '[' || c.is_whitespace())
            .unwrap_or(trimmed.len());
        let time_slice = &trimmed[..time_end];

        if time_slice.is_empty() {
            return Err(ParseError::InvalidTimeFormat(arg.to_string()));
        }

        let duration = self.parse_duration(time_slice, arg)?;
        let rest = &trimmed[time_end..];

        let label = extract_between(rest, '\'', '\'')
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| "Timer".to_string());
        let ringtone = extract_between(rest, '[', ']')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        Ok(TimerSpec::new(duration, label, ringtone))
    }

    /// Single-pass parser for duration strings like `1h20m30s`, `5m`, `45s`.
    fn parse_duration(&self, time_slice: &str, full_arg: &str) -> Result<u64, ParseError> {
        let mut total: u64 = 0;
        let mut current_num: u64 = 0;
        let mut has_digits = false;
        let mut has_unit = false;

        for ch in time_slice.chars() {
            if let Some(digit) = ch.to_digit(10) {
                current_num = current_num
                    .saturating_mul(10)
                    .saturating_add(u64::from(digit));
                has_digits = true;
            } else {
                match ch.to_ascii_lowercase() {
                    'h' if has_digits => {
                        total = total.saturating_add(current_num.saturating_mul(3600));
                        current_num = 0;
                        has_digits = false;
                        has_unit = true;
                    }
                    'm' if has_digits => {
                        total = total.saturating_add(current_num.saturating_mul(60));
                        current_num = 0;
                        has_digits = false;
                        has_unit = true;
                    }
                    's' if has_digits => {
                        total = total.saturating_add(current_num);
                        current_num = 0;
                        has_digits = false;
                        has_unit = true;
                    }
                    _ => return Err(ParseError::InvalidTimeFormat(full_arg.to_string())),
                }
            }
        }

        if !has_unit || has_digits {
            return Err(ParseError::ZeroOrMissingDuration(full_arg.to_string()));
        }

        Ok(total)
    }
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
            "10s'Ready'[bowl];30m'1st Session'[bowl];30m'2nd Session'[tingle]".to_string(),
        );
        let expanded = parser.expand_templates("{meditation_hour}", &templates);
        let specs = parser.parse_sequence(&expanded).unwrap();
        assert_eq!(specs.len(), 3);
        assert_eq!(specs[0].duration_secs(), 10);
        assert_eq!(specs[1].label(), "1st Session");
        assert_eq!(specs[2].ringtone(), Some("tingle"));
    }

    #[test]
    fn rejects_invalid_format() {
        let parser = TimerParser::new();
        assert!(parser.parse_argument("abc'Test'").is_err());
        assert!(parser.parse_argument("10").is_err());
    }
}
