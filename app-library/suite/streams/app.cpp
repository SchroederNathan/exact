// C++20 gap program for `streams` (LLP 1279 step 5c).
#include "exact_types.hpp"

struct StreamsApp {
    exact::Task<Price> prices() {
        co_return Price{ 0.0, "unsupported" };
    }
    exact::Task<double> countTo(std::string) {
        co_return 0.0;
    }
    exact::Task<double> silent() {
        co_return 0.0;
    }
    exact::Task<double> ticks() {
        co_return 0.0;
    }
    exact::Task<exact::Table<Row>> tableStream() {
        exact::TableBuilder<Row> b(0);
        co_return co_await b.finish();
    }
    exact::Task<std::string> bytesStream() {
        co_return std::string("unsupported");
    }
};

EXACT_EXPORT(StreamsApp, prices, ticks, tableStream, bytesStream, countTo, silent);
