//! machín (la pantalla de la otra compu como monitor extra) mientras está
//! activo: el ícono y con quién. Lo lee de $XDG_RUNTIME_DIR/machin, donde
//! machín deja un archivo `<pid>-principal` (esta usa la pantalla de la otra)
//! o `<pid>-presta` (esta le presta la suya), con un renglón
//! `<rol> <otra> <tam>`; si ese proceso ya no vive, no cuenta. Sin nada, no
//! se ve. Clic: el menú de machín; clic central: apagarlo. Etiquetas del
//! look: `principal`, `presta`.

use super::{Act, Ev, Module, l, show, spawn};
use crate::fmt::Conf;
use disco::look::Look;
use ratatui::style::Style;
use ratatui::text::Line;
use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, PartialEq)]
struct Activo {
    /// true: esta es la principal
    principal: bool,
    otra: String,
}

pub struct Machin {
    conf: Conf,
    now: Option<Activo>,
}

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())).join("machin")
}

fn parse(line: &str) -> Option<Activo> {
    let mut f = line.split_whitespace();
    let principal = match f.next()? {
        "principal" => true,
        "presta" => false,
        _ => return None,
    };
    Some(Activo { principal, otra: f.next().unwrap_or("").to_string() })
}

fn read() -> Option<Activo> {
    let entries = std::fs::read_dir(dir()).ok()?;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some((pid, rol)) = name.split_once('-') else { continue };
        if rol != "principal" && rol != "presta" {
            continue;
        }
        let Ok(pid) = pid.parse::<i32>() else { continue };
        if unsafe { libc::kill(pid, 0) } != 0 {
            continue;
        }
        if let Some(a) = std::fs::read_to_string(e.path()).ok().as_deref().and_then(parse) {
            return Some(a);
        }
    }
    None
}

fn machin() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/bin/machin")
}

impl Machin {
    pub fn new(conf: Conf) -> Machin {
        Machin { conf, now: read() }
    }

    fn label(&self, look: &Look, key: &str, icon: &str, text: &str) -> String {
        self.conf.str(key).unwrap_or_else(|| if look.icons { icon.to_string() } else { look.tx(text) })
    }
}

impl Module for Machin {
    fn line(&self, look: &Look) -> Option<Line<'static>> {
        let a = self.now.as_ref()?;
        let label = if a.principal {
            // md-monitor-multiple: dos pantallas
            self.label(look, "principal", "\u{f037a}", "[2 mon]")
        } else {
            // md-monitor-share: la tuya, prestada
            self.label(look, "presta", "\u{f1483}", "[presta]")
        };
        show(look, &format!("{label} {}", a.otra), &[], Style::new().fg(look.theme.fg))
    }

    fn tooltip(&self, _: &Look) -> Option<String> {
        let a = self.now.as_ref()?;
        if self.conf.0["tooltip"].as_bool() == Some(false) {
            return None;
        }
        let first = if a.principal {
            format!("{} {}", l("Usando la pantalla de", "Using the screen of"), a.otra)
        } else {
            format!("{} {}", l("Prestándole tu pantalla a", "Lending your screen to"), a.otra)
        };
        Some(format!("{first}\n{}", l("clic: menú · clic central: apagar", "click: menu · middle click: turn off")))
    }

    fn act(&mut self, act: Act, _: u16) {
        match act {
            Act::Left => spawn(Command::new(machin()).arg("menu")),
            Act::Middle => spawn(Command::new(machin()).arg("apaga")),
            _ => {}
        }
    }

    fn class(&self) -> Option<&'static str> {
        self.now.is_some().then_some("active")
    }

    fn update(&mut self, ev: &Ev) -> bool {
        if !matches!(ev, Ev::Tick) {
            return false;
        }
        let now = read();
        let changed = now != self.now;
        self.now = now;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_machin_lines() {
        let a = parse("principal hachikuji 1920x1200\n").unwrap();
        assert!(a.principal && a.otra == "hachikuji");
        assert!(!parse("presta senjougahara ").unwrap().principal);
        assert!(parse("otra cosa").is_none());
    }
}
