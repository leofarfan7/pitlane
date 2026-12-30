//! Decode keyboard and SGR mouse reports across partial reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Action {
    Quit,
    Refresh,
    Top,
    Down,
    Up,
    Toggle,
    Inspect(u32),
}

pub(super) struct Hit {
    pub row: usize,
    pub columns: std::ops::Range<usize>,
    pub action: Action,
}

#[derive(Default)]
pub(super) struct Decoder {
    sequence: Vec<u8>,
    legacy_bytes: u8,
}

impl Decoder {
    pub fn push(&mut self, byte: u8, hits: &[Hit]) -> Option<Action> {
        use Action::*;
        // A terminal without SGR support can send three raw coordinate
        // bytes after CSI M. Never interpret those as keyboard shortcuts.
        if self.legacy_bytes > 0 {
            self.legacy_bytes -= 1;
            return None;
        }
        if byte == 27 {
            self.sequence.clear();
            self.sequence.push(byte);
            return None;
        }
        if self.sequence.is_empty() {
            return match byte {
                b'q' | b'Q' => Some(Quit),
                b'j' => Some(Down),
                b'k' => Some(Up),
                b'g' => Some(Top),
                b'r' => Some(Refresh),
                b'\n' | b'\r' => Some(Toggle),
                _ => None,
            };
        }
        if self.sequence.len() == 1 && matches!(byte, b'[' | b'O') {
            self.sequence.push(byte);
            return None;
        }
        if (0x20..0x40).contains(&byte) && self.sequence.len() < 48 {
            self.sequence.push(byte);
            return None;
        }
        let result = match (self.sequence.as_slice(), byte) {
            (b"\x1b[", b'M') => {
                self.legacy_bytes = 3;
                None
            }
            (b"\x1b", b'q' | b'Q') => Some(Quit),
            (b"\x1b[" | b"\x1bO", b'A') => Some(Up),
            (b"\x1b[" | b"\x1bO", b'B') => Some(Down),
            (seq, b'M') => seq.strip_prefix(b"\x1b[<").and_then(|s| mouse(s, hits)),
            _ => None,
        };
        self.sequence.clear();
        result
    }
}

fn mouse(data: &[u8], hits: &[Hit]) -> Option<Action> {
    let mut fields = std::str::from_utf8(data).ok()?.split(';');
    let button = fields.next()?;
    let x = fields.next()?.parse::<usize>().ok()?.checked_sub(1)?;
    let y = fields.next()?.parse::<usize>().ok()?.checked_sub(1)?;
    if fields.next().is_some() {
        return None;
    }
    match button {
        "64" => Some(Action::Up),
        "65" => Some(Action::Down),
        "0" => hits
            .iter()
            .find(|h| h.row == y && h.columns.contains(&x))
            .map(|h| h.action),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_left_presses_inside_the_target_activate_it() {
        let hits = [Hit {
            row: 2,
            columns: 3..7,
            action: Action::Refresh,
        }];
        let mut decoder = Decoder::default();
        for bytes in [
            b"\x1b[<0;4;3m".as_slice(),
            b"\x1b[M qr",
            b"\x1b[<2;4;3M",
            b"\x1b[<0;8;3M",
            b"\x1b[<0;0;3M",
        ] {
            assert!(bytes.iter().all(|&b| decoder.push(b, &hits).is_none()));
        }
        let events: Vec<_> = b"\x1b[<0;4;3M\x1b[Aq"
            .iter()
            .filter_map(|&b| decoder.push(b, &hits))
            .collect();
        assert_eq!(events, [Action::Refresh, Action::Up, Action::Quit]);
    }
}
