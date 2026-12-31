// C++20 suite program for `action` (LLP 1279 D2, D6).
#include "exact_types.hpp"

struct ActionApp {
    exact::Task<std::string> saveItem(std::string item) {
        if (item == "bad") {
            co_return exact::Error::code("E_REFUSED", "bad item");
        }
        co_return "saved:" + item;
    }
};

EXACT_EXPORT(ActionApp, saveItem);
