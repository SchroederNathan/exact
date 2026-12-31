// C++20 gap program for `timers` (LLP 1279 step 5).
#include "exact_types.hpp"

struct TimersApp {
    exact::Task<std::string> waitFor(double) {
        co_return std::string("unsupported");
    }
    exact::Task<std::string> raceTimeout() {
        co_return std::string("unsupported");
    }
    exact::Task<std::string> checkClock() {
        co_return std::string("unsupported");
    }
};

EXACT_EXPORT(TimersApp, waitFor, raceTimeout, checkClock);
