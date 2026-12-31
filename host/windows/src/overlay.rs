//! A taskbar button follows the count and the lifetime of Explorer (LLP 1271.008 D14).

use display::Picture;
use std::cell::Cell;

#[derive(Default)]
pub(crate) struct Button {
    ready: Cell<bool>,
    count: Cell<Option<u32>>,
}

pub(crate) enum Change {
    Created,
    Count(u32),
    Appearance,
}

impl Button {
    pub(crate) fn update(
        &self,
        change: Change,
        inherit: impl FnOnce() -> u32,
        mut draw: impl FnMut(u32),
    ) {
        match change {
            Change::Created => {
                self.ready.set(true);
                // Only the first button of a new window needs another window's count.
                if self.count.get().is_none() {
                    self.count.set(Some(inherit()));
                }
            }
            Change::Count(n) => {
                let old = self.count.replace(Some(n)).unwrap_or_default();
                if !self.ready.get() || n == old {
                    return;
                }
                return draw(n);
            }
            Change::Appearance => {}
        }
        if self.ready.get() {
            if let Some(n) = self.count.get().filter(|&n| n != 0) {
                draw(n);
            }
        }
    }
}

// Three columns keep both nines and the plus distinct even at 16 pixels.
const DIGITS: [[u8; 5]; 11] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 2, 2, 2],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
    [0, 2, 7, 2, 0],
];

pub(crate) fn overlay(count: u32, side: u32, light: bool) -> (Picture, String) {
    let description = count.to_string();
    let label = if count > 99 { "99+" } else { &description };
    let (width, height) = match label.len() {
        1 => (6, 10),
        2 => (12, 10),
        _ => (11, 8),
    };
    let (w, h) = (width * side / 16, height * side / 16);
    let (left, top) = ((side - w) / 2, (side - h) / 2);
    let (ground, ink) = if light {
        (0xb10e2e00, 0xffffffff)
    } else {
        (0xff98a200, 0x260709ff)
    };
    let mut pixels = Vec::with_capacity((side * side) as usize);
    let radius = side as f32 / 2.;
    for y in 0..side {
        for x in 0..side {
            let distance = (x as f32 + 0.5 - radius).hypot(y as f32 + 0.5 - radius);
            let alpha = ((radius + 0.5 - distance).clamp(0., 1.) * 255.).round() as u32;
            let mut pixel = if alpha == 0 { 0 } else { ground | alpha };
            if (left..left + w).contains(&x) && (top..top + h).contains(&y) {
                let col = (2 * (x - left) + 1) * (4 * label.len() as u32 - 1) / (2 * w);
                let row = (2 * (y - top) + 1) * 5 / (2 * h);
                let c = label.as_bytes()[col as usize / 4];
                let digit = if c == b'+' { 10 } else { c - b'0' };
                if DIGITS[digit as usize][row as usize] & (4 >> (col % 4)) != 0 {
                    pixel = ink;
                }
            }
            pixels.push(pixel);
        }
    }
    (
        Picture {
            width: side,
            height: side,
            pixels,
        },
        description,
    )
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_button_replays_the_current_count_until_cleared() {
        let first = Button::default();
        let second = Button::default();
        let mut calls = Vec::new();
        let mut draw = |count| calls.push(count);
        let no_peer = || panic!("lost this window's count");
        first.update(Change::Count(12), no_peer, &mut draw);
        first.update(Change::Created, no_peer, &mut draw);
        first.update(Change::Count(12), no_peer, &mut draw);
        second.update(Change::Created, || first.count.get().unwrap(), &mut draw);
        first.update(Change::Count(100), no_peer, &mut draw);
        first.update(Change::Created, no_peer, &mut draw);
        first.update(Change::Appearance, no_peer, &mut draw);
        first.update(Change::Count(0), no_peer, &mut draw);
        first.update(Change::Created, no_peer, &mut draw);
        assert_eq!(calls, [12, 12, 100, 100, 100, 0]);
    }

    #[test]
    fn pixels_spell_the_count_on_each_taskbar() {
        for light in [true, false] {
            for scale in [1usize, 2] {
                let side = 16 * scale;
                for (count, rows) in [
                    (1, [".#.", "##.", ".#.", ".#.", "###"]),
                    (12, [".#..###", "##....#", ".#..###", ".#..#..", "###.###"]),
                    (
                        100,
                        [
                            "###.###....",
                            "#.#.#.#..#.",
                            "###.###.###",
                            "..#...#..#.",
                            "###.###....",
                        ],
                    ),
                ] {
                    let (icon, description) = overlay(count, side as u32, light);
                    assert_eq!(description, count.to_string());
                    assert_eq!(icon.pixels.len(), side * side);
                    assert_eq!(icon.pixels[0], 0);
                    let ink = if light { 0xffffffff } else { 0x260709ff };
                    let width = if count == 1 {
                        6
                    } else if count == 12 {
                        12
                    } else {
                        11
                    };
                    let height = if count < 100 { 10 } else { 8 };
                    for (y, row) in rows.iter().enumerate() {
                        let py = (16 - height) / 2 * scale + (2 * y + 1) * height * scale / 10;
                        for (x, mark) in row.bytes().enumerate() {
                            let px = (16 - width) * scale / 2
                                + (2 * x + 1) * width * scale / (2 * row.len());
                            assert_eq!(
                                icon.pixels[py * side + px] == ink,
                                mark == b'#',
                                "{count} at {px},{py}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn maximized_windows_can_receive_the_first_taskbar_button_message() {
    let pump = include_str!("win32.rs")
        .split_once("unsafe fn pump<")
        .unwrap()
        .1;
    let install = pump.find("SetWindowLongPtrW(hwnd, GWLP_USERDATA").unwrap();
    let show = pump.find("ShowWindow(hwnd, SW_SHOWMAXIMIZED)").unwrap();
    let measure = pump.find("client_size(hwnd)?").unwrap();
    assert!(install < show && show < measure);
}
