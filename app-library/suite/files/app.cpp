// C++20 gap program for `files` (LLP 1279 step 5).
#include "exact_types.hpp"

struct FilesApp {
    exact::Task<std::string> fileOp(std::string) {
        co_return std::string("unsupported");
    }
};

EXACT_EXPORT(FilesApp, fileOp);
