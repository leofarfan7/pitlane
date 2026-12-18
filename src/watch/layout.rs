use crate::{
    Record,
    status::{Snapshot, clock},
};
use unicode_width::UnicodeWidthChar;

pub(super) struct View {
    pub size: (usize, usize),
    pub color: bool,
    pub keys: bool,
}

const ACCENT: &str = "1;36";
const ACTIVE: &str = "1;32";
const QUEUE: &str = "1;33";
const MUTED: &str = "2";

// Reserve the final column for terminals that immediately wrap at the edge.
// Measure each scalar separately so even unjoined emoji fit.
fn cell(text: &str, width: usize) -> String {
    let mut used = 0;
    let mut out = String::new();
    for c in text.chars() {
        let n = c.width().unwrap_or(0);
        if used + n > width {
            while used >= width && width > 0 {
                used -= out.pop().unwrap().width().unwrap_or(0);
            }
            if width > 0 {
                out.push('…');
                used += 1;
            }
            break;
        }
        used += n;
        out.push(c);
    }
    out.push_str(&" ".repeat(width - used));
    out
}

fn pair(left: &str, right: &str, width: usize) -> String {
    let n = right.chars().count();
    if width < n + 10 {
        cell(left, width)
    } else {
        format!("{}{right}", cell(left, width - n))
    }
}

impl View {
    fn style(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    pub fn rows(&self, snap: &Snapshot, now: u64, offset: &mut usize) -> Vec<String> {
        let (cols, height) = self.size;
        let margin = if cols >= 50 { 2 } else { 0 };
        let width = cols.saturating_sub(2 * margin + 1);
        let mut rows = vec![String::new(); height];
        let mut put = |i: usize, code: &str, line: String| {
            rows[i] = format!(
                "{}{}",
                " ".repeat(margin),
                self.style(code, line.trim_end())
            );
        };
        let count = snap.waiting.len();
        let state = if snap.running.is_some() {
            "Running"
        } else {
            "Idle"
        };
        let title = format!("Pitlane  /  {}", snap.lane);
        if height < 5 || width < 18 {
            put(
                0,
                ACCENT,
                cell(&format!("Pitlane  {state}  ·  {count} waiting"), width),
            );
            return rows;
        }

        let roomy = height >= 12 && (count <= height - 9 || height >= 16);
        let top = usize::from(roomy);
        put(top, ACCENT, pair(&title, "● Live", width));
        if roomy {
            put(top + 1, MUTED, "─".repeat(width));
        }
        let footer = height - 1;
        let active = if roomy { 4 } else { 1 };
        let queue = active + if roomy { 2 } else { 1 };
        let capacity = footer - queue - 1 - usize::from(roomy);
        *offset = (*offset).min(count.saturating_sub(capacity));
        if roomy && snap.running.is_none() && count == 0 {
            let center = height / 2;
            put(center - 1, ACTIVE, format!("{:^width$}", "Lane is free"));
            if width >= 45 {
                put(
                    center + 1,
                    MUTED,
                    format!(
                        "{:^width$}",
                        "Try  pitlane run -- <command>  in another tab"
                    ),
                );
            }
        } else {
            if roomy {
                put(active - 1, ACTIVE, pair("RUNNING", "Elapsed", width));
            }
            if let Some(record) = &snap.running {
                put(active, ACTIVE, job("▶", record, width, now));
            } else {
                put(active, MUTED, cell("○  Lane is free", width));
            }

            let range = if count > capacity {
                format!("WAITING  {}–{} of {count}", *offset + 1, *offset + capacity)
            } else {
                format!("WAITING  {count}")
            };
            put(queue, QUEUE, pair(&range, "Wait time", width));
            if count == 0 {
                put(queue + 1, MUTED, cell("   Queue is empty", width));
            }
            for (i, record) in snap.waiting.iter().skip(*offset).take(capacity).enumerate() {
                put(
                    queue + 1 + i,
                    "0",
                    job(&(*offset + i + 1).to_string(), record, width, now),
                );
            }
        }
        if roomy {
            put(footer - 1, MUTED, "─".repeat(width));
        }
        let keys = match (self.keys, count > capacity) {
            (false, _) => "Ctrl-C quit",
            (true, true) => "q quit   ↑↓ scroll   r refresh",
            (true, false) => "q quit   r refresh",
        };
        let updated = format!(
            "{:02}:{:02}:{:02} UTC",
            now / 3600 % 24,
            now / 60 % 60,
            now % 60
        );
        let footer_text = if width >= keys.chars().count() + updated.len() + 2 {
            pair(keys, &updated, width)
        } else {
            cell(keys, width)
        };
        put(footer, MUTED, footer_text);
        rows
    }
}

fn job(marker: &str, record: &Record, width: usize, now: u64) -> String {
    let time = record
        .since
        .map_or_else(|| "--:--".into(), |t| clock(now.saturating_sub(t)));
    let prefix = format!("{marker:>2}  ");
    let label = if record.label.is_empty() {
        "-"
    } else {
        &record.label
    };
    let dir = if record.directory.is_empty() {
        "-"
    } else {
        &record.directory
    };
    let available = width.saturating_sub(prefix.chars().count() + time.len() + 1);
    if available < 5 {
        return cell(&format!("{prefix}{label}"), width);
    }
    let body = if available >= 25 {
        let left = (width / 2 - 4).min(available - 10);
        format!("{}  {}", cell(label, left), cell(dir, available - left - 2))
    } else {
        cell(label, available)
    };
    format!("{prefix}{body} {time}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn bounded_and_scrollable() {
        let job = Record {
            label: "開発🚀".repeat(20),
            directory: "web".into(),
            since: Some(0),
            pid: None,
        };
        let snap = Snapshot {
            lane: "default".into(),
            running: Some(job.clone()),
            waiting: vec![job; 50],
        };
        for cols in 1..=120 {
            for height in [1, 4, 5, 11, 12, 24] {
                let mut offset = usize::MAX;
                let rows = View {
                    size: (cols, height),
                    color: false,
                    keys: true,
                }
                .rows(&snap, 61, &mut offset);
                assert_eq!(rows.len(), height);
                for line in &rows {
                    assert!(line.width() < cols, "{cols} {line}");
                }
                if height >= 5 && cols >= 40 {
                    assert!(rows.iter().any(|r| r.contains("50  開")));
                    assert!(rows.iter().any(|r| r.ends_with("01:01")));
                }
            }
        }
    }
}
