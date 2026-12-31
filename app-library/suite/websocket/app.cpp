// C++20 gap stub for `websocket` (LLP 1279 D1, step 5).
#include "exact_types.hpp"

struct App {
    exact::Task<std::string> wsOp(std::string /*op*/) {
        co_return exact::Error::code("E_UNSUPPORTED", "websocket gap in C++");
    }
};

EXACT_EXPORT(App, wsOp);
