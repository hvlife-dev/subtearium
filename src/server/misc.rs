use chrono::{Local, Timelike};
use std::fs::{self, File};
use std::io::{self, BufRead};
use std::path::Path;

use crate::server::state::{write_state, AppState};

pub fn log(state: &AppState, level: u8, msg: &str) {
    println!("{}", msg);
    let t = Local::now();
    let formatted_msg = format!(
        "{:02}:{:02}:{:02} | {}",
        t.hour(),
        t.minute(),
        t.second(),
        msg
    );

    let mut data = write_state(state);
    data.logs.push_back(formatted_msg);
    if data.logs.len() > 256 {
        data.logs.pop_front();
    }

    if level > 0 {
        data.toast_counter += 1;
        data.latest_toast = Some((level, msg.to_string()));
    }
}

/// Parses an LRC timestamp interior such as `01:23.45`, `01:23.456`, or `01:23` into `(minutes, seconds)`.
fn parse_lrc_timestamp(token: &str) -> Option<(u64, f64)> {
    let (min_str, sec_str) = token.split_once(':')?;
    if min_str.is_empty()
        || !min_str.bytes().all(|b| b.is_ascii_digit())
        || sec_str.is_empty()
        || !sec_str.bytes().next()?.is_ascii_digit()
    {
        return None;
    }

    // Reject trailing spaces or non-numeric garbage in seconds (allow digits and at most one '.')
    let mut dot_seen = false;
    for b in sec_str.bytes() {
        if b == b'.' && !dot_seen {
            dot_seen = true;
        } else if !b.is_ascii_digit() {
            return None;
        }
    }

    let min = min_str.parse::<u64>().ok()?;
    let sec = sec_str.parse::<f64>().ok()?;
    if !sec.is_finite() || sec < 0.0 || sec >= 60.0 {
        return None;
    }

    Some((min, sec))
}

pub fn is_synced_line(line: &str) -> bool {
    let trimmed = line.trim();
    let Some(rest) = trimmed.strip_prefix('[') else {
        return false;
    };
    let Some(end_idx) = rest.find(']') else {
        return false;
    };
    parse_lrc_timestamp(&rest[..end_idx]).is_some()
}

pub fn is_synced(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };

    let reader = io::BufReader::new(file);
    reader
        .lines()
        .map_while(Result::ok)
        .any(|line| is_synced_line(&line))
}

pub fn shift_lrc_content(content: &str, offset_sec: f32) -> String {
    let mut result = String::with_capacity(content.len());

    for line in content.lines() {
        let mut rest = line;
        while let Some(after_open) = rest.strip_prefix('[')
            && let Some(end_idx) = after_open.find(']')
            && let Some((min, sec)) = parse_lrc_timestamp(&after_open[..end_idx])
        {
            let total_sec = (min as f64) * 60.0 + sec + (offset_sec as f64);
            let total_cs = (total_sec.max(0.0) * 100.0).round() as u64;
            let new_min = total_cs / 6000;
            let new_sec = (total_cs % 6000) / 100;
            let new_cs = total_cs % 100;

            result.push_str(&format!("[{:02}:{:02}.{:02}]", new_min, new_sec, new_cs));
            rest = &after_open[end_idx + 1..];
        }

        result.push_str(rest);
        result.push('\n');
    }

    result
}

pub fn shift_lrc_timestamps(filepath: &str, offset_sec: f32) -> Result<(), String> {
    let content = fs::read_to_string(filepath).map_err(|e| e.to_string())?;
    let result = shift_lrc_content(&content, offset_sec);
    fs::write(filepath, result).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::{is_synced_line, shift_lrc_content};

    #[test]
    fn detects_valid_synced_lrc_lines_and_rejects_false_positives() {
        assert!(is_synced_line("[00:12.34]Hello world"));
        assert!(is_synced_line("[01:02.345]Three digit ms"));
        assert!(is_synced_line("[12:34]No fractional seconds"));
        assert!(is_synced_line("  [00:00.00]Leading spaces"));

        assert!(!is_synced_line("[ti:Track Title]"));
        assert!(!is_synced_line("[ar:Artist]"));
        assert!(!is_synced_line("[2: Chorus]"));
        assert!(!is_synced_line("[1999: Intro]"));
        assert!(!is_synced_line("[00:65.00]Invalid seconds"));
        assert!(!is_synced_line("Plain lyric line"));
    }

    #[test]
    fn shifts_single_and_multi_timestamps_without_60_second_rollover_bug() {
        let input = "[ti:Test]\n[00:59.996]Rollover\n[00:10.00][01:10.50]Chorus\n[00:01.00]Clamp\n";
        let shifted = shift_lrc_content(input, 0.0);
        assert_eq!(
            shifted,
            "[ti:Test]\n[01:00.00]Rollover\n[00:10.00][01:10.50]Chorus\n[00:01.00]Clamp\n"
        );

        let shifted_neg = shift_lrc_content(input, -2.5);
        assert_eq!(
            shifted_neg,
            "[ti:Test]\n[00:57.50]Rollover\n[00:07.50][01:08.00]Chorus\n[00:00.00]Clamp\n"
        );
    }
}
