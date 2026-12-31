// C++20 suite program for `resource` (LLP 1279 D2, D6).
#include "exact_types.hpp"

struct ResourceApp {
    exact::Task<std::string> greet(std::string key) {
        if (key == "bad") {
            co_return exact::Error::code("E_REFUSED", "bad key");
        }
        co_return "hello:" + key;
    }
};

EXACT_EXPORT(ResourceApp, greet);
