// C++20 gap program for `refresh` (LLP 1279 step 5c).
#include "exact_types.hpp"

struct RefreshApp {
    int n = 1;
    exact::Task<std::string> readCounter() {
        co_return "count:" + std::to_string(n);
    }
    exact::Task<std::string> bumpOne() {
        n += 1;
        co_return "bumped:" + std::to_string(n);
    }
    exact::Task<std::string> bumpAll() {
        n += 1;
        co_return "bumped-all:" + std::to_string(n);
    }
};

EXACT_EXPORT(RefreshApp, readCounter, bumpOne, bumpAll);
