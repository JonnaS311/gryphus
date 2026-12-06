//! Agente falso para pruebas de integración y e2e. Interpreta el lenguaje de
//! `gryphus_testkit::agent_script` (el mismo que usa `FakeAgentRuntime`).
//! Ver docs/architecture/agents.md#agente-falso-para-pruebas.
//!
//! Como un TUI real (Claude Code, Codex…), en Unix redibuja su pantalla al recibir
//! `SIGWINCH`: es lo que recupera la pantalla de un agente al volver a él (en
//! Windows la repinta ConPTY). Ver `PtyRuntime::resize` en gryphus-agents.

use std::collections::VecDeque;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use gryphus_testkit::agent_script::{self, Action};

/// Líneas que se redibujan (una pantalla holgada).
const SCREEN_LINES: usize = 200;

/// Lo que el agente tiene "en pantalla": líneas terminadas y la línea en curso
/// (el indicador de progreso, que se reescribe con `\r`).
#[derive(Default)]
struct Screen {
    lines: VecDeque<String>,
    partial: String,
}

impl Screen {
    fn line(&mut self, out: &mut impl Write, text: &str) -> io::Result<()> {
        self.partial.clear();
        self.lines.push_back(text.to_owned());
        if self.lines.len() > SCREEN_LINES {
            self.lines.pop_front();
        }
        writeln!(out, "{text}")
    }

    fn in_place(&mut self, out: &mut impl Write, text: &str) -> io::Result<()> {
        text.clone_into(&mut self.partial);
        write!(out, "\r{text}")?;
        out.flush()
    }

    #[cfg_attr(not(unix), allow(dead_code))]
    fn redraw(&self, out: &mut impl Write) -> io::Result<()> {
        write!(out, "\x1b[H\x1b[2J")?;
        for l in &self.lines {
            write!(out, "{l}\r\n")?;
        }
        write!(out, "{}", self.partial)?;
        out.flush()
    }
}

fn main() -> io::Result<()> {
    let screen = Arc::new(Mutex::new(Screen::default()));
    #[cfg(unix)]
    winch::redraw_on_resize(screen.clone());

    let stdin = io::stdin();
    let out = io::stdout();
    let lock = || screen.lock().unwrap_or_else(|e| e.into_inner());
    lock().line(&mut out.lock(), agent_script::BANNER)?;
    out.lock().flush()?;
    for line in stdin.lock().lines() {
        match agent_script::parse(&line?) {
            Action::Echo(text) => lock().line(&mut out.lock(), &agent_script::echo_line(&text))?,
            Action::Flood(n) => {
                let mut s = lock();
                let mut o = out.lock();
                for i in 0..n {
                    s.line(&mut o, &agent_script::flood_line(i))?;
                }
            }
            Action::Spin(n) => {
                // Con pausas, para que ConPTY emita cada cuadro y no solo el último.
                for i in 0..n {
                    lock().in_place(&mut out.lock(), &agent_script::spin_frame(i))?;
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                // Siempre la pantalla antes que stdout (mismo orden que el redibujo).
                let mut s = lock();
                let mut o = out.lock();
                write!(o, "\r")?;
                s.line(&mut o, agent_script::SPIN_DONE)?;
            }
            Action::Write { path, content } => {
                if let Some(parent) = Path::new(&path).parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&path, content)?;
                lock().line(&mut out.lock(), &agent_script::wrote_line(&path))?;
            }
            Action::Unknown(text) => {
                lock().line(&mut out.lock(), &agent_script::unknown_line(&text))?
            }
            Action::Exit(code) => {
                out.lock().flush()?;
                std::process::exit(code);
            }
        }
        out.lock().flush()?;
    }
    Ok(())
}

#[cfg(unix)]
mod winch {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::Screen;

    static RESIZED: AtomicBool = AtomicBool::new(false);

    extern "C" fn on_winch(_: libc::c_int) {
        RESIZED.store(true, Ordering::SeqCst);
    }

    /// Redibuja la pantalla tras cada cambio de tamaño de la terminal. El manejador
    /// de la señal solo marca; un hilo redibuja (no se puede escribir desde él).
    pub fn redraw_on_resize(screen: Arc<Mutex<Screen>>) {
        // SAFETY: el manejador solo escribe en un atómico (async-signal-safe).
        unsafe {
            libc::signal(
                libc::SIGWINCH,
                on_winch as extern "C" fn(libc::c_int) as libc::sighandler_t,
            );
        }
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(20));
            if RESIZED.swap(false, Ordering::SeqCst) {
                let s = screen.lock().unwrap_or_else(|e| e.into_inner());
                let _ = s.redraw(&mut std::io::stdout().lock());
            }
        });
    }
}
