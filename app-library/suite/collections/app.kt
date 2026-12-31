import exact.app.*
import exact.types.*

class CollectionsApp {
    fun normalize(draft: String): String {
        val clean = draft.trim()
        if (clean == "bad") throw ExactError.code("E_REFUSED", "bad note")
        return "note:$clean"
    }

    fun summarize(chosen: String): String =
        if (chosen.isEmpty()) "none" else "picked:$chosen"

    fun tagNote(note: Note): Note =
        Note(id = note.id, title = "${note.title}-ok")
}

val exactApp = exactExport(::CollectionsApp, "normalize", "summarize", "tagNote")
