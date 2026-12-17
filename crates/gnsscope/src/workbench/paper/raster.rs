use super::scene::{DASH, Ink, Op, Scene};
use std::io::{self, Write};
use swash::zeno::{Command, Join, Mask, PathBuilder, Placement, Stroke};
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source},
};

fn blend(pix: &mut [u8], [w, h]: [u32; 2], p: Placement, mask: &[u8], ink: Ink) {
    for (j, &alpha) in mask.iter().enumerate() {
        if alpha == 0 {
            continue;
        }
        let u = p.left + (j as u32 % p.width) as i32;
        let v = p.top + (j as u32 / p.width) as i32;
        if (u as u32) < w && (v as u32) < h {
            let offset = ((v as u32 * w + u as u32) * 3) as usize;
            for (old, fg) in pix[offset..offset + 3].iter_mut().zip(ink) {
                *old = ((u16::from(*old) * (255 - u16::from(alpha))
                    + u16::from(fg) * u16::from(alpha))
                    / 255) as u8;
            }
        }
    }
}
pub(super) fn png(s: &Scene, out: &mut impl Write) -> io::Result<()> {
    let [w, h] = s.size;
    let k = w as f32 / s.w;
    let mut pix = vec![255u8; (w * h * 3) as usize];
    let mut fonts = fontique::Collection::default();
    let mut cache = fontique::SourceCache::default();
    let mut query = fonts.query(&mut cache);
    query.set_families([
        "Arial",
        "Helvetica",
        "Liberation Sans",
        "DejaVu Sans",
        "Noto Sans",
    ]);
    let face = query
        .first_available_font()
        .ok_or_else(|| io::Error::other("No sans-serif font"))?;
    let font = FontRef::from_index(face.blob.as_ref(), face.index as usize)
        .ok_or_else(|| io::Error::other("Cannot read font"))?;
    let mut ctx = ScaleContext::new();
    let cmap = font.charmap();
    for op in &s.ops {
        match op {
            Op::Rect([x, y, a, b], ink) => {
                let left = (x * k).round() as u32;
                let top = (y * k).round() as u32;
                for v in top..(((y + b) * k).round() as u32).max(top + 1).min(h) {
                    for u in left..(((x + a) * k).round() as u32).max(left + 1).min(w) {
                        let i = ((v * w + u) * 3) as usize;
                        pix[i..i + 3].copy_from_slice(ink)
                    }
                }
            }
            Op::Path(pts, ink, width, i) => {
                let mut path: Vec<Command> = vec![];
                path.move_to([pts[0][0] * k, pts[0][1] * k]);
                for [x, y] in &pts[1..] {
                    path.line_to([x * k, y * k]);
                }
                let dash: Vec<_> = DASH[*i].iter().map(|v| v * k).collect();
                let (mask, pos) = Mask::new(&path)
                    .style(Stroke::new(width * k).join(Join::Round).dash(&dash, 0.))
                    .render();
                blend(&mut pix, s.size, pos, &mask, *ink);
            }
            Op::Text([x, y], text, size) => {
                let mut pen = x * k;
                let mut scaler = ctx.builder(font).size(size * k).build();
                let metrics = font.glyph_metrics(&[]).scale(size * k);
                for ch in text.chars() {
                    let id = cmap.map(ch);
                    if let Some(img) = Render::new(&[Source::Outline]).render(&mut scaler, id) {
                        let mut p = img.placement;
                        p.left += pen.round() as i32;
                        p.top = (y * k).round() as i32 - p.top;
                        blend(&mut pix, s.size, p, &img.data, [31, 43, 56]);
                    }
                    pen += metrics.advance_width(id);
                }
            }
        }
    }
    let mut encoder = png::Encoder::new(out, w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_pixel_dims(Some(png::PixelDimensions {
        xppu: 11811,
        yppu: 11811,
        unit: png::Unit::Meter,
    }));
    let mut writer = encoder.write_header().map_err(io::Error::other)?;
    writer.write_image_data(&pix).map_err(io::Error::other)?;
    writer.finish().map_err(io::Error::other)
}
