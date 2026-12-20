//! La marquesina del sonidero: un letrero de `width` celdas por donde corre
//! lo que suena (`♪ artista - canción`) y los saludos del look, con cada letra
//! de un color que va corriendo, como las luces del sonido. Entre un letrero y
//! otro se queda quieta `pause` segundos con el `idle` (y entonces la barra no
//! se redibuja seguido: las luces avanzan una vez por segundo).
//! Del look (`[bar.modules.marquesina]`):
//!   width    celdas del letrero (28); siempre ocupa eso, para que la barra
//!            no brinque
//!   speed    celdas por segundo (9)
//!   pause    segundos quieta entre letreros (12)
//!   idle     lo que se ve quieta ("SONIDERO")
//!   saludos  ["…", …]: uno por vuelta, intercalados con la canción;
//!            `{motd}` es el motd de discada (Motd.sh --guardar)
//!   playing  cómo se anuncia la canción ("♪ {}")
//!   colors   las luces, en orden (["color13", "color11", "color10", …])
//! Clic: el siguiente letrero ya; medio: pausa; la rueda: canción
//! anterior / siguiente.

use super::visualizer::Player;
use super::{Act, Ev, Module, spawn};
use crate::fmt::{self, Conf};
use disco::look::Look;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::process::Command;
use std::time::{Duration, Instant};

pub struct Marquesina {
    width: usize,
    speed: f32,
    pause: Duration,
    idle: String,
    saludos: Vec<String>,
    playing: String,
    colors: Vec<String>,
    player: Player,
    /// la canción nueva va antes que lo que siga
    song_first: bool,
    /// a quién le toca: la canción o un saludo
    flip: bool,
    next_saludo: usize,
    /// el letrero que corre ahora y desde cuándo
    run: Option<(Vec<char>, Instant)>,
    rest_until: Instant,
    /// las luces quietas avanzan con cada segundo
    tick: usize,
}

impl Marquesina {
    pub fn new(conf: Conf) -> Marquesina {
        let list = |k: &str| -> Vec<String> {
            conf.0[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
        };
        let mut colors = list("colors");
        if colors.is_empty() {
            colors = ["color13", "color11", "color10", "color14", "color12"].map(String::from).to_vec();
        }
        Marquesina {
            width: conf.num("width").map_or(28, |w| w.clamp(6.0, 120.0) as usize),
            speed: conf.num("speed").map_or(9.0, |s| s.clamp(1.0, 60.0) as f32),
            pause: Duration::from_secs_f64(conf.num("pause").map_or(12.0, |p| p.clamp(0.0, 600.0))),
            idle: conf.str("idle").unwrap_or_else(|| "SONIDERO".into()),
            saludos: list("saludos"),
            playing: conf.str("playing").unwrap_or_else(|| "♪ {}".into()),
            colors,
            player: Player::None,
            song_first: false,
            flip: false,
            next_saludo: 0,
            run: None,
            // el primero sale pronto, no a los 12 segundos de abrir la barra
            rest_until: Instant::now() + Duration::from_secs(2),
            tick: 0,
        }
    }

    fn song(&self) -> Option<String> {
        match &self.player {
            Player::Playing(t) if !t.trim().is_empty() && t.trim() != "-" => Some(self.playing.replace("{}", t.trim())),
            _ => None,
        }
    }

    fn saludo(&mut self) -> Option<String> {
        for _ in 0..self.saludos.len() {
            let s = self.saludos[self.next_saludo % self.saludos.len()].clone();
            self.next_saludo += 1;
            let s = if s.contains("{motd}") {
                let motd = std::env::var("XDG_RUNTIME_DIR")
                    .ok()
                    .and_then(|d| std::fs::read_to_string(std::path::Path::new(&d).join("discada-motd")).ok())
                    .map(|m| m.split_whitespace().collect::<Vec<_>>().join(" "))
                    .unwrap_or_default();
                if motd.is_empty() {
                    continue;
                }
                s.replace("{motd}", &motd)
            } else {
                s
            };
            return Some(s);
        }
        None
    }

    /// El que sigue: la canción (si suena) y un saludo, uno y uno.
    fn next_text(&mut self) -> Option<String> {
        if std::mem::take(&mut self.song_first)
            && let Some(s) = self.song()
        {
            self.flip = false;
            return Some(s);
        }
        self.flip = !self.flip;
        let first = if self.flip { self.song() } else { self.saludo() };
        first.or_else(|| if self.flip { self.saludo() } else { self.song() })
    }

    fn start(&mut self, now: Instant) -> bool {
        match self.next_text() {
            Some(t) => {
                self.run = Some((t.chars().filter(|c| !c.is_control()).collect(), now));
                true
            }
            None => {
                self.rest_until = now + self.pause;
                false
            }
        }
    }

    fn lights(&self, look: &Look, cells: impl Iterator<Item = (usize, char)>) -> Line<'static> {
        let n = self.colors.len().max(1);
        let spans = cells
            .map(|(i, c)| {
                let col = self.colors.get(i % n).and_then(|name| fmt::color(look, name)).unwrap_or(look.theme.fg);
                Span::styled(c.to_string(), Style::new().fg(col))
            })
            .collect::<Vec<_>>();
        Line::from(spans)
    }
}

