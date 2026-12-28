use std::collections::VecDeque;
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use serde::Serialize;

const MAX_LINES: usize = 1000;

#[derive(Clone, Serialize)]
pub struct LogEntry {
    pub id: u64,
    pub level: String,
    pub line: String,
}

struct LogBuffer {
    entries: VecDeque<LogEntry>,
    next_id: u64,
}

impl LogBuffer {
    fn push(&mut self, line: String) {
        let line = strip_ansi(&line);
        if line.trim().is_empty() {
            return;
        }
        let level = parse_level(&line);
        let id = self.next_id;
        self.next_id += 1;
        if self.entries.len() >= MAX_LINES {
            self.entries.pop_front();
        }
        self.entries.push_back(LogEntry { id, level, line });
    }
}

fn parse_level(line: &str) -> String {
    for level in ["ERROR", "WARN", "INFO", "DEBUG", "TRACE"] {
        if line.contains(&format!(" {level} ")) || line.contains(&format!("[{level}")) {
            return level.to_string();
        }
    }
    "INFO".to_string()
}

static BUFFER: OnceLock<Arc<Mutex<LogBuffer>>> = OnceLock::new();

/// True when stdout supports colour and the user has not opted out via NO_COLOR.
pub fn color_enabled() -> bool {
    std::env::var_os("NO_COLOR").is_none() && io::stdout().is_terminal()
}

fn strip_ansi(text: &str) -> String {
    if !text.contains('\u{1b}') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        if chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        }
    }
    out
}

/// Print a compact, colourful startup card with the admin URL and data info.
pub fn startup_banner(port: u16, root: &Path, auth_enabled: bool, workspaces: &[String]) {
    let color = color_enabled();
    let paint = |code: &str, text: &str| -> String {
        if color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    };
    let bold_cyan = |t: &str| paint("1;36", t);
    let dim = |t: &str| paint("2", t);
    let green = |t: &str| paint("1;32", t);
    let yellow = |t: &str| paint("1;33", t);

    let admin_url = format!("http://localhost:{port}/admin");
    let ws_list = if workspaces.is_empty() {
        "none".to_string()
    } else {
        workspaces.join(", ")
    };
    let security = if auth_enabled {
        yellow("login required (admin, API & private data protected)")
    } else {
        yellow("login required for admin & API (public data still open per workspace)")
    };

    println!();
    println!("  {} {}", bold_cyan("Hayaku"), dim(concat!("v", env!("CARGO_PKG_VERSION"))));
    println!();
    println!("  {}  {}", bold_cyan("Admin UI "), green(&admin_url));
    println!("  {}  {}", bold_cyan("Data root"), dim(&root.display().to_string()));
    println!("  {}  {}", bold_cyan("Workspaces"), dim(&ws_list));
    println!("  {}  {}", bold_cyan("Security "), security);
    println!();
    println!("  {} {}", dim("Open"), green(&admin_url));
    println!();
}

pub fn init() {
    let buffer = Arc::new(Mutex::new(LogBuffer {
        entries: VecDeque::new(),
        next_id: 1,
    }));
    let _ = BUFFER.set(buffer.clone());
    let _ = tracing_subscriber::fmt()
        .with_ansi(color_enabled())
        .with_target(true)
        .with_level(true)
        .with_writer(move || LogWriter {
            buffer: buffer.clone(),
            stdout: io::stdout(),
            partial: String::new(),
            last_level: String::from("INFO"),
        })
        .try_init();
}

pub fn entries() -> Vec<LogEntry> {
    match BUFFER.get() {
        Some(buffer) => buffer
            .lock()
            .map(|guard| guard.entries.iter().cloned().collect())
            .unwrap_or_default(),
        None => Vec::new(),
    }
}

struct LogWriter {
    buffer: Arc<Mutex<LogBuffer>>,
    stdout: io::Stdout,
    partial: String,
    last_level: String,
}

impl LogWriter {
    fn flush_lines(&mut self, final_chunk: bool) {
        loop {
            let Some(pos) = self.partial.find('\n') else {
                if final_chunk && !self.partial.is_empty() {
                    let line = std::mem::take(&mut self.partial);
                    self.record(line);
                }
                break;
            };
            let line: String = self.partial.drain(..=pos).collect();
            let line = line.trim_end_matches(['\r', '\n']).to_string();
            self.record(line);
        }
    }

    fn record(&mut self, line: String) {
        if line.trim().is_empty() {
            return;
        }
        let level = parse_level(&line);
        if line.contains(" ERROR ") || line.contains(" WARN ") || line.contains(" INFO ") || line.contains(" DEBUG ") || line.contains(" TRACE ") {
            self.last_level = level.clone();
        } else {
            self.last_level = level;
        }
        if let Ok(mut buffer) = self.buffer.lock() {
            buffer.push(line);
        }
    }
}

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = self.stdout.write_all(buf);
        self.partial.push_str(&String::from_utf8_lossy(buf));
        self.flush_lines(false);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_lines(true);
        self.stdout.flush()
    }
}

impl Drop for LogWriter {
    fn drop(&mut self) {
        self.flush_lines(true);
    }
}
