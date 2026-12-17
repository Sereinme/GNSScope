use std::ops::Range;

use rune::{Color, Shape};

use crate::{telemetry::AcqGrid, workbench::Theme};

const X: f32 = 1.20;
const Y: f32 = 0.83;
const Z: f32 = 1.16;
const DEFAULT_ROTATION: [f32; 2] = [-0.65, 0.62];

/// Sequential viridis hues with an indigo floor and an even OKLab lightness ramp.
pub(super) fn color(level: f32) -> Color {
    const CHROMA: [[f32; 2]; 9] = [
        [0.033486, -0.093228],
        [0.040182, -0.116060],
        [-0.006839, -0.097674],
        [-0.054648, -0.060712],
        [-0.093528, -0.017048],
        [-0.126480, 0.035090],
        [-0.140470, 0.100999],
        [-0.109441, 0.159463],
        [-0.038997, 0.181727],
    ];
    let level = if level.is_nan() {
        0.0
    } else {
        level.clamp(0.0, 1.0)
    };
    let at = level * (CHROMA.len() - 1) as f32;
    let i = (at as usize).min(CHROMA.len() - 2);
    let f = at - i as f32;
    let [[a, b], [next_a, next_b]] = [CHROMA[i], CHROMA[i + 1]];
    Color::from_oklab([
        0.28 + 0.637 * level,
        a + f * (next_a - a),
        b + f * (next_b - b),
        1.0,
    ])
}

