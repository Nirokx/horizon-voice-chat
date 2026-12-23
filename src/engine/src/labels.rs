//! Labels above players in the world: which voice chat group each is in, as
//! the camera the frame is drawn from sees them.

/// The frame's camera: its position, and where it draws a point of the world,
/// as normalised device x and y (-1 to 1, y up); None behind it.
pub struct Camera<'a> {
    pub pos: [f64; 3],
    pub project: &'a dyn Fn([f64; 3]) -> Option<[f32; 2]>,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Labels show for players this close.
pub const RANGE: f64 = 64.0;
/// Above the eyes, clear of the name tag.
const ABOVE_EYES: f64 = 0.95;

/// A label's text centred at `at` (GUI pixels), in `rgb`.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub at: [f32; 2],
    pub rgb: u32,
}

/// The labels for `players` (eye position, group name, whether it is the
/// player's own group), the farthest first so the nearest draws on top.
pub fn place(camera: &Camera<'_>, size: [f32; 2], players: &[([f64; 3], String, bool)]) -> Vec<Label> {
    let mut placed: Vec<(f64, Label)> = players
        .iter()
        .filter_map(|(eye, group, ours)| {
            let point = [eye[0], eye[1] + ABOVE_EYES, eye[2]];
            let d = sub(point, camera.pos);
            let distance = dot(d, d).sqrt();
            if distance > RANGE {
                return None;
            }
            let [x, y] = (camera.project)(point)?;
            let at = [(x + 1.0) / 2.0 * size[0], (1.0 - y) / 2.0 * size[1]];
            let on_screen = (0.0..=size[0]).contains(&at[0]) && (0.0..=size[1]).contains(&at[1]);
            on_screen.then(|| {
                (distance, Label { text: format!("[{group}]"), at, rgb: if *ours { 0x55FF55 } else { 0xFFFF55 } })
            })
        })
        .collect();
    placed.sort_by(|a, b| b.0.total_cmp(&a.0));
    placed.into_iter().map(|(_, l)| l).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_ahead_gets_a_label_above_the_middle() {
        // Looking south along +Z, a field of view of 90 degrees.
        let project = |p: [f64; 3]| (p[2] > 0.0).then(|| [-p[0] / p[2] / 2.0, (p[1] - 65.62) / p[2]].map(|v| v as f32));
        let camera = Camera { pos: [0.0, 65.62, 0.0], project: &project };
        let size = [400.0, 200.0];
        let players = vec![
            ([0.0, 65.62, 10.0], "Builders".to_owned(), false),
            ([0.0, 65.62, 5.0], "Mine".to_owned(), true),
            ([0.0, 65.62, -10.0], "Behind".to_owned(), false),
            ([0.0, 65.62, 100.0], "Far".to_owned(), false),
        ];
        let labels = place(&camera, size, &players);
        assert_eq!(labels.len(), 2);
        // The farther one first, the nearer drawn over it.
        assert_eq!(labels[0].text, "[Builders]");
        assert_eq!((labels[1].text.as_str(), labels[1].rgb), ("[Mine]", 0x55FF55));
        assert!((labels[0].at[0] - 200.0).abs() < 0.01 && labels[0].at[1] < 100.0);
    }
}
