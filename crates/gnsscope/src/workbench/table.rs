//! Keep the same column boundaries in the header and body, including at both
//! ends of a horizontal scroll. Wheel and trackpad scrolling stay continuous.
use super::{ITEM_GAP, Icon, RELATED_GAP, Theme, activate_button, icon_button};
use crate::State;
use crate::workspace::Analysis;
use rune::{El, Live, row};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Edge {
    #[default]
    First,
    Between,
    Last,
}

pub(super) struct Columns {
    pub widths: Vec<f32>,
    pub gutter: f32,
    pub total: f32,
    viewport: f32,
}

impl Columns {
    pub fn new(viewport: f32, minimums: impl Iterator<Item = f32>) -> Self {
        let mut widths: Vec<_> = minimums.collect();
        let gaps = widths.len().saturating_sub(1) as f32 * ITEM_GAP;
        let minimum = widths.iter().sum::<f32>() + gaps;
        let gutter = if minimum > viewport {
            fit_ends(&mut widths, viewport - 2. * ITEM_GAP);
            ITEM_GAP
        } else {
            ((viewport - minimum) / 2.).min(ITEM_GAP)
        };
        let total = widths.iter().sum::<f32>() + gaps + 2. * gutter;
        Self {
            widths,
            gutter,
            total,
            viewport,
        }
    }

    pub fn overflows(&self) -> bool {
        self.total > self.viewport + 0.01
    }

    pub fn section(
        &self,
        t: Theme,
        pane: &Analysis<'_>,
        key: &'static str,
        panel: El,
        heading: El,
        (frame, body): (El, El),
    ) -> El {
        let scroll = pane.control_key(&format!("{key}-scroll"));
        let frame = frame.key(&scroll);
        if !self.overflows() {
            return panel.child(heading).child(frame.child(body));
        }

        let side = pane.side;
        let at = pane
            .diagnostics
            .table_edges
            .get(key)
            .copied()
            .unwrap_or_default();
        let previous = pane.control_key(&format!("{key}-prev"));
        let next = pane.control_key(&format!("{key}-next"));
        let mut tools = row().center_y().gap(ITEM_GAP);
        for (button, title, icon, edge, x) in [
            (
                &previous,
                "Previous columns",
                Icon::Previous,
                Edge::First,
                0.,
            ),
            (&next, "Next columns", Icon::Next, Edge::Last, self.total),
        ] {
            let scroll = scroll.clone();
            let control =
                icon_button(t, button, title, icon, false, at == edge).wheel_scrolls(&scroll);
            tools = tools.child(if at == edge {
                control
            } else {
                // Each table fits in two views, even in the narrowest split pane.
                activate_button(control, move |_, tx| tx.scroll_to_x(&scroll, x))
            });
        }
        let heading = row()
            .center_y()
            .gap(RELATED_GAP)
            .child(heading.min_w(0.).grow(1.))
            .child(tools);
        // Track wheel scrolling and keyboard reveals as well as button presses.
        // Only rebuild when a button's enabled state changes.
        let viewport = Live::new([0.; 4]);
        let frame = frame.drawn_rect_into(&viewport);
        let body = body.on_drawn_layout_tx(move |s: &mut State, [x, _, w, _], tx| {
            let [left, _, width, _] = viewport.get();
            let edge = if x >= left - 0.5 {
                Edge::First
            } else if x + w <= left + width + 0.5 {
                Edge::Last
            } else {
                Edge::Between
            };
            let current = s
                .pane_diagnostics_mut(side)
                .table_edges
                .entry(key)
                .or_default();
            if *current == edge {
                tx.live_only();
                return;
            }
            *current = edge;
            if tx.focus_visible() {
                if edge == Edge::First && tx.focused() == Some(&previous) {
                    tx.focus(&next, true);
                } else if edge == Edge::Last && tx.focused() == Some(&next) {
                    tx.focus(&previous, true);
                }
            }
        });
        panel.child(heading).child(frame.child(body))
    }
}

fn fit_ends(widths: &mut [f32], available: f32) {
    // Find the longest prefix and suffix that fit at their minimum widths.
    let fit = |columns: &mut dyn Iterator<Item = &f32>| {
        let mut spare = available + ITEM_GAP;
        let mut count = 0;
        for &width in columns {
            if width + ITEM_GAP > spare {
                break;
            }
            spare -= width + ITEM_GAP;
            count += 1;
        }
        (count, spare)
    };
    let (end, mut left) = fit(&mut widths.iter());
    let (tail, mut right) = fit(&mut widths.iter().rev());
    let start = widths.len() - tail;
    let spread = |columns: &mut [f32], spare: f32| {
        let extra = spare / columns.len().max(1) as f32;
        for width in columns {
            *width += extra;
        }
    };
    // Shared columns consume space at both ends. Only distribute their common
    // allowance once, then fill any remaining space in the outer columns.
    if start < end {
        let shared = left.min(right);
        spread(&mut widths[start..end], shared);
        left -= shared;
        right -= shared;
    }
    spread(&mut widths[..end.min(start)], left);
    spread(&mut widths[end.max(start)..], right);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_ends_preserves_minima_and_whole_columns_at_both_edges() {
        let minima = [42., 56., 61., 36., 52.];
        let extent = |cols: &[f32]| cols.iter().sum::<f32>() + (cols.len() - 1) as f32 * ITEM_GAP;
        // Include disjoint ends, a shared middle column, and room for all columns.
        for half_points in 280..=560 {
            let viewport = half_points as f32 / 2.;
            let layout = Columns::new(viewport, minima.into_iter());
            assert_eq!(layout.overflows(), extent(&minima) > viewport);
            for (&width, minimum) in layout.widths.iter().zip(minima) {
                assert!(width >= minimum);
            }
            if !layout.overflows() {
                assert_eq!(layout.widths, minima);
                continue;
            }
            let available = viewport - 2. * layout.gutter;
            let end = (1..=minima.len())
                .rfind(|&n| extent(&minima[..n]) <= available)
                .unwrap();
            let start = (0..minima.len())
                .find(|&i| extent(&minima[i..]) <= available)
                .unwrap();
            for cols in [&layout.widths[..end], &layout.widths[start..]] {
                assert!(
                    (extent(cols) - available).abs() < 0.01,
                    "{viewport} {cols:?}"
                );
            }
        }
    }
}
