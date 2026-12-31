// C++20 suite program for `concurrent` (LLP 1279 D2, D6).
#include "exact_types.hpp"

static exact::Task<std::string> fetch_fan(std::string url) {
    auto reply = co_await exact::http::get(url).send();
    co_return std::string(reply.text());
}

static exact::Task<void> run_bg(std::string *bg) {
    auto res = co_await exact::http::post("https://api.example.test/bg")
        .json(std::string_view("audit"))
        .try_send();
    if (res) {
        *bg = std::string(res.value().text());
    }
}

struct ConcurrentApp {
    std::string bg;

    exact::Task<std::string> fastCall(double n) {
        co_return "fast:" + std::to_string(static_cast<int64_t>(n));
    }

    exact::Task<std::string> slowCall(std::string kind) {
        if (kind == "bad") {
            co_return exact::Error::code("E_REFUSED", "bad call");
        }
        auto reply = co_await exact::http::get("https://api.example.test/slow").send();
        co_return std::string(reply.text());
    }

    exact::Task<std::string> fanOut(double count) {
        size_t total = count > 0.0 ? static_cast<size_t>(count) : 0u;
        std::vector<exact::Task<std::string>> tasks;
        tasks.reserve(total);
        for (size_t i = 0; i < total; i++) {
            size_t group = i < 17u ? 0u : (i < 34u ? 1u : 2u);
            std::string url = "https://api.example.test/fan/"
                + std::to_string(group) + "/" + std::to_string(i);
            tasks.push_back(fetch_fan(std::move(url)));
        }
        auto bodies = co_await exact::join_all(std::move(tasks));
        if (bodies.size() < 35u) {
            co_return std::to_string(bodies.size());
        }
        const auto &a = bodies[0], &b = bodies[17], &c = bodies[34];
        bool ok = true;
        for (size_t i = 0; i < 17u; i++) if (bodies[i] != a) ok = false;
        for (size_t i = 17u; i < 34u; i++) if (bodies[i] != b) ok = false;
        for (size_t i = 34u; i < bodies.size(); i++) if (bodies[i] != c) ok = false;
        if (!ok) co_return std::string("mismatch");
        co_return std::to_string(total) + ":" + a + ":" + b + ":" + c;
    }

    exact::Task<std::string> startBg() {
        exact::spawn(run_bg(&bg));
        co_return std::string("started");
    }

    exact::Task<std::string> bgState(double) {
        co_return bg.empty() ? std::string("idle") : bg;
    }
};

EXACT_EXPORT(ConcurrentApp, fastCall, slowCall, fanOut, startBg, bgState);
