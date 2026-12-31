use exact_app::Error;
use exact_types::Note;

#[derive(Default)]
struct CollectionsApp;

exact_app::export!(CollectionsApp: normalize, summarize, tagNote);

impl CollectionsApp {
    async fn normalize(&self, draft: String) -> Result<String, Error> {
        let clean = draft.trim();
        if clean == "bad" {
            return Err(Error::code("E_REFUSED", "bad note"));
        }
        Ok(format!("note:{clean}"))
    }

    async fn summarize(&self, chosen: String) -> Result<String, Error> {
        if chosen.is_empty() {
            Ok("none".into())
        } else {
            Ok(format!("picked:{chosen}"))
        }
    }

    async fn tag_note(&self, note: Note) -> Result<Note, Error> {
        Ok(Note {
            id: note.id,
            title: format!("{}-ok", note.title),
        })
    }
}
