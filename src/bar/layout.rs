//! Where things are on the bar. Pure arithmetic, no drawing and no Windows calls.

// Sizes in dip. Bar + margin fit the 48 dip the Windows taskbar already reserves.
pub const BAR: f32 = 44.0;
pub const MARGIN: f32 = 3.0;
pub const ICON: f32 = 30.0;
pub const CELL: f32 = 38.0;
const PAD: f32 = 8.0;
const SEP: f32 = 13.0;
/// The speaker, alone or with the battery next to it.
pub const SPEAKER: f32 = 36.0;
pub const BATTERY: f32 = 40.0;
const CLOCK: f32 = 78.0;
const CHEVRON: f32 = 28.0;
const TRAY_CELL: f32 = 28.0;
pub const TRAY_ICON: f32 = 16.0;
/// Hovered app icons grow this much, and so do their neighbours, less and less, up to `REACH` away.
pub const GROW: f32 = 0.6;
const REACH: f32 = CELL * 2.4;
/// Room around the pill for the shadow, the widened pill and tooltips.
pub const SIDE: f32 = 90.0;
pub const ABOVE: f32 = 56.0;
/// Icons grow upwards from this line, px from the top of the window.
pub fn icon_base(s: f32) -> f32 {
    (ABOVE + BAR / 2.0 + ICON / 2.0 - 1.0) * s
}
/// Top and height of a tooltip.
pub const TIP: (f32, f32) = (9.0, 25.0);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Start,
    App(usize),
    Sep,
    /// Opens the panel with the other tray icons.
    Chevron,
    Tray(usize),
    /// Opens the control centre. Dragged sideways or turned with the wheel it is the volume.
    Status,
    Clock,
}

impl Kind {
    /// Dock icons grow in a wave; the small buttons on the right light up on their own instead.
    pub fn is_icon(self) -> bool {
        matches!(self, Kind::Start | Kind::App(_))
    }
}

/// A slot of the bar, x and width in px from the pill's left edge.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub kind: Kind,
    pub x: f32,
    pub w: f32,
}

/// The bar at rest, and its width. `status`: width of the button of the control centre, dip, if there is one.
pub fn slots(apps: usize, chevron: bool, tray: usize, status: Option<f32>, s: f32) -> (Vec<Slot>, f32) {
    let mut x = PAD * s;
    let mut out = vec![];
    let icons = std::iter::once(Kind::Start).chain((0..apps).map(Kind::App)).map(|k| (k, CELL));
    let tray = chevron.then_some((Kind::Chevron, CHEVRON)).into_iter().chain((0..tray).map(|i| (Kind::Tray(i), TRAY_CELL)));
    for (kind, w) in icons.chain([(Kind::Sep, SEP)]).chain(tray).chain(status.map(|w| (Kind::Status, w))).chain([(Kind::Clock, CLOCK)]) {
        out.push(Slot { kind, x, w: w * s });
        x += w * s;
    }
    (out, x + PAD * s)
}

/// An app held with its middle at `x`: where it may be, as far as there are apps, and whose place that is.
pub fn place_of(base: &[Slot], x: f32) -> Option<(f32, usize)> {
    let apps = || base.iter().filter(|s| matches!(s.kind, Kind::App(_)));
    let (first, last) = (apps().next()?, apps().last()?);
    let x = x.clamp(first.x + first.w / 2.0, last.x + last.w / 2.0);
    Some((x, apps().position(|s| x < s.x + s.w)?))
}

/// Does the mouse at `p` call the bar out over a film? Only on the last line of the screen, which ends at `bottom`: the
/// buttons of players are right above it. `bar`: from where to where the bar would be, with some room on both sides.
pub fn calls(p: (i32, i32), bottom: i32, bar: (i32, i32)) -> bool {
    p.1 == bottom - 1 && p.0 >= bar.0 && p.0 < bar.1
}

