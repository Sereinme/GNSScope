//! A single sweep from the crossbar of the G to its navigation star.
//! The animation and the playback cursor use independent clocks. The underlying
//! workbench is already laid out when the translucent cover is dismissed.
use super::*;
use rune::{Pixels, Tx};
use std::{
    f32::consts::TAU,
    sync::{Arc, LazyLock},
    time::Duration,
};

const ART: &str = include_str!("../../assets/GNSScope.svg");
// Keep the artwork's keyframes in their own time base. At normal frame rates
// the opening dial holds for 450 ms and the completed mark rests for 250 ms.
const OPENING: f64 = 0.45;
const SPEED: f64 = 0.8;
const REST: f64 = 0.25;
const MARK_READY: f64 = 1.08;
const DEPART: f32 = 1.14;
const ARRIVE: f32 = 1.64;
const END: f32 = 1.68;
const SIZE: f32 = 232.;
const ICON_CROP: f32 = SIZE / 16.;
const ICON_SIZE: f32 = SIZE - 2. * ICON_CROP;
const SCALE: f32 = SIZE / 1024.;
const X: f32 = 94.;
const Y: f32 = 24.;
const CX: f32 = X + 504. * SCALE;
const CY: f32 = Y + 519. * SCALE;
const ARM: f32 = 242.;
const SWEEP: f32 = 5.54;
const LENGTH: f32 = ARM * (1. + SWEEP);

