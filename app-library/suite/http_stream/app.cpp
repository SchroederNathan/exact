// C++20 gap stub for `http_stream` (LLP 1279 D1, step 5).
#include "exact_types.hpp"

struct App {
    exact::Task<std::string> streamOp(std::string /*op*/) {
        co_return exact::Error::code("E_UNSUPPORTED", "http_stream gap in C++");
    }
};

EXACT_EXPORT(App, streamOp);