/// Dock magnification: icons near `cursor` widen while the point under the cursor stays put.
/// Returns the new slots, relative to the resting pill's left edge, and the new left and right edges.
pub fn magnify(base: &[Slot], width: f32, cursor: f32, amount: f32, s: f32) -> (Vec<Slot>, f32, f32) {
    let grow = |b: &Slot| {
        if !b.kind.is_icon() {
            return 0.0;
        }
        let d = ((b.x + b.w / 2.0 - cursor).abs() / (REACH * s)).min(1.0);
        b.w * GROW * amount * (1.0 + (d * std::f32::consts::PI).cos()) / 2.0
    };
    let left = -base.iter().map(|b| grow(b) * ((cursor - b.x) / b.w).clamp(0.0, 1.0)).sum::<f32>();
    let mut added = left;
    let out = base
        .iter()
        .map(|b| {
            let slot = Slot { x: b.x + added, w: b.w + grow(b), ..*b };
            added += grow(b);
            slot
        })
        .collect();
    (out, left, width + added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magnify_keeps_the_point_under_the_cursor() {
        let (base, width) = slots(6, true, 3, Some(SPEAKER + BATTERY), 1.5);
        for cursor in [0.0, 40.0, 171.3, 300.0, width] {
            let (out, l, r) = magnify(&base, width, cursor, 1.0, 1.5);
            assert!(l <= 0.0 && r >= width);
            for (b, o) in base.iter().zip(&out) {
                if cursor >= b.x && cursor < b.x + b.w {
                    let (was, now) = ((cursor - b.x) / b.w, (cursor - o.x) / o.w);
                    assert!((was - now).abs() < 1e-3, "{:?} {was} {now}", b.kind);
                }
            }
            assert!(out.windows(2).all(|p| (p[0].x + p[0].w - p[1].x).abs() < 0.01), "no gaps");
        }
    }

    #[test]
    fn small_buttons_stay_put_while_icons_shrink_back() {
        let (base, width) = slots(6, true, 2, Some(SPEAKER), 1.0);
        let chevron = base.iter().find(|b| b.kind == Kind::Chevron).unwrap();
        for amount in [1.0, 0.5, 0.0] {
            let (out, ..) = magnify(&base, width, chevron.x + 10.0, amount, 1.0);
            let now = out.iter().find(|b| b.kind == Kind::Chevron).unwrap();
            assert!((now.x - chevron.x).abs() < 0.01 && now.w == chevron.w);
        }
    }

    #[test]
    fn only_the_last_line_calls_the_bar() {
        let call = |x, y| calls((x, y), 1440, (900, 1700));
        assert!(call(900, 1439) && call(1300, 1439));
        assert!(!call(1300, 1438) && !call(1300, 1440), "a player's buttons, and the screen below");
        assert!(!call(899, 1439) && !call(1700, 1439));
    }

    #[test]
    fn a_held_app_stays_among_the_apps() {
        let (base, width) = slots(4, true, 1, None, 1.0);
        let middle = |i: usize| base[i + 1].x + CELL / 2.0;
        assert_eq!(place_of(&base, -500.0), Some((middle(0), 0)));
        assert_eq!(place_of(&base, width + 500.0), Some((middle(3), 3)));
        assert_eq!(place_of(&base, middle(1) + CELL * 0.4).unwrap().1, 1);
        assert_eq!(place_of(&base, middle(1) + CELL * 0.6).unwrap().1, 2);
        assert_eq!(place_of(&slots(0, false, 0, None, 1.0).0, 10.0), None);
    }

    #[test]
    fn at_rest_nothing_moves() {
        let (base, width) = slots(3, false, 0, None, 1.0);
        let (out, l, r) = magnify(&base, width, 50.0, 0.0, 1.0);
        assert_eq!((l, r), (0.0, width));
        assert!(base.iter().zip(&out).all(|(a, b)| a.x == b.x && a.w == b.w));
    }
}
