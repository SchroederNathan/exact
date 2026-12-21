use exact_plan::Value;
use exact_windows::{Answer, Calls, Sources};
use exact_windows_form::SelectedNote;
use std::{path::PathBuf, sync::mpsc};

#[cfg(test)]
#[path = "../tests/desktop/collection.rs"]
mod tests;

struct Selection(Vec<PathBuf>, mpsc::Sender<Vec<SelectedNote>>);

#[cfg(windows)]
pub(super) fn choose() -> Result<Option<(SelectedNote, usize)>, String> {
    let paths = exact_windows::choose(
        "Find in up to 32 notes in one folder",
        Some(("Markdown", "*.md")),
    )
    .map_err(|e| e.to_string())?;
    if paths.is_empty() {
        return Ok(None);
    }
    let plan = exact_plan::Plan::decode(include_bytes!(concat!(env!("OUT_DIR"), "/search.plan")))
        .map_err(|e| format!("Cannot load Notes search: {e:?}"))?;
    let (tx, rx) = mpsc::channel();
    let Some(choice) = exact_windows::run_picker(plan, Selection(paths, tx), "accepted")? else {
        return Ok(None);
    };
    let picked = rx.try_recv().ok().and_then(|notes| resolve(notes, &choice));
    picked
        .map(Some)
        .ok_or_else(|| "Choose a note from this search.".into())
}

fn resolve(notes: Vec<SelectedNote>, choice: &str) -> Option<(SelectedNote, usize)> {
    let (id, line) = choice.split_once(':')?;
    let note = notes.into_iter().nth(id.parse().ok()?)?;
    // A name match returns zero. Text Services counts UTF-16 units
    // from the first visible character, after any byte order mark.
    let caret = match line.parse::<usize>().ok()? {
        0 | 1 => 0,
        n => {
            let (end, _) = note.text().match_indices('\n').nth(n - 2)?;
            note.text()[..=end].encode_utf16().count()
        }
    };
    Some((note, caret))
}

impl Sources for Selection {
    const NAMES: &'static [&'static str] = &["selectedNotes"];
    const SINGLE_INPUT: bool = true;
}

impl Calls for Selection {
    fn call(&mut self, name: &str, args: &[Value], answer: Answer) {
        let paths = std::mem::take(&mut self.0);
        if name != "selectedNotes"
            || !args.is_empty()
            || paths.is_empty()
            || paths.len() > 32
            || paths.iter().any(|p| p.parent() != paths[0].parent())
        {
            return answer.give(Err("Choose up to 32 notes from one folder.".into()));
        }
        let picked = self.1.clone();
        // Dropping the answer also wakes the window if the thread cannot start.
        let _ = std::thread::Builder::new().spawn(move || {
            let mut notes = Vec::new();
            let mut rows = Vec::new();
            for path in &paths {
                let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                let Ok(note) = SelectedNote::read(path) else {
                    continue;
                };
                rows.push(Value::record(vec![
                    notes.len().to_string().into(),
                    name.into(),
                    note.text().into(),
                ]));
                notes.push(note);
            }
            let skipped = paths.len() - rows.len();
            if picked.send(notes).is_ok() {
                answer.give(Ok(Value::record(vec![
                    Value::list(rows),
                    Value::Number(skipped as f64),
                ])));
            }
        });
    }
}
