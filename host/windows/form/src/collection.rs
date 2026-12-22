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
    picked: mpsc::Sender<Picked>,
}

struct Picked {
    notes: Vec<SelectedNote>,
    names: Option<Names>,
    can_create: bool,
}

struct Names {
    entries: Vec<String>,
    read: Box<dyn Fn(&str) -> io::Result<SelectedNote> + Send>,
}

impl Names {
    fn choose(&self, choice: &str) -> io::Result<SelectedNote> {
        let name = choice
            .strip_prefix("name:")
            .and_then(|id| id.parse::<usize>().ok())
            .filter(|i| choice == format!("name:{i}"))
            .and_then(|i| self.entries.get(i))
            .ok_or_else(|| io::Error::other("Choose a name from this folder."))?;
        (self.read)(name)
    }
}

#[cfg(windows)]
pub(super) fn choose(folder: bool) -> Result<Option<crate::files::Document>, String> {
    let paths = if folder {
        exact_windows::choose(
            "Choose a folder to read up to 32 Markdown notes or list names in larger folders",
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
    let Ok(picked) = rx.try_recv() else {
        return Err("The selection is no longer available.".into());
    };
    if folder && picked.notes.is_empty() && choice == "files" {
        return choose(false);
    }
    if let Some(dir) = directory.filter(|_| picked.can_create && choice == "new") {
        return crate::files::new_note(Default::default(), Some(&dir));
    }
    if let Some(names) = picked.names {
        return names
            .choose(&choice)
            .map(|note| Some(crate::files::Document::Selected(note, 0)))
            .map_err(|_| {
                "Cannot open this entry. Choose a local UTF-8 Markdown file up to 16 KiB.".into()
            });
    }
    resolve(picked.notes, &choice)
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
            let mut names = None;
            let count = if folder {
                let Ok(list) = notebook(&paths[0]) else {
                    return answer.give(Err("Could not list the entire local folder.".into()));
                };
                let count = list.entries.len();
                if count <= 32 {
                    notes.extend(
                        list.entries
                            .iter()
                            .filter_map(|name| (list.read)(name).ok()),
                    );
                } else if fits(&list.entries) {
                    names = Some(list);
                }
                count
            } else {
                notes.extend(
                    paths
                        .iter()
                        .filter_map(|path| SelectedNote::read(path).ok()),
                );
                paths.len()
            };
            let row = |i: usize, name: &str, body: &str| {
                Value::record(vec![i.to_string().into(), name.into(), body.into()])
            };
            let rows = if let Some(list) = &names {
                list.entries
                    .iter()
                    .enumerate()
                    .map(|(i, name)| row(i, name, ""))
                    .collect()
            } else {
                notes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, note)| {
                        Some(row(i, note.path().file_name()?.to_str()?, note.text()))
                    })
                    .collect()
            };
            let names_only = count > 32;
            let skipped = if names_only { 0 } else { count - notes.len() };
            let selection = Picked {
                notes,
                names,
                can_create: folder && count < 32,
            };
            if picked.send(selection).is_ok() {
                answer.give(Ok(Value::record(vec![
                    Value::list(rows),
                    Value::Number(skipped as f64),
                    Value::Bool(folder),
                    Value::Bool(names_only),
                ])));
            }
        });
    }
}

fn fits(names: &[String]) -> bool {
    names.len() <= 8192 && names.iter().map(|s| s.len() + 4).sum::<usize>() <= 1 << 20
}

fn notebook(path: &Path) -> io::Result<Names> {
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
    let path = path.to_owned();
    Ok(Names {
        entries: names,
        read: Box::new(move |name| SelectedNote::snapshot(&path.join(name), open(name)?)),
    })
}