pub(super) fn draw(
    grid: &AcqGrid,
    size: [f32; 2],
    [rows, cols]: [Range<usize>; 2],
    cursor: [usize; 2],
    rotation: [f32; 2],
    db: bool,
    t: Theme,
) -> Shape {
    if size.iter().any(|&v| !v.is_finite() || v < 16.0) {
        return Shape::new();
    }
    let size = size.map(|v| v.min(1_000_000.0));
    let marker_scale = (size[0].min(size[1]) / 48.0).min(1.0);
    let row_count = grid.doppler_hz.len();
    let col_count = grid.code_chips.len();
    let rows = rows.start.min(row_count)..rows.end.min(row_count);
    let cols = cols.start.min(col_count)..cols.end.min(col_count);
    let camera = Camera::new(size, rotation);
    let mut shape = frame(&camera, t);
    if rows.is_empty() || cols.is_empty() || grid.power.is_empty() {
        return axes(shape, &camera, t);
    }

    let visible = |[row, col]: [usize; 2]| rows.contains(&row) && cols.contains(&col);
    let (maximum, strongest) = strongest_in(grid, 0..row_count, 0..col_count);
    let reported = [grid.peak_row, grid.peak_col];
    let peak = if maximum > 0.0 && power_at(grid, reported) == maximum {
        Some(reported)
    } else {
        strongest
    };
    let peak = peak.filter(|&index| visible(index));
    let local_peak = peak.or_else(|| strongest_in(grid, rows.clone(), cols.clone()).1);
    let cursor = visible(cursor).then_some(cursor);

    let row_indices = samples(
        rows.clone(),
        (size[1] / 11.0) as usize,
        12..=36,
        local_peak.map(|p| p[0]),
        cursor.map(|p| p[0]),
    );
    let col_indices = samples(
        cols.clone(),
        (size[0] / 12.0) as usize,
        20..=72,
        local_peak.map(|p| p[1]),
        cursor.map(|p| p[1]),
    );
    let xs = coordinates(&grid.code_chips[cols.clone()], cols.start, &col_indices, X);
    let ys = coordinates(&grid.doppler_hz[rows.clone()], rows.start, &row_indices, Y);
    let columns = xs.len();
    let mut vertices = Vec::with_capacity(ys.len() * columns);
    for (&row, &y) in row_indices.iter().zip(&ys) {
        for (&col, &x) in col_indices.iter().zip(&xs) {
            let level = normalized(power_at(grid, [row, col]), maximum, db);
            let world = [x, y, Z * level];
            vertices.push(Vertex {
                world,
                projected: camera.project(world),
                level,
            });
        }
    }
    let mesh_index = |[row, col]: [usize; 2]| {
        Some(
            row_indices.binary_search(&row).ok()? * columns
                + col_indices.binary_search(&col).ok()?,
        )
    };
    let mut markers = [peak, cursor].map(|index| {
        index.and_then(mesh_index).map(|i| Marker {
            point: vertices[i].projected,
            hidden: false,
        })
    });

    if columns > 1 && ys.len() > 1 {
        let mut batch = Triangles::new(2 * (columns - 1) * (ys.len() - 1));
        let [near_x, near_y] = camera.near();
        let row_inks: Vec<_> = (0..ys.len())
            .map(|i| edge_ink(i, &row_indices, cursor.map(|p| p[0]), t.cyan, t))
            .collect();
        let col_inks: Vec<_> = (0..columns)
            .map(|i| edge_ink(i, &col_indices, cursor.map(|p| p[1]), Color::WHITE, t))
            .collect();

        // A ray advances monotonically toward the near ends of both horizontal axes. This
        // traversal sorts all overlapping faces, including a steep peak that folds in projection.
        for row in 0..ys.len() - 1 {
            let r0 = cell(row, ys.len(), near_y);
            let r1 = r0 + 1;
            let dy = ys[r1] - ys[r0];
            for col in 0..columns - 1 {
                let c0 = cell(col, columns, near_x);
                let c1 = c0 + 1;
                let dx = xs[c1] - xs[c0];
                let at = |r: usize, c: usize| vertices[r * columns + c];
                let [a, b, c, d] = [at(r0, c0), at(r0, c1), at(r1, c0), at(r1, c1)];
                let faces = [
                    ([a, b, c], [row_inks[r0], col_inks[c0]]),
                    ([d, c, b], [row_inks[r1], col_inks[c1]]),
                ];
                // Keep the mesh diagonal fixed while orbiting. Its ground-plane normal
                // tells us which half of this cell a ray meets first.
                let first = usize::from(camera.sin_az * dy - camera.cos_az * dx < 0.0);
                for (face, edges) in [faces[first], faces[1 - first]] {
                    batch.face(face, edges, &mut markers);
                }
            }
        }
        shape = shape.triangles(batch.points, batch.colors);
    } else {
        // A zoom window can collapse to a single Doppler bin or code phase.
        for pair in vertices.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            let ink = color((a.level + b.level) * 0.5);
            let line = [a.projected.point, b.projected.point];
            shape = shape.stroke(line, 2.3, ink);
            if cursor.is_some() {
                let accent = if columns > 1 { t.cyan } else { Color::WHITE };
                shape = shape.stroke(line, 0.85, ink.mix(accent.mix(Color::WHITE, 0.45), 0.75));
            }
        }
        if let [v] = vertices.as_slice() {
            shape = diamond(shape, v.projected.point, 2.4, color(v.level));
        }
    }

    shape = axes(shape, &camera, t);
    if let Some(peak) = markers[0] {
        let ring = diamond_points(peak.point.point, 5.5 * marker_scale);
        let accent = t.amber;
        if peak.hidden {
            for i in [0, 2] {
                shape = shape.stroke([ring[i], ring[i + 1]], 1.25 * marker_scale, accent);
            }
        } else {
            shape = shape
                .stroke_with(
                    ring,
                    true,
                    2.8 * marker_scale,
                    rune::LineCap::Round,
                    Color::BLACK.alpha(0.78),
                )
                .stroke_with(
                    ring,
                    true,
                    1.55 * marker_scale,
                    rune::LineCap::Round,
                    accent,
                );
        }
    }
    if let Some(cursor) = markers[1] {
        let p = cursor.point.point;
        shape = diamond(shape, p, 3.4 * marker_scale, Color::BLACK.alpha(0.82));
        shape = diamond(shape, p, 2.1 * marker_scale, Color::WHITE);
        if cursor.hidden {
            shape = diamond(shape, p, 1.1 * marker_scale, Color::BLACK);
        }
    }
    shape
}

fn cell(step: usize, len: usize, near: f32) -> usize {
    if near > 0.0 { step } else { len - 2 - step }
}

