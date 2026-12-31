#include "exact_app.hpp"
#include "exact_types.hpp"

struct App {
    exact::Task<exact::Table<Chunk>> makeLarge(double count) {
        constexpr size_t ONE_MIB = 1024u * 1024u;
        size_t n = static_cast<size_t>(count);
        exact::TableBuilder<Chunk> b(n);
        for (size_t i = 0; i < n; i++) {
            char ch = static_cast<char>('A' + (i % 26u));
            if (!b.push(Chunk{ static_cast<double>(i), std::string(ONE_MIB, ch) })) {
                co_await exact::Error::code("E_TABLE", "failed to push chunk");
            }
        }
        co_return co_await b.finish();
    }

    exact::Task<std::string> measureLarge(exact::Table<Chunk> chunks) {
        auto rows = chunks.rows();
        int64_t id_sum = 0;
        uint64_t bytes = 0;
        for (size_t i = 0; i < rows.size(); i++) {
            auto row = rows[i];
            id_sum += static_cast<int64_t>(row.id());
            auto body = row.body();
            bytes += static_cast<uint64_t>(body.size());
            char want = static_cast<char>('A' + (i % 26u));
            if (body.empty() || body[0] != want || body[body.size() - 1u] != want) {
                co_return std::string("bad");
            }
        }
        co_return std::to_string(id_sum) + ":" + std::to_string(bytes) + ":ok";
    }
};

EXACT_EXPORT(App, makeLarge, measureLarge);
