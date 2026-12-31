use super::*;
use ab_glyph::{point, Font, FontRef, ScaleFont};
use yaml_rust::{Yaml, YamlLoader};
pub const W: i32 = 284;
pub const H: i32 = 110;

pub(super) fn position(size: i32, width: i32, height: i32, x: i32, top: i32) -> (i32, i32) {
    let left = (x + (size - W) / 2).clamp(0, (width - W).max(0));
    let y = if top >= H + 4 {
        top - H - 4
    } else {
        top + size + 4
    };
    (left, y.clamp(0, (height - H).max(0)))
}

#[test]
fn bubble_tracks_the_sprite_and_flips_at_the_top_edge() {
    assert_eq!(position(96, 800, 600, 0, 0), (0, 100));
    assert_eq!(position(96, 800, 600, 704, 504), (800 - W, 504 - H - 4));
    assert_eq!(
        position(96, 800, 600, 352, 240),
        ((800 - W) / 2, 240 - H - 4)
    );
    assert_eq!(position(96, 200, 80, 0, 0), (0, 0));
}
#[derive(Default)]
pub struct Talk {
    clicks: Vec<Vec<String>>,
    random: Vec<String>,
    next: usize,
    part: usize,
    duration: f32,
    interval: (f32, f32),
    wait: f32,
    left: f32,
    line: String,
    pub frame_ms: u128,
}
pub(super) fn random() -> f32 {
    let mut b = [0; 2];
    use std::io::Read;
    let _ = fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b));
    u16::from_ne_bytes(b) as f32 / 65536.
}
fn lines(y: &Yaml) -> Vec<String> {
    y.as_vec()
        .into_iter()
        .flatten()
        .filter_map(Yaml::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.chars().take(240).collect())
        .collect()
}
impl Talk {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("dialogs.yml");
        let mut t = Self::parse(
            &if path
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() < 65536)
            {
                fs::read_to_string(path).unwrap_or_default()
            } else {
                String::new()
            },
            i18n::locale(),
        );
        if dir != Path::new("@kitten") {
            let conf = fs::read_to_string(dir.join("conf.yml")).unwrap_or_default();
            t.frame_ms = field(&conf, "frame_ms")
                .and_then(|v| v.parse().ok())
                .unwrap_or(160u128)
                .clamp(30, 3000);
        }
        t
    }
    fn parse(s: &str, lang: &str) -> Self {
        // No aliases or anchor expansion in downloaded dialogue files.
        let doc = if s.contains(['&', '*']) {
            Yaml::BadValue
        } else {
            YamlLoader::load_from_str(s)
                .ok()
                .and_then(|mut v| v.drain(..).next())
                .unwrap_or(Yaml::BadValue)
        };
        let local = &doc["locales"][match lang {
            "ru" => "RU",
            "pl" => "PL",
            _ => "EU",
        }];
        let pick = |k: &str| {
            if local[k].as_vec().is_some() {
                &local[k]
            } else {
                &doc[k]
            }
        };
        let mut clicks: Vec<_> = lines(pick("click")).into_iter().map(|s| vec![s]).collect();
        clicks.extend(
            pick("stories")
                .as_vec()
                .into_iter()
                .flatten()
                .map(lines)
                .filter(|v| !v.is_empty()),
        );
        let lo = doc["interval"][0].as_i64().unwrap_or(35).clamp(1, 86400);
        let hi = doc["interval"][1].as_i64().unwrap_or(85).clamp(lo, 86400);
        let mut t = Self {
            clicks,
            random: lines(pick("random")),
            duration: doc["duration"].as_i64().unwrap_or(5).clamp(1, 60) as f32,
            interval: (lo as f32, hi as f32),
            frame_ms: 170,
            ..Default::default()
        };
        t.schedule();
        t
    }
    fn schedule(&mut self) {
        self.wait = self.interval.0 + random() * (self.interval.1 - self.interval.0);
    }
    pub fn click(&mut self) -> bool {
        if self.clicks.is_empty() {
            return false;
        }
        let story = &self.clicks[self.next];
        self.line = story[self.part].clone();
        self.left = self.duration;
        self.part += 1;
        if self.part == story.len() {
            self.part = 0;
            self.next = (self.next + 1) % self.clicks.len()
        }
        self.schedule();
        true
    }
    pub fn hide(&mut self) {
        self.left = 0.;
    }
    pub fn text(&self) -> &str {
        if self.left > 0. {
            &self.line
        } else {
            ""
        }
    }
    pub fn tick(&mut self, dt: f32) {
        self.left -= dt;
        self.wait -= dt;
        if self.wait <= 0. && self.left <= 0. && self.part == 0 && !self.random.is_empty() {
            self.line = self.random[(random() * self.random.len() as f32) as usize].clone();
            self.left = self.duration;
            self.schedule();
        }
    }
}
pub fn bubble(text: &str) -> Vec<u8> {
    let font =
        FontRef::try_from_slice(include_bytes!("../../../../resources/Nunito-800.ttf")).unwrap();
    let f = font.as_scaled(19.);
    let mut img = RgbaImage::new(W as u32, H as u32);
    let mut words = vec![String::new()];
    let mut x = 0.;
    for word in text.split_whitespace() {
        let width = word
            .chars()
            .map(|c| f.h_advance(f.glyph_id(c)))
            .sum::<f32>();
        if x > 0. && x + width > W as f32 - 28. {
            if words.len() == 4 {
                words.last_mut().unwrap().push('…');
                break;
            }
            words.push(String::new());
            x = 0.;
        }
        let line = words.last_mut().unwrap();
        line.push_str(word);
        line.push(' ');
        x += width + f.h_advance(f.glyph_id(' '));
    }
    let top = H - 22 * words.len() as i32 - 20;
    for y in top..H {
        for x in 0..W {
            let dx = x - x.clamp(14, W - 15);
            let dy = y - y.clamp(top + 14, H - 15);
            let d = dx * dx + dy * dy;
            if d <= 196 {
                img.put_pixel(
                    x as _,
                    y as _,
                    Rgba(if d > 156 {
                        [127, 240, 240, 255]
                    } else {
                        [42, 26, 36, 255]
                    }),
                )
            }
        }
    }
    for (i, line) in words.iter().enumerate() {
        let mut x = 14.;
        for c in line.chars() {
            let mut g = f.scaled_glyph(c);
            g.position = point(x, (top + 26 + i as i32 * 22) as f32);
            x += f.h_advance(g.id);
            if x > W as f32 - 6. {
                break;
            }
            if let Some(o) = font.outline_glyph(g) {
                let p = o.px_bounds().min;
                o.draw(|a, b, v| {
                    if let Some(px) = img.get_pixel_mut_checked(
                        (p.x as i32 + a as i32) as u32,
                        (p.y as i32 + b as i32) as u32,
                    ) {
                        for (c, t) in px.0.iter_mut().zip([255., 240., 243.]) {
                            *c = (*c as f32 * (1. - v) + t * v) as u8
                        }
                    }
                })
            }
        }
    }
    pixels(&img)
}
#[test]
fn conversations() {
    let s = "click: [Hi]\nstories: [[One, Two]]\nrandom: [Hey]\nlocales:\n  PL:\n    click: [Hej]";
    let mut t = Talk::parse(s, "pl");
    for expected in ["Hej", "One", "Two", "Hej"] {
        assert!(t.click());
        assert_eq!(t.text(), expected)
    }
    t.tick(100.);
    assert_eq!(t.text(), "Hey");
    assert_eq!(bubble("Привет!").len(), (W * H * 4) as usize);
}
