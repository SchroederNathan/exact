// C++20 gap stub for `tcp_udp` (LLP 1279 D1, step 5).
#include "exact_types.hpp"

struct App {
    exact::Task<std::string> netOp(std::string /*op*/) {
        co_return exact::Error::code("E_UNSUPPORTED", "tcp_udp gap in C++");
    }
};

EXACT_EXPORT(App, netOp);
