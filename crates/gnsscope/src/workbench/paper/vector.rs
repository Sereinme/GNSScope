use super::scene::{DASH, Ink, Op, Scene};
use std::io::{self, Write};

fn hex([r, g, b]: Ink) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}
fn dash(i: usize) -> String {
    DASH[i]
        .iter()
        .map(f32::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}
pub(super) fn svg(s: &Scene, w: &mut impl Write) -> io::Result<()> {
    writeln!(
        w,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}in\" height=\"{}in\" viewBox=\"0 0 {} {}\" font-family=\"Arial,Helvetica,sans-serif\" fill=\"{}\">",
        s.size[0] as f64 / 300.,
        s.size[1] as f64 / 300.,
        s.w,
        s.h,
        hex(s.text_ink)
    )?;
    for op in &s.ops {
        match op {
            Op::Rect([x, y, a, b], ink) => writeln!(
                w,
                "<rect x=\"{x:.4}\" y=\"{y:.4}\" width=\"{a:.4}\" height=\"{b:.4}\" fill=\"{}\"/>",
                hex(*ink)
            )?,
            Op::Text([x, y], label, size) => writeln!(
                w,
                "<text x=\"{x}\" y=\"{y}\" font-size=\"{size}\">{}</text>",
                label
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
            )?,
            Op::Path(pts, ink, width, i) => {
                write!(
                    w,
                    "<path fill=\"none\" stroke=\"{}\" stroke-width=\"{width}\" stroke-linejoin=\"round\"",
                    hex(*ink)
                )?;
                if !DASH[*i].is_empty() {
                    write!(w, " stroke-dasharray=\"{}\"", dash(*i))?
                }
                write!(w, " d=\"M")?;
                for [x, y] in pts {
                    write!(w, "{x:.4} {y:.4} ")?
                }
                writeln!(w, "\"/>")?;
            }
        }
    }
    writeln!(w, "</svg>")
}

fn rgb(ink: Ink) -> String {
    let [r, g, b] = ink.map(|n| f32::from(n) / 255.);
    format!("{r:.4} {g:.4} {b:.4}")
}
// Single-page PDF 1.4. Paths, cells and searchable Type 1 text only.
pub(super) fn pdf(s: &Scene, w: &mut impl Write) -> io::Result<()> {
    let mut stream = vec![];
    let scale = s.size[0] as f32 * 72. / 300. / s.w;
    writeln!(stream, "{scale:.6} 0 0 {scale:.6} 0 0 cm 1 j")?;
    for op in &s.ops {
        match op {
            Op::Rect([x, y, a, b], ink) => writeln!(
                stream,
                "{} rg {x:.4} {:.4} {a:.4} {b:.4} re f",
                rgb(*ink),
                s.h - y - b
            )?,
            Op::Text([x, y], label, size) => {
                let text = label
                    .replace('\\', "\\\\")
                    .replace('(', "\\(")
                    .replace(')', "\\)");
                writeln!(
                    stream,
                    "{} rg BT /F1 {size} Tf {x:.4} {:.4} Td ({text}) Tj ET",
                    rgb(s.text_ink),
                    s.h - y
                )?;
            }
            Op::Path(pts, ink, width, i) => {
                writeln!(stream, "{} RG {width} w [{}] 0 d", rgb(*ink), dash(*i))?;
                for (j, [x, y]) in pts.iter().enumerate() {
                    writeln!(
                        stream,
                        "{x:.4} {:.4} {}",
                        s.h - y,
                        if j == 0 { "m" } else { "l" }
                    )?
                }
                writeln!(stream, "S")?;
            }
        }
    }
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = vec![];
    for obj in [
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.4} {:.4}] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
            s.w * scale,
            s.h * scale
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    ] {
        offsets.push(out.len());
        writeln!(out, "{} 0 obj\n{obj}\nendobj", offsets.len())?;
    }
    offsets.push(out.len());
    writeln!(out, "5 0 obj\n<< /Length {} >>\nstream", stream.len())?;
    out.extend(stream);
    writeln!(out, "endstream\nendobj")?;
    let xref = out.len();
    writeln!(out, "xref\n0 6\n0000000000 65535 f ")?;
    for pos in offsets {
        writeln!(out, "{pos:010} 00000 n ")?
    }
    writeln!(
        out,
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
    )?;
    w.write_all(&out)
}
