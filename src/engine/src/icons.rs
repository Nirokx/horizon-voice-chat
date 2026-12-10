//! The voice chat's player icons, as Horizon draws marks: filled rectangles
//! `(x, y, width, height, ARGB)` in an 8x8 box (the Tab list draws one after a
//! player's head). A speaker, with sound waves while talking, a cross while
//! muted, off or not connected to the voice server.

type Mark = &'static [(u8, u8, u8, u8, u32)];

const WHITE: u32 = 0xFFFF_FFFF;
const GREEN: u32 = 0xFF55_FF55;
const AQUA: u32 = 0xFF55_FFFF;
const GREY: u32 = 0xFFAA_AAAA;
const DARK: u32 = 0xFF55_5555;
const RED: u32 = 0xFFFF_5555;

/// The speaker: a box and a cone, in `c`.
macro_rules! speaker {
    ($c:expr) => {
        [(0, 2, 2, 4, $c), (2, 1, 1, 6, $c), (3, 0, 1, 8, $c)]
    };
}

/// Two sound waves right of the speaker, in `c`.
macro_rules! waves {
    ($c:expr) => {
        [(5, 2, 1, 4, $c), (7, 1, 1, 6, $c)]
    };
}

/// A small cross right of the speaker, in `c`.
macro_rules! cross {
    ($c:expr) => {
        [(5, 2, 1, 1, $c), (7, 2, 1, 1, $c), (6, 3, 1, 1, $c), (5, 4, 1, 1, $c), (7, 4, 1, 1, $c)]
    };
}

const fn join<const A: usize, const B: usize, const N: usize>(
    a: [(u8, u8, u8, u8, u32); A],
    b: [(u8, u8, u8, u8, u32); B],
) -> [(u8, u8, u8, u8, u32); N] {
    let mut out = [(0, 0, 0, 0, 0); N];
    let mut i = 0;
    while i < A {
        out[i] = a[i];
        i += 1;
    }
    while i < N {
        out[i] = b[i - A];
        i += 1;
    }
    out
}

static TALKING: [(u8, u8, u8, u8, u32); 5] = join(speaker!(WHITE), waves!(GREEN));
static WHISPERING: [(u8, u8, u8, u8, u32); 5] = join(speaker!(WHITE), waves!(AQUA));
static MUTED: [(u8, u8, u8, u8, u32); 8] = join(speaker!(GREY), cross!(RED));
static OFF: [(u8, u8, u8, u8, u32); 8] = join(speaker!(RED), cross!(RED));
static DISCONNECTED: [(u8, u8, u8, u8, u32); 8] = join(speaker!(DARK), cross!(DARK));

/// What a player's icon shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Talking,
    Whispering,
    Muted,
    Off,
    Disconnected,
}

impl Icon {
    pub fn mark(self) -> Mark {
        match self {
            Icon::Talking => &TALKING,
            Icon::Whispering => &WHISPERING,
            Icon::Muted => &MUTED,
            Icon::Off => &OFF,
            Icon::Disconnected => &DISCONNECTED,
        }
    }
}
