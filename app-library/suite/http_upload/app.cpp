// C++20 gap stub for `http_upload` (LLP 1279 D1, step 5).
#include "exact_types.hpp"

struct App {
    exact::Task<std::string> uploadOp(std::string /*op*/) {
        co_return exact::Error::code("E_UNSUPPORTED", "http_upload gap in C++");
    }
};

EXACT_EXPORT(App, uploadOp);