impl Module for Marquesina {
    fn line(&self, look: &Look) -> Option<Line<'static>> {
        let w = self.width;
        if let Some((text, since)) = &self.run {
            let t = since.elapsed().as_secs_f32();
            let off = (t * self.speed) as usize;
            // las luces corren al revés que el texto, más rápido: se ve que se mueven
            let phase = (t * 6.0) as usize;
            let n = self.colors.len().max(1);
            let total = text.len() + w;
            let cells = (0..w).map(|k| {
                let j = off + k; // posición en: w espacios + texto + …
                let c = if j >= w && j - w < text.len() { text[j - w] } else { ' ' };
                (j + n * 1000 - phase % n, c)
            });
            return Some(if off >= total { self.lights(look, (0..w).map(|k| (k, ' '))) } else { self.lights(look, cells) });
        }
        let idle: Vec<char> = self.idle.chars().take(w).collect();
        let left = (w - idle.len()) / 2;
        let cells = (0..w).map(|k| {
            let c = if k >= left && k - left < idle.len() { idle[k - left] } else { ' ' };
            (k + self.tick, c)
        });
        Some(self.lights(look, cells))
    }

    fn tooltip(&self, _: &Look) -> Option<String> {
        self.song()
    }

    fn act(&mut self, act: Act, _: u16) {
        match act {
            Act::Left => {
                self.run = None;
                self.start(Instant::now());
            }
            Act::Middle => spawn(Command::new("playerctl").arg("play-pause")),
            Act::Up => spawn(Command::new("playerctl").arg("previous")),
            Act::Down => spawn(Command::new("playerctl").arg("next")),
            Act::Right => {}
        }
    }

    fn update(&mut self, ev: &Ev) -> bool {
        let now = Instant::now();
        match ev {
            Ev::Player(p) => {
                let new_song = matches!(p, Player::Playing(t) if !matches!(&self.player, Player::Playing(o) if o == t));
                self.player = p.clone();
                if new_song {
                    // canción nueva: se anuncia en cuanto acabe lo que corre
                    self.song_first = true;
                    self.rest_until = now;
                }
                false
            }
            Ev::Tick => {
                self.tick += 1;
                if let Some((text, since)) = &self.run {
                    let done = since.elapsed().as_secs_f32() * self.speed >= (text.len() + self.width) as f32;
                    if done {
                        self.run = None;
                        self.rest_until = now + self.pause;
                    }
                    return true;
                }
                if now >= self.rest_until {
                    self.start(now);
                }
                true
            }
            _ => false,
        }
    }

    fn animating(&self) -> bool {
        self.run.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn intercala_cancion_y_saludos() {
        let mut m = Marquesina::new(Conf(json!({"saludos": ["uno", "dos"], "playing": "♪ {}"})));
        m.player = Player::Playing("Celso Piña - Cumbia sobre el río".into());
        let a = m.next_text().unwrap();
        let b = m.next_text().unwrap();
        let c = m.next_text().unwrap();
        assert_eq!(a, "♪ Celso Piña - Cumbia sobre el río");
        assert_eq!(b, "uno");
        assert_eq!(c, a);
        assert_eq!(m.next_text().unwrap(), "dos");
    }

    #[test]
    fn sin_cancion_solo_saludos() {
        let mut m = Marquesina::new(Conf(json!({"saludos": ["uno"]})));
        assert_eq!(m.next_text().as_deref(), Some("uno"));
        assert_eq!(m.next_text().as_deref(), Some("uno"));
        let mut vacia = Marquesina::new(Conf(json!({})));
        assert_eq!(vacia.next_text(), None);
    }
}
