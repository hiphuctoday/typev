//! The V / E icon, drawn in code so there are no image files to ship.

pub const SIZE: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    Vietnamese,
    English,
    /// The app in front is on the off list.
    Paused {
        vietnamese: bool,
    },
}

type Segment = [(f32, f32); 2];
const V: [Segment; 2] = [[(9.0, 8.5), (16.0, 23.5)], [(16.0, 23.5), (23.0, 8.5)]];
const E: [Segment; 4] = [
    [(11.0, 8.5), (11.0, 23.5)],
    [(11.0, 8.5), (21.5, 8.5)],
    [(11.0, 16.0), (20.0, 16.0)],
    [(11.0, 23.5), (21.5, 23.5)],
];

fn distance(p: (f32, f32), [a, b]: Segment) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy);
    let t = t.clamp(0.0, 1.0);
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// Top-down RGBA pixels, `SIZE` by `SIZE`.
pub fn rgba(look: Look) -> Vec<u8> {
    let (color, vietnamese) = match look {
        Look::Vietnamese => ([200, 30, 45], true),
        Look::English => ([35, 95, 190], false),
        Look::Paused { vietnamese } => ([125, 125, 125], vietnamese),
    };
    let strokes: &[Segment] = if vietnamese { &V } else { &E };
    let mut pixels = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let p = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded square: distance outside a 9-unit core, radius 6.
            let (cx, cy) = ((p.0 - 16.0).abs() - 9.0, (p.1 - 16.0).abs() - 9.0);
            let outside = cx.max(0.0).hypot(cy.max(0.0)) - 6.0;
            let alpha = (0.5 - outside).clamp(0.0, 1.0);
            let near = strokes.iter().map(|s| distance(p, *s)).fold(f32::MAX, f32::min);
            let ink = (2.5 - near).clamp(0.0, 1.0);
            pixels.extend(color.map(|c| (c as f32 + (255.0 - c as f32) * ink) as u8));
            pixels.push((alpha * 255.0) as u8);
        }
    }
    pixels
}
