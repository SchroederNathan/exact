//! [`exact_game_glb`] for a browser's worker: plain exports over a
//! [`Converter`], as a WebAssembly module of its own that a page loads when a
//! person first gives it a GLB (LLP 1183.007 L6).
#![deny(unsafe_code)]
mod exports;

use exact_game_glb::{convert_with_ktx2, Budget, LargePictures};

/// Converts one GLB. `bytes` holds what the worker passes in, and then the answer.
#[derive(Default)]
pub struct Converter {
    pub bytes: Vec<u8>,
    budget: Budget,
}

impl Converter {
    /// Reads the page's limits, a line of a [`Budget`] field and its value for
    /// each. False leaves the refusal in `bytes`.
    pub fn limit(&mut self) -> bool {
        let text = String::from_utf8_lossy(&self.bytes).into_owned();
        let limited = text.lines().try_for_each(|row| set(&mut self.budget, row));
        self.answer(limited.map(|()| Vec::new()))
    }

    /// Converts the GLB in `bytes` to the file that a running world loads, for a
    /// game of `hz` ticks a second. False leaves the refusal in `bytes`.
    pub fn convert(&mut self, hz: u32) -> bool {
        let glb = std::mem::take(&mut self.bytes);
        let model = convert_with_ktx2(&glb, "model", hz, &self.budget)
            .map_err(|why| format!("{}; fix: {}", why.message, why.fix));
        drop(glb);
        let file = model.and_then(|model| {
            let bundle = model.bundle();
            bundle
                .map_err(|why| format!("the model is refused ({}); fix: {}", why.code(), why.fix()))
        });
        self.answer(file)
    }

    fn answer(&mut self, answer: Result<Vec<u8>, String>) -> bool {
        let done = answer.is_ok();
        self.bytes = answer.unwrap_or_else(String::into_bytes);
        done
    }
}

fn set(budget: &mut Budget, row: &str) -> Result<(), String> {
    let (name, value) = row.split_once(' ').unwrap_or((row, ""));
    if name == "large_pictures" {
        budget.large_pictures = match value {
            "refuse" => LargePictures::Refuse,
            "shrink" => LargePictures::Shrink,
            _ => {
                return Err(
                    "`large_pictures` is not a choice; fix: write 'refuse' or 'shrink'".into(),
                )
            }
        };
        return Ok(());
    }
    // The module's own memory ends at 4 GiB.
    let count = value.parse::<u32>();
    let count = count.map_err(|_| {
        format!("`{name}` is not a count; fix: write a whole number under 4,294,967,296")
    });
    match name {
        "document_bytes" => budget.document_bytes = count? as usize,
        "geometry_bytes" => budget.geometry_bytes = count?.into(),
        "instance_bytes" => budget.instance_bytes = count?.into(),
        "animation_bytes" => budget.animation_bytes = count?.into(),
        "picture_bytes" => budget.picture_bytes = count?.into(),
        "decode_bytes" => budget.decode_bytes = count?.into(),
        "nodes" => budget.nodes = count? as usize,
        "triangles" => budget.triangles = count?.into(),
        "picture_side" => budget.picture_side = count?,
        _ => return Err(format!("`{name}` is no limit of a conversion; fix: name a field of `exact_game_glb::Budget`, `file_bytes` or `seconds`")),
    }
    Ok(())
}