fn power_at(grid: &AcqGrid, [row, col]: [usize; 2]) -> f32 {
    let width = grid.code_chips.len();
    if col >= width || row >= grid.doppler_hz.len() {
        return 0.0;
    }
    row.checked_mul(width)
        .and_then(|i| i.checked_add(col))
        .and_then(|i| grid.power.get(i).copied())
        .unwrap_or(0.0)
}

fn strongest_in(
    grid: &AcqGrid,
    rows: Range<usize>,
    cols: Range<usize>,
) -> (f32, Option<[usize; 2]>) {
    let width = grid.code_chips.len();
    let mut maximum = 0.0;
    let mut strongest = None;
    for (r, row) in grid
        .power
        .chunks(width)
        .enumerate()
        .take(rows.end)
        .skip(rows.start)
    {
        let start = cols.start.min(row.len());
        let end = cols.end.min(row.len());
        for (c, &power) in row[start..end].iter().enumerate() {
            if power > maximum && power.is_finite() {
                maximum = power;
                strongest = Some([r, start + c]);
            }
        }
    }
    (maximum, strongest)
}

fn normalized(power: f32, maximum: f32, db: bool) -> f32 {
    if maximum <= 0.0 || !power.is_finite() || power <= 0.0 {
        return 0.0;
    }
    let ratio = (f64::from(power) / f64::from(maximum)).min(1.0);
    if db {
        ((10.0 * ratio.log10() + 36.0) / 36.0).max(0.0) as f32
    } else {
        ratio as f32
    }
}

fn samples(
    range: Range<usize>,
    budget: usize,
    limits: std::ops::RangeInclusive<usize>,
    peak: Option<usize>,
    cursor: Option<usize>,
) -> Vec<usize> {
    let count = budget
        .clamp(*limits.start(), *limits.end())
        .min(range.len());
    if count == range.len() {
        return range.collect();
    }
    let mut indices = Vec::with_capacity(count + 4);
    let span = range.len() - 1;
    let steps = count - 1;
    indices
        .extend((0..=steps).map(|i| range.start + (span / steps) * i + (span % steps) * i / steps));
    if let Some(p) = peak {
        indices.extend(
            [p.saturating_sub(1), p, p.saturating_add(1)]
                .into_iter()
                .filter(|i| range.contains(i)),
        );
    }
    indices.extend(cursor);
    indices.sort_unstable();
    indices.dedup();
    indices
}

