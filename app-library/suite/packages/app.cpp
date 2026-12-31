// C++20 gap program for `packages` (LLP 1279 step 5c).
#include "exact_types.hpp"

struct PackagesApp {
    exact::Task<std::string> probePackages() {
        co_return std::string("unsupported");
    }
    exact::Task<std::string> probeRefusal() {
        co_return std::string("unsupported");
    }
};

EXACT_EXPORT(PackagesApp, probePackages, probeRefusal);
