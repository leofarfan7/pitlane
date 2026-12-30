//! Interactive watch. Keep terminal state local to the foreground observer.
mod input;
mod layout;
use input::{Action, Decoder};

use crate::{COORDINATION_ERROR, emit, lane, record, status, sys, title};
use std::io::{self, IsTerminal};
use std::process::ExitCode;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

static SIGNAL: AtomicI32 = AtomicI32::new(0);

extern "C" fn interrupt(sig: i32) {
    SIGNAL.store(sig, Ordering::Relaxed);
}

pub fn dashboard(name: &str, interval: Duration) -> ExitCode {
    for sig in [
        sys::SIGINT,
        sys::SIGQUIT,
        sys::SIGHUP,
        sys::SIGTERM,
        libc::SIGTSTP,
    ] {
        sys::handle_unless_ignored(sig, interrupt);
    }
    loop {
        // Restore the screen before printing diagnostics or propagating signals.
        let result = run(name, interval);
        match SIGNAL.swap(0, Ordering::Relaxed) {
            libc::SIGTSTP => {
                sys::send(std::process::id() as i32, libc::SIGSTOP);
                continue;
            }
            0 => {}
            sig => sys::reraise(sig),
        }
        if let Err(err) = result {
            eprintln!("pitlane: cannot read the {name} lane: {err}");
            return ExitCode::from(COORDINATION_ERROR);
        }
        return ExitCode::SUCCESS;
    }
}

fn run(name: &str, interval: Duration) -> io::Result<()> {
    let dir = lane::state_dir()?;
    let mut snapshot = status::snapshot(&dir, name)?;
    let mut refreshed = Instant::now();
    let mut now = record::now();
    let mut screen = Screen::open();
    let mut state = layout::State::default();
    let mut decoder = Decoder::default();
    let color = std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty());
    let mut dirty = true;
    let mut refresh = false;
    let mut titled = String::new();
    while SIGNAL.load(Ordering::Relaxed) == 0 {
        if refresh || refreshed.elapsed() >= interval {
            refresh = false;
            snapshot = status::snapshot(&dir, name)?;
            refreshed = Instant::now();
            now = record::now();
            dirty = true;
        }
        let size = dimensions();
        if dirty || size != screen.size {
            let view = layout::View {
                size,
                color,
                keys: screen.saved.is_some(),
            };
            let rows = view.rows(&snapshot, now, &mut state);
            if screen.draw(size, rows).is_err() {
                break;
            }
            let text = title::watching(&snapshot, now);
            if text != titled && title::enabled(&io::stdout()) {
                let _ = emit(&title::sequence(&text));
                titled = text;
            }
            dirty = false;
        }
        let wait = interval
            .saturating_sub(refreshed.elapsed())
            .min(Duration::from_millis(100));
        let Some(byte) = screen.key(wait) else {
            continue;
        };
        match decoder.push(byte, &state.hits) {
            Some(Action::Quit) => break,
            Some(Action::Refresh) => refresh = true,
            Some(action) => state.navigate(action, &snapshot),
            None => continue,
        }
        dirty = true;
    }
    Ok(())
}

fn dimensions() -> (usize, usize) {
    let mut size = libc::winsize {
        ws_row: 0,
        ws_col: 0,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: TIOCGWINSZ writes a winsize to the supplied pointer.
    unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut size) };
    match (size.ws_col, size.ws_row) {
        (0, _) | (_, 0) => (80, 24),
        (w, h) => (usize::from(w).min(120), usize::from(h).min(200)),
    }
}

#[derive(Default)]
struct Screen {
    mouse: bool,
    saved: Option<libc::termios>,
    size: (usize, usize),
    rows: Vec<String>,
}

impl Screen {
    fn open() -> Self {
        let mut screen = Self::default();
        if io::stdin().is_terminal() {
            let mut saved = std::mem::MaybeUninit::uninit();
            // SAFETY: tcgetattr initializes the settings on success. Keep ISIG
            // enabled so the terminal still handles Ctrl-C and Ctrl-Z.
            unsafe {
                if libc::tcgetattr(0, saved.as_mut_ptr()) == 0 {
                    let original = saved.assume_init();
                    let mut mode = original;
                    mode.c_lflag &= !(libc::ICANON | libc::ECHO);
                    mode.c_cc[libc::VMIN] = 0;
                    mode.c_cc[libc::VTIME] = 0;
                    if libc::tcsetattr(0, libc::TCSANOW, &mode) == 0 {
                        screen.saved = Some(original);
                    }
                }
            }
        }
        let _ = emit("\x1b[?1049h\x1b[?25l");
        screen.mouse =
            screen.saved.is_some() && std::env::var("PITLANE_MOUSE").as_deref() != Ok("0");
        if screen.mouse {
            let _ = emit("\x1b[?1006h\x1b[?1000h");
        }
        screen
    }

    fn key(&self, wait: Duration) -> Option<u8> {
        if self.saved.is_none() {
            std::thread::sleep(wait);
            return None;
        }
        let mut fd = libc::pollfd {
            fd: 0,
            events: libc::POLLIN,
            revents: 0,
        };
        let mut byte = 0u8;
        // SAFETY: one valid pollfd and a one-byte buffer, with bounded timeout.
        unsafe {
            if libc::poll(&mut fd, 1, wait.as_millis().max(1) as i32) <= 0 {
                return None;
            }
            if fd.revents & libc::POLLIN == 0 {
                return Some(b'q');
            }
            (libc::read(0, (&raw mut byte).cast(), 1) == 1).then_some(byte)
        }
    }

    fn draw(&mut self, size: (usize, usize), rows: Vec<String>) -> io::Result<()> {
        let mut frame = String::new();
        if size != self.size {
            frame.push_str("\x1b[2J");
            self.rows.clear();
            self.size = size;
        }
        for (index, row) in rows.iter().enumerate() {
            if self.rows.get(index) != Some(row) {
                frame.push_str(&format!("\x1b[{};1H{row}\x1b[K", index + 1));
            }
        }
        self.rows = rows;
        if !frame.is_empty() {
            emit(&frame)?;
        }
        Ok(())
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        if self.mouse {
            let _ = emit("\x1b[?1000l\x1b[?1006l");
        }
        if let Some(saved) = &self.saved {
            // SAFETY: saved was read from the same terminal on entry.
            unsafe { libc::tcsetattr(0, libc::TCSANOW, saved) };
        }
        let _ = emit("\x1b[0m\x1b[?25h\x1b[?1049l");
    }
}
