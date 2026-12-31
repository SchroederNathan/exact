#include "exact_app.hpp"
#include "exact_types.hpp"

struct App {
    std::optional<exact::Table<Item>> held;

    exact::Task<exact::Table<Item>> makeItems(double count, std::string tag) {
        size_t n = static_cast<size_t>(count);
        exact::TableBuilder<Item> b(n);
        for (size_t i = 0; i < n; i++) {
            if (!b.push(Item{ static_cast<double>(i), (i % 2u) == 0u, tag + "-" + std::to_string(i) })) {
                co_await exact::Error::code("E_TABLE", "failed to push item");
            }
        }
        co_return co_await b.finish();
    }

    exact::Task<std::string> rememberItems(exact::Table<Item> items) {
        size_t len = items.size();
        held = std::move(items);
        co_return std::string("kept:") + std::to_string(len);
    }

    exact::Task<std::string> readKept(double) {
        if (!held) co_return std::string("empty");
        auto rows = held->rows();
        if (rows.empty()) co_return std::string("empty");
        double sum = 0.0;
        for (auto row : rows) sum += row.id();
        co_return std::to_string(rows.size()) + ":" + std::to_string(static_cast<int64_t>(sum))
            + ":" + std::string(rows[0].label()) + ":" + std::string(rows[rows.size() - 1u].label());
    }
};

EXACT_EXPORT(App, makeItems, rememberItems, readKept);