fn path(id: &str) -> &'static str {
    let (_, element) = ART
        .split_once(&format!("<path id=\"{id}\""))
        .expect("GNSScope path");
    element
        .split_once(" d=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}
static STAR: LazyLock<rune::Path> = LazyLock::new(|| rune::Path::from_svg(path("north")));

// Crop 64 px per side from artifacts/brand/GNSScope.png, then average each
// 8×8 block in linear premultiplied RGBA and encode as straight-alpha sRGB PNG.
// Rune decodes once and keeps the 112 px image plus 56/28 px filtered mips.
static ICON: LazyLock<Pixels> = LazyLock::new(|| {
    let cache = rune::image::ImageCache::new(Arc::new(|| {}));
    let image = cache.load(include_bytes!("../../assets/workbench-icon.png").as_slice());
    image.wait().expect("embedded GNSScope thumbnail");
    image.pixels().clone()
});

pub(super) fn logo() -> El {
    el().child(
        el().key("workbench-glyph")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .pixels(&ICON),
    )
}

fn ease(x: f32, from: f32, to: f32) -> f32 {
    let u = ((x - from) / (to - from)).clamp(0., 1.);
    u * u * (3. - 2. * u)
}

// Arc length in design units. The straight part and the arc meet at three o'clock.
fn distance(x: f32, y: f32) -> f32 {
    let (dx, dy) = (x - 504., y - 519.);
    if x > 460. && (468.0..=570.0).contains(&y) {
        dx.max(0.)
    } else {
        ARM * (1. + dy.atan2(dx).rem_euclid(TAU))
    }
}

fn position(d: f32) -> [f32; 2] {
    if d < ARM {
        return [CX + d * SCALE, CY];
    }
    let angle = d / ARM - 1.;
    let radius = ARM + (290. - ARM) * ease(angle, 4.85, SWEEP);
    [
        CX + radius * SCALE * angle.cos(),
        CY + radius * SCALE * angle.sin(),
    ]
}

#[derive(Default)]
struct Clock {
    last: Option<f64>,
    elapsed: f64,
}

impl Clock {
    fn advance(&mut self, now: f64) {
        if let Some(last) = self.last.replace(now) {
            // A slow first draw or a stalled restore must not eat the animation.
            self.elapsed += (now - last).clamp(0., 0.1);
        }
    }

    fn time(&self) -> f32 {
        let moving = (self.elapsed - OPENING).max(0.) * SPEED;
        (moving - (moving - MARK_READY).clamp(0., REST * SPEED)) as f32
    }
}

pub(crate) struct Launch {
    clock: Clock,
    pixels: Pixels,
    // Only visit colored texels. The high-resolution gradient comes from the SVG.
    sweep: Vec<(usize, f32, u8)>,
    buffer: Vec<u8>,
    size: u32,
}

impl Launch {
    pub(crate) fn start(enabled: bool) -> Option<Self> {
        // Scripted analyses should land directly on the requested page. A recording
        // opts into the same animation as a live launch, driven by Rune's frame clock.
        if !enabled
            || (rune::is_headless()
                && std::env::var_os("GNSSCOPE_SPLASH").as_deref()
                    != Some(std::ffi::OsStr::new("1")))
        {
            return None;
        }
        Self::animation()
    }

    pub(crate) fn animation() -> Option<Self> {
        let image = rune::image::png_rgba8(include_bytes!("../../assets/orbit.png")).ok()?;
        let size = image.width();
        let step = 1024. / size as f32;
        let mut buffer = image.into_raw();
        let mut sweep = Vec::new();
        for (n, rgba) in buffer.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if rgba[3] > 0 {
                let x = (n as u32 % size) as f32;
                let y = (n as u32 / size) as f32;
                sweep.push((
                    n * 4 + 3,
                    distance((x + 0.5) * step, (y + 0.5) * step),
                    rgba[3],
                ));
                rgba[3] = 0;
            }
        }
        let pixels = Pixels::new();
        pixels.set(size, size, buffer.clone());
        Some(Self {
            clock: Clock::default(),
            pixels,
            sweep,
            buffer,
            size,
        })
    }

    fn head(&self) -> f32 {
        LENGTH * ease(self.clock.time(), -0.03, 0.96)
    }

    pub(crate) fn advance(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let then = self.clock.time();
        self.clock.advance(clock);
        let now = self.clock.time();
        if now >= END {
            return false;
        }
        if then < 0.96 && now != then {
            // A render still holding the last frame can prevent buffer recycling.
            if self.buffer.is_empty() {
                let Some((_, _, frame)) = self.pixels.to_rgba() else {
                    return false;
                };
                self.buffer = frame;
            }
            let d = self.head();
            for &(i, pos, alpha) in &self.sweep {
                self.buffer[i] = (alpha as f32 * ease(d - pos, 0., 120.)) as u8;
            }
            self.buffer =
                self.pixels
                    .replace(self.size, self.size, std::mem::take(&mut self.buffer));
        }
        tx.wake_after(Duration::from_millis(15));
        true
    }

    // Coordinates relative to the artboard. The final image uses the cropped
    // master, while the orbit and star still use the original design coordinates.
    fn flight(&self, cx: &Cx<State>) -> [f32; 3] {
        let p = ease(self.clock.time(), DEPART, ARRIVE);
        let source = [X + ICON_CROP, Y + ICON_CROP, ICON_SIZE];
        if p == 0. {
            return source;
        }
        let Some([ax, ay, _, _]) = cx.window_layout("launch-art") else {
            return source;
        };
        let Some([gx, gy, w, h]) = cx.window_layout_in("workbench-titlebar", "workbench-glyph")
        else {
            return source;
        };
        if w <= 0. || h <= 0. {
            return source;
        }
        if p == 1. {
            return [gx - ax, gy - ay, w];
        }
        // Approach from below, clear of the title text. The bend vanishes at
        // both endpoints, so the last frame matches even on a fractional scale.
        let bend = p * (1. - p);
        let slide = p + 0.78 * bend;
        let lift = p - 0.12 * bend;
        let size = w + (ICON_SIZE - w) * (1. - p).powi(2);
        let x = X + SIZE / 2.;
        let y = Y + SIZE / 2.;
        [
            x + (gx - ax + w / 2. - x) * slide - size / 2.,
            y + (gy - ay + h / 2. - y) * lift - size / 2.,
            size,
        ]
    }

    pub(super) fn overlay(&self, t: Theme, cx: &Cx<State>) -> El {
        let chrome = cx.chrome_insets();
        let time = self.clock.time();
        let reveal = ease(time, 0.51, 0.93);
        let [left, top, size] = self.flight(cx);
        let blend = ease(time, 1.24, 1.56);
        let exit = ease(time, 1.36, ARRIVE);
        let landed = ease(time, 0.78, 0.98);
        let star_scale = 0.08 + 1.04 * landed - 0.12 * ease(time, 0.98, 1.14);
        let [x, y] = position(self.head());
        let ink = if t.light {
            color("#103653")
        } else {
            color("#f3fdff")
        };
        let aqua = if t.light {
            color("#047990")
        } else {
            color("#5de5ee")
        };
        let sky = if t.light {
            color("#f1f7fc")
        } else {
            color("#080f1e")
        };
        let tint = if t.light {
            color("#d5f3fc")
        } else {
            color("#10344b")
        };
        let light = if t.light {
            color("#008fae")
        } else {
            color("#b9fff7")
        };
        let halo = 23. + 30. * landed;
        let flash = ease(time, 0.73, 0.92) * (1. - ease(time, 0.92, 1.24));
        let point = el()
            .absolute(x - X - halo, y - Y - halo)
            .size(2. * halo, 2. * halo)
            .radial_gradient(
                [0.5, 0.5],
                halo,
                [
                    (0., light.alpha(0.54 + flash * 0.24)),
                    (0.38, light.alpha(0.16)),
                    (1., light.alpha(0.)),
                ],
            );
        let mut ring = el().absolute(0., 0.).size(SIZE, SIZE).pixels(&self.pixels);
        if t.light {
            ring = ring.pixels_tint(color("#068ba6"));
        }
        let star = canvas(Shape::new().fill_path(&STAR, ink).view_box(1024., 1024.))
            .absolute(
                x - X - 717. * SCALE * star_scale,
                y - Y - 323. * SCALE * star_scale,
            )
            .size(SIZE * star_scale, SIZE * star_scale);
        let word = row()
            .absolute(0., 235. + (1. - reveal) * 8.)
            .w(420.)
            .center()
            .opacity(reveal * (1. - ease(time, 1.12, 1.31)))
            .child(
                literal("GNSScope", TextStyle::new(35., 645.).tracking(-1.15), ink)
                    .key("launch-wordmark"),
            );
        // Keep the orbit in master coordinates while the shared toolbar image fades in.
        let scale = size / ICON_SIZE;
        let inset = ICON_CROP * scale;
        let orbit = el()
            .absolute(-inset, -inset)
            .size(SIZE, SIZE)
            .origin(0., 0.)
            .scale(scale)
            .opacity(1. - blend)
            .child(ring.key("launch-orbit"))
            .child(point)
            .child(
                el().absolute(x - X - 4., y - Y - 4.)
                    .size(8., 8.)
                    .radius(4.)
                    .fill(ink)
                    .opacity(1. - landed),
            )
            .child(star.key("launch-star"));
        let mark = el()
            .key("launch-mark")
            .absolute(left, top)
            .size(size, size)
            .dissolve()
            .child(orbit)
            .child(
                el().absolute(0., 0.)
                    .size(size, size)
                    .pixels(&ICON)
                    .opacity(blend),
            );
        let art = el()
            .size(420., 340.)
            .key("launch-art")
            .child(
                canvas(dial(time, aqua, flash, x, y))
                    .absolute(0., 0.)
                    .size(420., 340.),
            )
            .child(word)
            .child(mark);
        let backdrop = el()
            .key("launch-backdrop")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(sky)
            .radial_gradient([0.5, 0.45], [555., 440.], [(0., tint), (1., sky)])
            .layer_opacity(1. - exit);
        let mut cover = el()
            .key("launch-screen")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .center()
            .instant_changes()
            .transition(Transition::none())
            .child(backdrop)
            .child(art);
        // Keep the painted background edge to edge, but leave native window controls alone.
        let header = if chrome.height > 0. {
            cover = cover.child(
                el().absolute(0., chrome.top)
                    .w_full()
                    .h(TITLEBAR_HEIGHT)
                    .window_drag(),
            );
            chrome.top + TITLEBAR_HEIGHT
        } else {
            0.
        };
        cover.child(
            el().key("skip-launch")
                .pin(Some(0.), Some(header), Some(0.), Some(0.))
                .role("button")
                .label(i18n::tr("Skip animation"))
                .on_press(|s: &mut State| s.launch = None),
        )
    }
}

