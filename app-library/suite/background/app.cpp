// C++20 gap program for `background` (LLP 1279 step 5).
#include "exact_types.hpp"

struct BgApp {
    exact::Task<std::string> scheduleWork() {
        co_return std::string("unsupported");
    }
    exact::Task<std::string> readWork() {
        co_return std::string("unsupported");
    }
    exact::Task<std::string> cancelWork() {
        co_return std::string("unsupported");
    }
    exact::Task<std::string> bgTick() {
        co_return std::string("unsupported");
    }
};

EXACT_EXPORT(BgApp, scheduleWork, readWork, cancelWork, bgTick);
