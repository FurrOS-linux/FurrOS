//! Shared by the firmware and the control center. The slot order matches
//! Item and SLOTS: system, snapshots, Windows, safe graphics, kernels, Linux.
pub const DEFAULTS: [usize; 6] = [7, 1, 3, 2, 6, 5];
pub const KEYS: [&str; 8] = [
    "danyok", "pixie", "danyok-sketch", "mimi", "lapa", "velvet", "velvet-2", "yuki",
];

pub const PRESETS: [(&str, &[u8]); 8] = [
    (
        "Danyok",
        include_bytes!("../assets/danyok.qoi"),
    ),
    (
        "Pixie",
        include_bytes!("../assets/pixie_lying.qoi"),
    ),
    (
        "Danyok · Sketch",
        include_bytes!("../assets/danyok_sketch.qoi"),
    ),
    (
        "Mimi",
        include_bytes!("../assets/mimi.qoi"),
    ),
    (
        "Lapa",
        include_bytes!("../assets/lapa.qoi"),
    ),
    (
        "Velvet",
        include_bytes!("../assets/velvet.qoi"),
    ),
    (
        "Velvet-2",
        include_bytes!("../assets/velvet-2.qoi"),
    ),
    (
        "Yuki",
        include_bytes!("../assets/yuki.qoi"),
    ),
];