fn coordinates(axis: &[f32], start: usize, indices: &[usize], extent: f32) -> Vec<f32> {
    if axis.len() == 1 {
        return vec![0.0];
    }
    let first = f64::from(axis[0]);
    let span = f64::from(axis[axis.len() - 1]) - first;
    let physical = span.is_finite() && span > 0.0 && axis.windows(2).all(|v| v[0] < v[1]);
    indices
        .iter()
        .map(|&i| {
            let i = i - start;
            let fraction = if physical {
                (f64::from(axis[i]) - first) / span
            } else {
                i as f64 / (axis.len() - 1) as f64
            };
            (2.0 * fraction as f32 - 1.0) * extent
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Projected {
    point: [f32; 2],
    depth: f32,
}

struct Camera {
    sin_az: f32,
    cos_az: f32,
    sin_el: f32,
    cos_el: f32,
    scale: f32,
    offset: [f32; 2],
}

impl Camera {
    fn new(size: [f32; 2], rotation: [f32; 2]) -> Self {
        let [az, el] = std::array::from_fn(|i| {
            if rotation[i].is_finite() {
                rotation[i]
            } else {
                DEFAULT_ROTATION[i]
            }
        });
        let (sin_az, cos_az) = az.sin_cos();
        let (sin_el, cos_el) = el.clamp(0.12, 1.42).sin_cos();
        let mut camera = Self {
            sin_az,
            cos_az,
            sin_el,
            cos_el,
            scale: 1.0,
            offset: [0.0; 2],
        };
        let half_width = cos_az.abs() * X + sin_az.abs() * Y;
        let half_ground = (sin_az.abs() * X + cos_az.abs() * Y) * sin_el;
        let height = 2.0 * half_ground + cos_el * Z;
        let pad = 12.0_f32.min(size[0].min(size[1]) * 0.25);
        camera.scale =
            ((size[0] - 2.0 * pad) / (2.0 * half_width)).min((size[1] - 2.0 * pad) / height);
        camera.offset = [size[0] * 0.5, (size[1] + cos_el * Z * camera.scale) * 0.5];
        camera
    }

    fn near(&self) -> [f32; 2] {
        [self.sin_az.signum() * X, -self.cos_az.signum() * Y]
    }

    fn project(&self, [x, y, z]: [f32; 3]) -> Projected {
        let right = self.cos_az * x + self.sin_az * y;
        let near = self.sin_az * x - self.cos_az * y;
        Projected {
            point: [
                self.offset[0] + self.scale * right,
                self.offset[1] + self.scale * (near * self.sin_el - z * self.cos_el),
            ],
            depth: near * self.cos_el + z * self.sin_el,
        }
    }
}

fn frame(camera: &Camera, t: Theme) -> Shape {
    let [x, y] = camera.near();
    let point = |world| camera.project(world).point;
    let floor = [[-x, -y, 0.0], [x, -y, 0.0], [x, y, 0.0], [-x, y, 0.0]];
    let back_x = [[-x, -y, 0.0], [-x, y, 0.0], [-x, y, Z], [-x, -y, Z]];
    let back_y = [[-x, -y, 0.0], [x, -y, 0.0], [x, -y, Z], [-x, -y, Z]];
    let tint = t.field.mix(t.border, if t.light { 0.24 } else { 0.33 });
    let mut shape = Shape::new()
        .fill(back_x.map(point), tint)
        .fill(back_y.map(point), tint.mix(t.panel, 0.52))
        .fill(floor.map(point), tint.mix(t.panel, 0.22));
    let mut line = |a, b, outer| {
        let ink = if outer {
            t.border.mix(t.quiet, 0.36)
        } else {
            t.grid.mix(t.quiet, 0.20)
        };
        shape = std::mem::take(&mut shape).stroke([point(a), point(b)], 0.8, ink);
    };
    let ticks = (camera.scale / 25.0).round().clamp(3.0, 7.0) as usize;
    for i in 0..=ticks {
        let f = i as f32 / ticks as f32;
        let (gx, gy, z) = ((2.0 * f - 1.0) * x, (2.0 * f - 1.0) * y, Z * f);
        let outer = i == 0 || i == ticks;
        line([gx, y, 0.0], [gx, -y, 0.0], outer);
        line([gx, -y, 0.0], [gx, -y, Z], outer);
        line([x, gy, 0.0], [-x, gy, 0.0], outer);
        line([-x, gy, 0.0], [-x, gy, Z], outer);
        if i != 0 {
            line([-x, y, z], [-x, -y, z], outer);
            line([-x, -y, z], [x, -y, z], outer);
        }
    }
    shape
}

fn axes(mut shape: Shape, camera: &Camera, t: Theme) -> Shape {
    let [near_x, near_y] = camera.near();
    let left_x = -X * camera.cos_az.signum();
    let left_y = -Y * camera.sin_az.signum();
    let ink = t.quiet.mix(t.ink, 0.27);
    // The arrows point toward increasing code phase, Doppler, and power at every azimuth.
    for [start, end] in [
        [[-X, near_y, 0.0], [X, near_y, 0.0]],
        [[near_x, -Y, 0.0], [near_x, Y, 0.0]],
        [[left_x, left_y, 0.0], [left_x, left_y, Z]],
    ] {
        let a = camera.project(start).point;
        let b = camera.project(end).point;
        let [dx, dy] = difference(b, a);
        let length = dx.hypot(dy);
        if length < 1.0 {
            continue;
        }
        let head = (length * 0.28).min(5.4) / length;
        let (u, v) = (dx * head, dy * head);
        shape = shape.stroke([a, b], 1.15, ink).fill(
            [
                b,
                [b[0] - u - 0.44 * v, b[1] - v + 0.44 * u],
                [b[0] - u + 0.44 * v, b[1] - v - 0.44 * u],
            ],
            ink,
        );
    }
    shape
}

fn diamond_points([x, y]: [f32; 2], radius: f32) -> [[f32; 2]; 4] {
    [
        [x - radius, y],
        [x, y - radius],
        [x + radius, y],
        [x, y + radius],
    ]
}

fn diamond(shape: Shape, center: [f32; 2], radius: f32, ink: Color) -> Shape {
    shape.fill(diamond_points(center, radius), ink)
}

#[derive(Clone, Copy)]
struct Vertex {
    world: [f32; 3],
    projected: Projected,
    level: f32,
}

#[derive(Clone, Copy)]
struct Marker {
    point: Projected,
    hidden: bool,
}

fn difference<const N: usize>(a: [f32; N], b: [f32; N]) -> [f32; N] {
    std::array::from_fn(|i| a[i] - b[i])
}

fn cross([ax, ay]: [f32; 2], [bx, by]: [f32; 2]) -> f32 {
    ax * by - ay * bx
}

fn mix_point(a: [f32; 2], b: [f32; 2], f: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
}

#[derive(Clone, Copy)]
struct EdgeInk {
    color: Color,
    width: f32,
    strength: f32,
}

fn edge_ink(
    i: usize,
    indices: &[usize],
    cursor: Option<usize>,
    accent: Color,
    t: Theme,
) -> Option<EdgeInk> {
    if cursor == Some(indices[i]) {
        Some(EdgeInk {
            color: accent.mix(Color::WHITE, 0.45),
            width: 0.88,
            strength: 0.86,
        })
    } else if i.is_multiple_of(indices.len().div_ceil(10)) || i + 1 == indices.len() {
        Some(EdgeInk {
            color: t.ink.mix(Color::WHITE, 0.73),
            width: 0.40,
            strength: 0.22,
        })
    } else {
        None
    }
}

struct Triangles {
    points: Vec<[f32; 2]>,
    colors: Vec<Color>,
}

impl Triangles {
    fn new(count: usize) -> Self {
        Self {
            points: Vec::with_capacity(count * 3),
            colors: Vec::with_capacity(count),
        }
    }

    fn push(&mut self, points: [[f32; 2]; 3], ink: Color) {
        self.points.extend(points);
        self.colors.push(ink);
    }

    fn face(
        &mut self,
        vertices: [Vertex; 3],
        edges: [Option<EdgeInk>; 2],
        markers: &mut [Option<Marker>; 2],
    ) {
        let [a, b, c] = vertices.map(|v| v.projected.point);
        let ab = difference(b, a);
        let ac = difference(c, a);
        let area = cross(ab, ac);
        if area.abs() < 0.0001 {
            return;
        }
        for marker in markers.iter_mut().flatten().filter(|marker| !marker.hidden) {
            let p = difference(marker.point.point, a);
            let u = cross(p, ac) / area;
            let v = cross(ab, p) / area;
            if u >= -0.00001 && v >= -0.00001 && u + v <= 1.00001 {
                let [da, db, dc] = vertices.map(|v| v.projected.depth);
                marker.hidden = da + u * (db - da) + v * (dc - da) > marker.point.depth + 0.0001;
            }
        }

        let [origin, u, v] = vertices.map(|v| v.world);
        let [ux, uy, uz] = difference(u, origin);
        let [vx, vy, vz] = difference(v, origin);
        let nz = ux * vy - uy * vx;
        let nx = (uy * vz - uz * vy) * nz.signum();
        let ny = (uz * vx - ux * vz) * nz.signum();
        let norm = (nx * nx + ny * ny + nz * nz).sqrt();
        let light = if norm > 0.0 {
            (-0.42 * nx - 0.32 * ny + 0.85 * nz.abs()) / norm
        } else {
            0.85
        };
        let paint = |[a, b, c]: [f32; 3]| {
            let hi = a.max(b).max(c);
            let average = (a + b + c) / 3.0;
            let base = color(average + 0.25 * (hi - average));
            Color {
                r: base.r * (0.84 + 0.16 * light),
                g: base.g * (0.84 + 0.16 * light),
                b: base.b * (0.84 + 0.16 * light),
                ..base
            }
            .mix(Color::WHITE, (light - 0.7).max(0.0) * 0.10)
        };
        let [la, lb, lc] = vertices.map(|v| v.level);
        let ink = paint([la, lb, lc]);
        let spread = la.max(lb).max(lc) - la.min(lb).min(lc);
        if spread > 0.20 && area.abs() > 6.0 {
            // Tessellate steep faces for a color gradient without changing their geometry.
            let [ab, ac, bc] = [
                mix_point(a, b, 0.5),
                mix_point(a, c, 0.5),
                mix_point(b, c, 0.5),
            ];
            let [lab, lac, lbc] = [(la + lb) * 0.5, (la + lc) * 0.5, (lb + lc) * 0.5];
            self.push([a, ab, ac], paint([la, lab, lac]));
            self.push([ab, b, bc], paint([lab, lb, lbc]));
            self.push([ac, bc, c], paint([lac, lbc, lc]));
            self.push([ab, bc, ac], paint([lab, lbc, lac]));
        } else {
            self.push([a, b, c], ink);
        }

        // Each half-stroke stays inside its own face and is covered by any nearer face.
        for ((end, opposite), edge) in [(b, c), (c, b)].into_iter().zip(edges) {
            if let Some(edge) = edge {
                let [dx, dy] = difference(end, a);
                let f = (edge.width * dx.hypot(dy) / area.abs()).min(0.28);
                let inner_a = mix_point(a, opposite, f);
                let inner_b = mix_point(end, opposite, f);
                let ink = ink.mix(edge.color, edge.strength);
                self.push([a, end, inner_b], ink);
                self.push([a, inner_b, inner_a], ink);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        preferences::{Preferences, Scheme},
        workbench::theme,
    };
    use rune::shape::Op;

    fn test_theme(light: bool) -> Theme {
        let scheme = if light { Scheme::Light } else { Scheme::Dark };
        theme(
            Preferences {
                scheme,
                ..Preferences::default()
            },
            false,
        )
    }

    fn grid(rows: usize, cols: usize) -> AcqGrid {
        let mut power = vec![1.0; rows * cols];
        let peak_row = rows / 2 + 1;
        let peak_col = cols / 2 + 1;
        power[peak_row * cols + peak_col] = 100.0;
        AcqGrid {
            prn: 11,
            at_ms: 0,
            doppler_hz: (0..rows).map(|r| r as f32 * 250.0 - 10_000.0).collect(),
            code_chips: (0..cols).map(|c| c as f32 * 0.25).collect(),
            power,
            peak_row,
            peak_col,
            simulated: true,
        }
    }

    #[test]
    fn projection_axes_and_fit() {
        let camera = Camera::new([680.0, 360.0], DEFAULT_ROTATION);
        let origin = camera.project([0.0; 3]).point;
        assert!(camera.project([X, 0.0, 0.0]).point[0] > origin[0]);
        assert!(camera.project([0.0, Y, 0.0]).point[0] < origin[0]);
        let up = camera.project([0.0, 0.0, Z]).point;
        assert_eq!(up[0], origin[0]);
        assert!(up[1] < origin[1]);

        for size in [[16.0, 16.0], [180.0, 850.0], [1200.0, 230.0]] {
            for az in [-2.2, -0.65, 0.0, 0.6, 2.3, f32::MAX, f32::NAN] {
                for el in [0.0, 0.62, 1.9, f32::NAN] {
                    let camera = Camera::new(size, [az, el]);
                    for x in [-X, X] {
                        for y in [-Y, Y] {
                            for z in [0.0, Z] {
                                let p = camera.project([x, y, z]).point;
                                assert!(
                                    p.into_iter()
                                        .zip(size)
                                        .all(|(v, limit)| (3.99..=limit - 3.99).contains(&v))
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn axis_uses_physical_spacing_inside_window() {
        let coords = coordinates(&[-f32::MAX, 0.0, f32::MAX], 7, &[7, 8, 9], X);
        assert_eq!(coords, [-X, 0.0, X]);
        let coords = coordinates(&[-1000.0, -999.0, -750.0, 0.0], 40, &[40, 42, 43], Y);
        assert_eq!(coords, [-Y, -Y * 0.5, Y]);
        assert_eq!(
            coordinates(&[f32::NAN, 0.0, f32::INFINITY], 0, &[0, 1, 2], X),
            [-X, 0.0, X]
        );
        assert_eq!(coordinates(&[400.0], 10, &[10], Y), [0.0]);
    }

    #[test]
    fn global_power_reference_and_palette() {
        let mut grid = grid(9, 21);
        grid.power[0] = f32::INFINITY;
        grid.power[1] = f32::NAN;
        assert_eq!(strongest_in(&grid, 0..9, 0..21), (100.0, Some([5, 11])));
        assert_eq!(strongest_in(&grid, 0..4, 0..8), (1.0, Some([0, 2])));
        assert_eq!(normalized(1.0, 100.0, false), 0.01);
        assert!((normalized(1.0, 100.0, true) - 16.0 / 36.0).abs() < 1e-6);
        assert_eq!(normalized(f32::MIN_POSITIVE, f32::MAX, true), 0.0);
        assert_eq!(normalized(f32::NAN, 100.0, true), 0.0);
        assert_eq!(normalized(100.0, 0.0, false), 0.0);
        assert_eq!(normalized(100.0, 100.0, true), 1.0);
        assert_eq!(color(f32::NAN), color(0.0));
        assert_eq!(color(f32::INFINITY), color(1.0));
        let lightness: Vec<_> = (0..=100)
            .map(|i| color(i as f32 / 100.0).to_oklab()[0])
            .collect();
        assert!(lightness.windows(2).all(|p| p[0] < p[1]));
    }

    #[test]
    fn batch_keeps_peak_neighbors_and_exact_cursor() {
        let grid = grid(81, 4093);
        let (row, col) = (grid.peak_row, grid.peak_col);
        let cursor = [8, 1517];
        let size = [350.0, 180.0];
        let rows = samples(0..81, 16, 12..=36, Some(row), Some(cursor[0]));
        let cols = samples(0..4093, 29, 20..=72, Some(col), Some(cursor[1]));
        assert!(
            [0, row - 1, row, row + 1, cursor[0], 80]
                .iter()
                .all(|i| rows.contains(i))
        );
        assert!(
            [0, col - 1, col, col + 1, cursor[1], 4092]
                .iter()
                .all(|i| cols.contains(i))
        );

        let shape = draw(
            &grid,
            size,
            [0..81, 0..4093],
            cursor,
            DEFAULT_ROTATION,
            false,
            test_theme(false),
        );
        let camera = Camera::new(size, DEFAULT_ROTATION);
        let at = |[r, c]: [usize; 2], level| {
            let x = coordinates(&grid.code_chips, 0, &[c], X)[0];
            let y = coordinates(&grid.doppler_hz, 0, &[r], Y)[0];
            camera.project([x, y, level * Z]).point
        };
        let batches: Vec<_> = shape
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::Tris { points, colors } => Some((points, colors)),
                _ => None,
            })
            .collect();
        assert_eq!(batches.len(), 1);
        let (points, colors) = batches[0];
        assert!(points.contains(&at([row, col], 1.0)));
        assert!(points.contains(&at([row, col - 1], 0.01)));
        assert!(points.contains(&at(cursor, 0.01)));
        assert!(colors.len() < 4_000);
        assert!(shape.ops.len() < 65);
    }

    #[test]
    fn a_nearer_face_hides_a_marker_on_the_same_ray() {
        let camera = Camera::new([600.0, 350.0], DEFAULT_ROTATION);
        let step = 0.3;
        let near = [
            step * camera.sin_az * camera.cos_el,
            -step * camera.cos_az * camera.cos_el,
            step * camera.sin_el,
        ];
        let foot = camera.project([0.0; 3]);
        let raised = camera.project(near);
        assert!(
            difference(foot.point, raised.point)
                .into_iter()
                .all(|d| d.abs() < 0.0001)
        );
        assert!(raised.depth > foot.depth);
        let mut markers = [
            Some(Marker {
                point: foot,
                hidden: false,
            }),
            Some(Marker {
                point: raised,
                hidden: false,
            }),
        ];
        let face = [
            [near[0] - 0.1, near[1] - 0.1, near[2]],
            [near[0] + 0.1, near[1] - 0.1, near[2]],
            [near[0], near[1] + 0.1, near[2]],
        ];
        Triangles::new(1).face(
            face.map(|world| Vertex {
                world,
                projected: camera.project(world),
                level: world[2] / Z,
            }),
            [None; 2],
            &mut markers,
        );
        assert!(markers[0].unwrap().hidden);
        assert!(!markers[1].unwrap().hidden);
        assert_eq!(cell(0, 4, X), 0);
        assert_eq!(cell(0, 4, -X), 2);
    }

    #[test]
    fn handles_small_windows_bad_values_and_empty_ranges() {
        let mut grid = grid(7, 9);
        let peak = [grid.peak_row, grid.peak_col];
        let t = test_theme(true);
        assert!(
            draw(
                &grid,
                [3.0, f32::NAN],
                [0..7, 0..9],
                peak,
                DEFAULT_ROTATION,
                true,
                t
            )
            .is_empty()
        );
        let size = [16.0, 16.0];
        let single = draw(
            &grid,
            size,
            [peak[0]..peak[0] + 1, peak[1]..peak[1] + 1],
            peak,
            [f32::NAN; 2],
            true,
            t,
        );
        grid.doppler_hz[2] = f32::NAN;
        grid.power.truncate(14);
        grid.power.fill(f32::INFINITY);
        grid.peak_row = usize::MAX;
        let clipped = draw(
            &grid,
            size,
            [0..usize::MAX, 0..usize::MAX],
            [usize::MAX; 2],
            [f32::MAX, -f32::MAX],
            true,
            t,
        );
        let empty = draw(
            &grid,
            size,
            [usize::MAX..usize::MAX, 0..0],
            peak,
            DEFAULT_ROTATION,
            false,
            t,
        );
        for shape in [single, clipped, empty] {
            assert!(!shape.is_empty());
            for op in &shape.ops {
                let (points, radius) = match op {
                    Op::Stroke { points, width, .. } => (points, width * 0.5),
                    Op::Fill { points, .. } | Op::Tris { points, .. } => (points, 0.0),
                    _ => panic!("unexpected surface operation"),
                };
                assert!(
                    points
                        .iter()
                        .flatten()
                        .all(|v| (radius..=16.0 - radius).contains(v))
                );
            }
        }
    }

    #[test]
    #[ignore = "CPU timing for shape generation; run in release mode"]
    fn measure_full_grid() {
        use std::{hint::black_box, time::Instant};

        let mut grid = grid(81, 4093);
        for (i, power) in grid
            .power
            .iter_mut()
            .enumerate()
            .filter(|(_, power)| **power < 100.0)
        {
            *power = ((i as u32).wrapping_mul(2_654_435_761) >> 24) as f32 * 0.024 + 0.01;
        }
        let t = test_theme(false);
        for [width, height] in [[350.0, 180.0], [960.0, 440.0]] {
            let mut micros = Vec::with_capacity(100);
            let mut triangle_count = 0;
            for i in 0..100 {
                let before = Instant::now();
                let shape = black_box(draw(
                    black_box(&grid),
                    [width, height],
                    [0..81, 0..4093],
                    [41, 2047],
                    [-0.65 + i as f32 * 0.02, 0.62],
                    true,
                    t,
                ));
                micros.push(before.elapsed().as_micros());
                triangle_count = triangle_count.max(
                    shape
                        .ops
                        .iter()
                        .filter_map(|op| match op {
                            Op::Tris { colors, .. } => Some(colors.len()),
                            _ => None,
                        })
                        .sum(),
                );
            }
            micros.sort_unstable();
            eprintln!(
                "{width}×{height}: {} µs median, {} µs p95, {triangle_count} peak triangles",
                micros[50], micros[94]
            );
        }
    }
}
