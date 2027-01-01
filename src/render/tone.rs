//! What colours a row of the screen has, calmly: one for each large part, such as windows side by side or the panes of one.

const PARTS: usize = 4;
/// Parts are no narrower than this share of the row.
const LEAST: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Part {
    /// Where it ends on the screen. The last ones reach as far as asked for.
    pub right: i32,
    /// RGB, 0..1.
    pub colour: [f32; 3],
}

/// From left to right. Those not needed repeat the last one.
pub type Tone = [Part; PARTS];

/// The colour at column `x` of the screen.
pub fn at(tone: &Tone, x: i32) -> [f32; 3] {
    tone.iter().find(|p| x < p.right).unwrap_or(&tone[PARTS - 1]).colour
}

/// No difference anybody would see?
pub fn alike(a: &Tone, b: &Tone) -> bool {
    a.iter().zip(b).all(|(a, b)| a.right.abs_diff(b.right) <= 4 && apart(a.colour, b.colour) < 1.5 / 255.0)
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

/// The tone of BGRA pixels, the first of which is at column `left`.
pub fn of(px: &[u8], left: i32) -> Tone {
    let least = px.len() / 4 / LEAST;
    let mut ends = vec![px.len() / 4];
    // Halves, then their halves.
    for _ in 0..PARTS.ilog2() {
        let mut from = 0;
        for end in ends.clone() {
            ends.extend(cut(&px[from * 4..end * 4], least).map(|k| from + k));
            from = end;
        }
        ends.sort();
    }
    let starts = std::iter::once(0).chain(ends.clone());
    let mut parts: Vec<(usize, usize, [f32; 3])> = starts.zip(ends).map(|(from, end)| (from, end, most(&px[from * 4..end * 4]))).collect();
    // Between two of the same colour, and smaller than them: a picture on a page, not a pane.
    while let Some(i) = parts.windows(3).position(|p| !differ(p[0].2, p[2].2) && 2 * (p[1].1 - p[1].0) < p[2].1 - p[0].0) {
        parts[i].1 = parts[i + 2].1;
        parts.drain(i + 1..i + 3);
    }
    std::array::from_fn(|i| match parts.get(i) {
        Some(p) if i + 1 < parts.len() => Part { right: left + p.1 as i32, colour: p.2 },
        _ => Part { right: i32::MAX, colour: parts[parts.len() - 1].2 },
    })
}

/// Different enough for two panes, not just for shades of one.
fn differ(a: [f32; 3], b: [f32; 3]) -> bool {
    apart(a, b) > 0.1
}

/// Similar colours count as one: 16 steps per channel.
fn bin(p: &[u8]) -> usize {
    (p[2] as usize >> 4) << 8 | (p[1] as usize >> 4) << 4 | p[0] as usize >> 4
}

/// Where `px` falls into two parts that each have a colour of their own, if it does.
fn cut(px: &[u8], least: usize) -> Option<usize> {
    // How many of the first 0, 1, 2... pixels have the colour most frequent among them.
    fn leads<'a>(px: impl Iterator<Item = &'a [u8]>) -> Vec<usize> {
        let (mut all, mut top) = (vec![0; 1 << 12], 0);
        let next = px.map(|p| {
            let n = &mut all[bin(p)];
            *n += 1;
            top = top.max(*n);
            top
        });
        std::iter::once(0).chain(next).collect()
    }
    let n = px.len() / 4;
    let (first, last) = (leads(px.chunks_exact(4)), leads(px.chunks_exact(4).rev()));
    let k = (least..=n.checked_sub(least)?).rev().max_by_key(|k| first[*k] + last[n - k])?;
    // A side full of pictures has no colour to speak of, and something small at the edge is no side.
    let plain = first[k] >= (k * 2 / 5).max(least) && last[n - k] >= ((n - k) * 2 / 5).max(least);
    (plain && differ(most(&px[..k * 4]), most(&px[k * 4..]))).then_some(k)
}

/// The most frequent colour. Not the average: under a dark page with a bright picture in it, that would be a grey found
/// nowhere.
fn most(px: &[u8]) -> [f32; 3] {
    // Each colour has its count, then the sums of its channels.
    let mut all = vec![[0u32; 4]; 1 << 12];
    for p in px.chunks_exact(4) {
        let c = &mut all[bin(p)];
        *c = [c[0] + 1, c[1] + p[2] as u32, c[2] + p[1] as u32, c[3] + p[0] as u32];
    }
    let [n, r, g, b] = all.into_iter().max_by_key(|c| c[0]).unwrap_or_default();
    [r, g, b].map(|v| (v / n.max(1)) as f32 / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: [u8; 4] = [38, 37, 36, 255];
    const GREY: [u8; 4] = [128, 128, 128, 255];
    const WHITE: [u8; 4] = [255; 4];

    fn row(parts: &[(usize, [u8; 4])]) -> Vec<u8> {
        parts.iter().flat_map(|(n, c)| c.repeat(*n)).collect()
    }

    /// Where the parts end, but the last, and their red.
    fn seen(px: &[u8]) -> (Vec<i32>, Vec<u8>) {
        let t = of(px, -100);
        let n = t.iter().position(|p| p.right == i32::MAX).unwrap() + 1;
        (t[..n - 1].iter().map(|p| p.right).collect(), t[..n].iter().map(|p| (p.colour[0] * 255.0).round() as u8).collect())
    }

    #[test]
    fn the_page_gives_the_tone_not_the_picture_in_it() {
        let photo: Vec<u8> = (0..100).flat_map(|x| if (30..70).contains(&x) { [255, 255, 255 - x, 255] } else { DARK }).collect();
        assert_eq!(seen(&photo), (vec![], vec![36]));
        assert_eq!(seen(&row(&[(50, DARK), (30, WHITE), (20, DARK)])), (vec![], vec![36]));
        // Too small to be a pane.
        assert_eq!(seen(&row(&[(92, DARK), (8, WHITE)])), (vec![], vec![36]));
        // Shades of one colour.
        assert_eq!(seen(&row(&[(40, DARK), (60, [50, 50, 50, 255])])).0, vec![]);
        assert_eq!(seen(&[]), (vec![], vec![0]));
    }

    #[test]
    fn each_pane_has_its_own() {
        assert_eq!(seen(&row(&[(31, DARK), (69, WHITE)])), (vec![-69], vec![36, 255]));
        assert_eq!(seen(&row(&[(33, DARK), (33, GREY), (34, WHITE)])), (vec![-67, -34], vec![36, 128, 255]));
        assert_eq!(seen(&row(&[(15, DARK), (70, WHITE), (15, DARK)])), (vec![-85, -15], vec![36, 255, 36]));
        // Something small on one of them does not matter.
        assert_eq!(seen(&row(&[(10, DARK), (5, WHITE), (25, DARK), (30, WHITE), (6, GREY), (24, WHITE)])), (vec![-60], vec![36, 255]));
    }

    #[test]
    fn colours_by_column() {
        let t = of(&row(&[(40, DARK), (60, WHITE)]), 0);
        assert_eq!((at(&t, -5), at(&t, 39), at(&t, 40), at(&t, 9999)), (t[0].colour, t[0].colour, [1.0; 3], [1.0; 3]));
        assert!(alike(&t, &of(&row(&[(41, DARK), (59, WHITE)]), 0)) && !alike(&t, &of(&row(&[(60, DARK), (40, WHITE)]), 0)));
    }
}
