// C++20 gap program for `life` (LLP 1279 step 5).
#include "exact_types.hpp"

struct LifeApp {
    exact::Task<std::string> lifeStatus() {
        co_return std::string("unsupported");
    }
    exact::Task<std::string> probeBgTask() {
        co_return std::string("unsupported");
    }
};

EXACT_EXPORT(LifeApp, lifeStatus, probeBgTask);
