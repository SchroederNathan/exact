// C++20 suite program for `collections` (LLP 1279 D2, D6).
#include "exact_types.hpp"

struct CollectionsApp {
    exact::Task<std::string> normalize(std::string draft) {
        std::string clean = exact::detail::trim_copy(draft);
        if (clean == "bad") {
            co_return exact::Error::code("E_REFUSED", "bad note");
        }
        co_return "note:" + clean;
    }

    exact::Task<std::string> summarize(std::string chosen) {
        if (chosen.empty()) {
            co_return std::string("none");
        }
        co_return "picked:" + chosen;
    }

    exact::Task<Note> tagNote(Note note) {
        co_return Note{ note.id, note.title + "-ok" };
    }
};

EXACT_EXPORT(CollectionsApp, normalize, summarize, tagNote);
