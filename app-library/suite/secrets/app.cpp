// C++20 gap program for `secrets` (LLP 1279 step 5).
#include "exact_types.hpp"

struct SecretsApp {
    exact::Task<std::string> secretOp(std::string) {
        co_return std::string("unsupported");
    }
};

EXACT_EXPORT(SecretsApp, secretOp);