// Two sky-plot guides fade away as the satellite settles on the star.
fn dial(time: f32, ink: Color, flash: f32, x: f32, y: f32) -> Shape {
    let mut g = Shape::new();
    let strength = (1. - ease(time, 0.64, 1.19)) * (0.58 + 0.42 * ease(time, 0., 0.17));
    let circle = |cx: f32, cy: f32, r: f32| {
        (0..=128)
            .map(|i| {
                let theta = i as f32 * TAU / 128.;
                [cx + r * theta.cos(), cy + r * theta.sin()]
            })
            .collect::<Vec<_>>()
    };
    if strength > 0. {
        for (r, alpha) in [(55., 0.24), (93., 0.12)] {
            g = g.stroke(circle(CX, CY, r), 0.75, ink.alpha(alpha * strength));
        }
        for i in 0..60 {
            let angle = i as f32 * TAU / 60.;
            let tick = |r: f32| [CX + r * angle.cos(), CY + r * angle.sin()];
            let major = i % 5 == 0;
            let len = if major { 7. } else { 2. };
            g = g.stroke(
                [tick(93.), tick(93. + len)],
                1.,
                ink.alpha(strength * if major { 0.48 } else { 0.20 }),
            );
        }
    }
    if flash > 0. {
        g = g.stroke(
            circle(x, y, 9. + 46. * ease(time, 0.8, 1.26)),
            1.,
            ink.alpha(0.44 * flash),
        );
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Scheme;
    use rune::{ChromeInsets, Env, Runtime};

    #[test]
    fn launch_clock_holds_the_dial_and_wordmark_even_after_a_slow_first_draw() {
        let mut clock = Clock::default();
        clock.advance(8.);
        clock.advance(12.);
        assert_eq!(clock.time(), 0.);
        for tick in 1..=272 {
            clock.advance(12. + tick as f64 / 100.);
            match tick {
                1..=34 => assert_eq!(clock.time(), 0.),
                36..=169 => assert!((0.0..1.08).contains(&clock.time())),
                170..=195 => assert_eq!(clock.time(), MARK_READY as f32),
                240 => assert!((DEPART..ARRIVE).contains(&clock.time())),
                268 => assert!((ARRIVE..END).contains(&clock.time())),
                272 => assert!(clock.time() >= END),
                _ => {}
            }
        }
    }

    #[test]
    fn toolbar_thumbnail_keeps_the_master_colors_and_transparent_rim() {
        let (w, h, bytes) = ICON.to_rgba().unwrap();
        assert_eq!((w, h), (112, 112));
        let rgba = |x: usize, y: usize| {
            let i = (y * w as usize + x) * 4;
            &bytes[i..i + 4]
        };
        assert_eq!(rgba(0, 0), [0, 0, 0, 0]);
        assert_eq!(rgba(56, 1), [0, 0, 0, 0]);
        assert!((180..=200).contains(&rgba(56, 4)[3]));
        assert_eq!(rgba(56, 13), [18, 69, 91, 255]);
        assert_eq!(rgba(24, 56), [74, 232, 228, 255]);
        assert_eq!(rgba(55, 88), [86, 152, 254, 255]);
        assert_eq!(rgba(75, 32), [244, 255, 255, 255]);
    }

    #[test]
    fn launch_lands_inside_the_toolbar_slot_at_both_display_scales() {
        for (viewport, scale, scheme) in [
            ((540., 520.), 1., Scheme::Light),
            ((1568., 900.), 2., Scheme::Dark),
        ] {
            let mut state = State::default();
            state.ui.scheme = scheme;
            let mut launch = Launch::animation().unwrap();
            launch.clock.elapsed = 2.78;
            state.launch = Some(launch);
            let mut rt = Runtime::new(
                state,
                crate::workbench::view,
                viewport,
                Env::new(true, scale),
            );
            let mut chrome = ChromeInsets::default();
            chrome.leading = 76.;
            chrome.top = 8.;
            chrome.height = TITLEBAR_HEIGHT;
            rt.set_chrome_insets(chrome);
            rt.frame(0.);

            let (slot, _) = rt.presented("workbench-logo").unwrap();
            let (glyph, _) = rt.presented("workbench-glyph").unwrap();
            assert_eq!(slot[2..], [28., 28.]);
            assert_eq!(glyph, slot);
            assert_eq!(rt.presented("launch-mark").unwrap().0, glyph);
            assert_eq!(slot[1] + 14., chrome.top + TITLEBAR_HEIGHT / 2.);

            rt.update(|s, _| s.launch = None);
            rt.frame(0.);
            assert_eq!(rt.presented("workbench-glyph"), Some((glyph, 1.)));
        }
    }
}
