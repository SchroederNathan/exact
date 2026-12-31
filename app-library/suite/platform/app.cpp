// C++20 gap program for `platform` (LLP 1279 step 5c).
#include "exact_types.hpp"

struct PlatformApp {
    exact::Task<std::string> probePlatform() {
        co_return std::string("unsupported");
    }
};

EXACT_EXPORT(PlatformApp, probePlatform);
