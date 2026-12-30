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

use super::input::{Action, Hit};

#[derive(Default)]
pub(super) struct State {
    offset: usize,
    selected: Option<u32>,
    pub hits: Vec<Hit>,
}

impl State {
    pub fn navigate(&mut self, action: Action, snap: &Snapshot) {
        use Action::*;
        let jobs = || {
            snap.running
                .iter()
                .chain(&snap.waiting)
                .filter_map(|r| r.pid)
        };
        match action {
            Inspect(pid) => self.selected = Some(pid),
            Toggle => {
                self.selected = if self.selected.is_some() {
                    None
                } else {
                    jobs().next()
                }
            }
            Top => {
                self.offset = 0;
                self.selected = None;
            }
            Up | Down if self.selected.is_some() => {
                let index = jobs()
                    .position(|pid| Some(pid) == self.selected)
                    .unwrap_or_default();
                let next = if action == Up {
                    index.saturating_sub(1)
                } else {
                    index + 1
                };
                self.selected = jobs().nth(next).or(self.selected);
            }
            Down => self.offset = self.offset.saturating_add(1),
            Up => self.offset = self.offset.saturating_sub(1),
            _ => {}
        }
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

    pub fn rows(&self, snap: &Snapshot, now: u64, state: &mut State) -> Vec<String> {
        let (cols, height) = self.size;
        let margin = if cols >= 50 { 2 } else { 0 };
        let width = cols.saturating_sub(2 * margin + 1);
        let mut rows = vec![String::new(); height];
        let mut put = |i: usize, line: String| rows[i] = format!("{}{line}", " ".repeat(margin));
        state.hits.clear();
        let count = snap.waiting.len();
        if height < 5 || width < 18 {
            let status = if snap.running.is_some() {
                "Running"
            } else {
                "Idle"
            };
            put(
                0,
                cell(&format!("Pitlane  {status} · {count} waiting"), width),
            );
            return rows;
        }
        let roomy = height >= 12 && width >= 34;
        let footer = height - 1;
        let active = if roomy { 4 } else { 1 };
        let queue = if roomy { 7 } else { 2 };
        let capacity = footer - queue - 1 - usize::from(roomy);
        state.offset = state.offset.min(count.saturating_sub(capacity));
        let offset = state.offset;
        let detail = state.selected.and_then(|pid| {
            snap.running
                .iter()
                .map(|r| (0, r))
                .chain(snap.waiting.iter().enumerate().map(|(i, r)| (i + 1, r)))
                .find(|(_, r)| r.pid == Some(pid))
        });
        if detail.is_none() {
            state.selected = None;
        }
        let brand = if roomy { "▞▞ Pitlane" } else { "Pitlane" };
        let badge = if width >= 34 { "● Live" } else { "" };
        let lane = cell(
            &format!("  /  {}", snap.lane),
            width - brand.chars().count() - badge.chars().count() - 1,
        );
        put(
            usize::from(roomy),
            format!(
                "{}{} {}",
                self.style(ACCENT, brand),
                self.style(MUTED, &lane),
                self.style(ACTIVE, badge)
            ),
        );

        let mut target = |row, action| {
            state.hits.push(Hit {
                row,
                columns: margin..margin + width,
                action,
            })
        };
        if let Some((pos, record)) = detail {
            let title = if pos == 0 {
                "Running".to_owned()
            } else {
                format!("Waiting · {pos} of {count}")
            };
            let time = elapsed(record, now);
            let pid = format!("PID {}", record.pid.unwrap());
            let accent = if pos == 0 { ACTIVE } else { QUEUE };
            if roomy {
                put(3, self.border(&title, "Details", width, accent));
                let edge = self.style(MUTED, "│");
                let inside = width - 4;
                let fields = [
                    ("Job", record.label.as_str()),
                    ("Directory", record.directory.as_str()),
                    ("Process", &pid),
                    (if pos == 0 { "Elapsed" } else { "Wait time" }, &time),
                ];
                for (i, (key, value)) in fields.iter().enumerate() {
                    let name = self.style(MUTED, &cell(key, 12));
                    let text =
                        self.style(if i == 0 { "1" } else { "0" }, &cell(value, inside - 12));
                    put(4 + i, format!("{edge} {name}{text} {edge}"));
                }
                put(
                    8,
                    self.style(MUTED, &format!("╰{}╯", "─".repeat(width - 2))),
                );
                put(
                    9,
                    self.style(MUTED, &cell("↑↓ browse jobs   Enter to return", width)),
                );
                for i in 3..=8 {
                    target(i, Action::Toggle);
                }
            } else {
                put(1, self.style(accent, &pair(&title, &time, width)));
                put(2, self.style("1", &cell(&record.label, width)));
                put(3, self.style(MUTED, &pair(&record.directory, &pid, width)));
                for i in 1..=3 {
                    target(i, Action::Toggle);
                }
            }
        } else if roomy && snap.running.is_none() && count == 0 {
            let center = height / 2;
            put(
                center - 2,
                self.style(ACCENT, &format!("{:^width$}", "─  ▞▞  ─")),
            );
            put(
                center,
                self.style("1", &format!("{:^width$}", "Lane is clear")),
            );
            put(
                center + 1,
                self.style(MUTED, &format!("{:^width$}", "Ready for the next command")),
            );
        } else {
            if roomy {
                put(active - 1, self.border("Running", "Elapsed", width, ACTIVE));
                put(
                    active + 1,
                    self.style(MUTED, &format!("╰{}╯", "─".repeat(width - 2))),
                );
            }
            let inner = if roomy { width - 4 } else { width };
            let wrap = |text: String| {
                if roomy {
                    format!(
                        "{} {text} {}",
                        self.style(MUTED, "│"),
                        self.style(MUTED, "│")
                    )
                } else {
                    text
                }
            };
            if let Some(record) = &snap.running {
                put(active, wrap(self.job("▶", record, inner, now, true)));
                if let Some(pid) = record.pid {
                    target(active, Action::Inspect(pid));
                }
            } else {
                put(
                    active,
                    wrap(self.style(MUTED, &cell("  Lane is free", inner))),
                );
            }
            let range = if count > capacity {
                format!("Queue  {}–{} of {count}", offset + 1, offset + capacity)
            } else {
                format!("Queue  {count}")
            };
            put(
                queue,
                if roomy {
                    self.border(&range, "Waiting", width, QUEUE)
                } else {
                    self.style(QUEUE, &pair(&range, "Waiting", width))
                },
            );
            if count == 0 {
                put(
                    queue + 1,
                    wrap(self.style(MUTED, &cell("  No jobs waiting", inner))),
                );
            }
            for (i, r) in snap.waiting.iter().skip(offset).take(capacity).enumerate() {
                let row = queue + 1 + i;
                put(
                    row,
                    wrap(self.job(&(offset + i + 1).to_string(), r, inner, now, false)),
                );
                if let Some(pid) = r.pid {
                    target(row, Action::Inspect(pid));
                }
            }
            if roomy {
                put(
                    queue + 1 + count.clamp(1, capacity),
                    self.style(MUTED, &format!("╰{}╯", "─".repeat(width - 2))),
                );
            }
        }

        let mut bar = String::new();
        let mut used = 0;
        if self.keys {
            let inspect = if detail.is_some() { "back" } else { "inspect" };
            for (key, label, action) in [
                ("q", "quit", Action::Quit),
                ("r", "refresh", Action::Refresh),
                ("↵", inspect, Action::Toggle),
            ] {
                if action == Action::Toggle && snap.running.is_none() && count == 0 {
                    continue;
                }
                let n = label.len() + 4;
                if used + n > width {
                    break;
                }
                state.hits.push(Hit {
                    row: footer,
                    columns: margin + used..margin + used + n,
                    action,
                });
                bar.push_str(&format!(
                    "{} {}  ",
                    self.style("1;7", &format!(" {key} ")),
                    label
                ));
                used += n + 2;
            }
            if used >= 2 {
                bar.truncate(bar.len() - 2);
                used -= 2;
            }
            if count > capacity && detail.is_none() && width >= used + 11 {
                bar.push_str(&self.style(MUTED, "  ↑↓ scroll"));
                used += 11;
            }
        } else {
            bar.push_str("Ctrl-C quit");
            used = 11;
        }
        if width >= used + 14 {
            let time = format!(
                "{:02}:{:02}:{:02} UTC",
                now / 3600 % 24,
                now / 60 % 60,
                now % 60
            );
            bar.push_str(&" ".repeat(width - used - time.len()));
            bar.push_str(&self.style(MUTED, &time));
        }
        put(footer, bar);
        rows
    }

    fn border(&self, title: &str, right: &str, width: usize, style: &str) -> String {
        let title = cell(title, title.chars().count().min(width - right.len() - 10));
        let line = "─".repeat(width - 8 - title.chars().count() - right.len());
        format!(
            "{} {} {} {} {}",
            self.style(MUTED, "╭─"),
            self.style(style, &title),
            self.style(MUTED, &line),
            self.style(MUTED, right),
            self.style(MUTED, "─╮")
        )
    }

    fn job(&self, marker: &str, record: &Record, width: usize, now: u64, running: bool) -> String {
        let time = elapsed(record, now);
        let prefix = format!("{marker:>2}  ");
        let label = if record.label.is_empty() {
            "-"
        } else {
            &record.label
        };
        let available = width.saturating_sub(prefix.chars().count() + time.len() + 1);
        if available < 5 {
            return cell(&format!("{prefix}{label}"), width);
        }
        let body = if available >= 25 {
            let left = (width / 2 - 4).min(available - 10);
            format!(
                "{}  {}",
                self.style("1", &cell(label, left)),
                self.style(MUTED, &cell(&record.directory, available - left - 2))
            )
        } else {
            self.style("1", &cell(label, available))
        };
        format!(
            "{}{body} {}",
            self.style(if running { ACTIVE } else { QUEUE }, &prefix),
            self.style(if running { ACTIVE } else { "0" }, &time)
        )
    }
}

fn elapsed(record: &Record, now: u64) -> String {
    record
        .since
        .map_or_else(|| "--:--".into(), |t| clock(now.saturating_sub(t)))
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
                let mut state = State {
                    offset: usize::MAX,
                    ..State::default()
                };
                let rows = View {
                    size: (cols, height),
                    color: false,
                    keys: true,
                }
                .rows(&snap, 61, &mut state);
                assert_eq!(rows.len(), height);
                for line in &rows {
                    assert!(line.width() < cols, "{cols} {line}");
                }
                if height >= 5 && cols >= 40 {
                    assert!(rows.iter().any(|r| r.contains("50  開")));
                    assert!(rows.iter().any(|r| r.contains("01:01")));
                }
            }
        }
    }
}
