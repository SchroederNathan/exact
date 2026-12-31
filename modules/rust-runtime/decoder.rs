//! The picture that a worker of the page has an app's `IMAGE_DECODER` read (LLP 1172.008.003 D3). The
//! build compiles this file into the provider's own crate, so it uses only `std`. The worker makes an
//! instance for each picture, so what is static here belongs to one picture.
use super::picture::{ImageDecoder, Srgb};
use std::{cell::RefCell, panic};

/// What the worker reads: whether there is a picture (1) or a reason (2), the size of the original,
/// the size of the pixels, and where the pixels or the text of the reason are.
#[repr(C)]
pub struct Answer {
    kind: u32,
    natural: [u32; 2],
    size: [u32; 2],
    start: *const u8,
    length: usize,
}

struct Picture {
    input: Vec<u8>,
    output: Vec<u8>,
    answer: Answer,
}

thread_local! {
    static PICTURE: RefCell<Picture> = const {
        RefCell::new(Picture {
            input: Vec::new(),
            output: Vec::new(),
            answer: Answer {
                kind: 0,
                natural: [0; 2],
                size: [0; 2],
                start: std::ptr::null(),
                length: 0,
            },
        })
    };
}

/// Where the worker writes the file.
pub fn input(length: usize) -> *mut u8 {
    PICTURE.with_borrow_mut(|picture| {
        picture.input = vec![0; length];
        picture.input.as_mut_ptr()
    })
}

pub fn run(decode: ImageDecoder, width: u32, height: u32) {
    // A panic traps here, and its text is then the answer.
    panic::set_hook(Box::new(|panic| {
        give(2, [0; 2], [0; 2], panic.to_string().into())
    }));
    let file = PICTURE.with_borrow_mut(|picture| std::mem::take(&mut picture.input));
    match decode(&file, (width, height)) {
        None => {}
        Some(Err(reason)) => give(2, [0; 2], [0; 2], reason.into()),
        Some(Ok(Srgb {
            natural,
            width,
            height,
            rgba,
        })) => give(1, natural.into(), [width, height], rgba),
    }
}

fn give(kind: u32, natural: [u32; 2], size: [u32; 2], output: Vec<u8>) {
    PICTURE.with_borrow_mut(|picture| {
        picture.answer = Answer {
            kind,
            natural,
            size,
            start: output.as_ptr(),
            length: output.len(),
        };
        picture.output = output;
    });
}

pub fn answer() -> *const Answer {
    PICTURE.with_borrow(|picture| &raw const picture.answer)
}
