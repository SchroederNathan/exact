use exact_plan::Value;
use exact_windows::{Answer, Calls, Sources};
use exact_windows_form::SelectedNote;
use std::{
    io,
    path::{Path, PathBuf},
    sync::mpsc,
};

#[cfg(test)]
#[path = "../tests/desktop/collection.rs"]
mod tests;

struct Selection {
    paths: Vec<PathBuf>,
    folder: bool,
    picked: mpsc::Sender<Vec<SelectedNote>>,
}

#[cfg(windows)]
pub(super) fn choose(folder: bool) -> Result<Option<crate::files::Document>, String> {
    let paths = if folder {
        exact_windows::choose(
            "Choose a local folder to read up to 32 Markdown notes",
            None,
        )
    } else {
        exact_windows::choose(
            "Find in up to 32 notes in one folder",
            Some(("Markdown", "*.md")),
        )
    }
    .map_err(|e| e.to_string())?;
    if paths.is_empty() {
        return Ok(None);
    }
    let plan = exact_plan::Plan::decode(include_bytes!(concat!(env!("OUT_DIR"), "/search.plan")))
        .map_err(|e| format!("Cannot load Notes search: {e:?}"))?;
    let (tx, rx) = mpsc::channel();
    let directory = folder.then(|| paths[0].clone());
    let files = Selection {
        paths,
        folder,
        picked: tx,
    };
    let Some(choice) = exact_windows::run_picker(plan, files, "accepted")? else {
        return Ok(None);
    };
    let Ok(notes) = rx.try_recv() else {
        return Err("The selection is no longer available.".into());
    };
    if folder && notes.is_empty() && choice == "files" {
        return choose(false);
    }
    if let Some(dir) = directory.filter(|_| choice == "new") {
        return crate::files::new_note(Default::default(), Some(&dir));
    }
    resolve(notes, &choice)
        .map(|(note, caret)| Some(crate::files::Document::Selected(note, caret)))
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
    const PICKER_SHORTCUT: Option<&'static (char, &'static str)> = Some(&('n', "new"));
}

impl Calls for Selection {
    fn call(&mut self, name: &str, args: &[Value], answer: Answer) {
        let paths = std::mem::take(&mut self.paths);
        let folder = self.folder;
        if name != "selectedNotes"
            || !args.is_empty()
            || paths.is_empty()
            || (folder && paths.len() != 1)
            || paths.len() > 32
            || paths.iter().any(|p| p.parent() != paths[0].parent())
        {
            return answer.give(Err("Choose up to 32 notes from one folder.".into()));
        }
        let picked = self.picked.clone();
        // Dropping the answer also wakes the window if the thread cannot start.
        let _ = std::thread::Builder::new().spawn(move || {
            let mut notes = Vec::new();
            let mut rows = Vec::new();
            let mut add = |note: SelectedNote| {
                let Some(name) = note.path().file_name().and_then(|s| s.to_str()) else {
                    return;
                };
                rows.push(Value::record(vec![
                    notes.len().to_string().into(),
                    name.into(),
                    note.text().into(),
                ]));
                notes.push(note);
            };
            let count = if folder {
                let Ok(count) = notebook(&paths[0], add) else {
                    return answer.give(Err("Could not list the entire local folder.".into()));
                };
                count
            } else {
                for path in &paths {
                    if let Ok(note) = SelectedNote::read(path) {
                        add(note);
                    }
                }
                paths.len()
            };
            let too_many = count > 32;
            let skipped = if too_many { 0 } else { count - notes.len() };
            if picked.send(notes).is_ok() {
                answer.give(Ok(Value::record(vec![
                    Value::list(rows),
                    Value::Number(skipped as f64),
                    Value::Bool(folder),
                    Value::Bool(too_many),
                ])));
            }
        });
    }
}

fn notebook(path: &Path, mut add: impl FnMut(SelectedNote)) -> io::Result<usize> {
    #[cfg(windows)]
    let (mut names, open) = {
        use exact_fs::documents::{local_names, open_local_child, open_local_directory};
        let root = open_local_directory(path)?;
        (local_names(&root)?, move |name: &str| {
            open_local_child(&root, name)
        })
    };
    #[cfg(not(windows))]
    let (mut names, open) = tests::folder_files(path)?;

    names.retain(|n| {
        Path::new(n)
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("md"))
    });
    if names.len() <= 32 {
        for name in &names {
            if let Ok(note) =
                open(name).and_then(|file| SelectedNote::snapshot(&path.join(name), file))
            {
                add(note);
            }
        }
    }
    Ok(names.len())
}
