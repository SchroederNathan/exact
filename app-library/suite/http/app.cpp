// C++20 suite program for `http` (LLP 1279 D2, D6).
#include "exact_types.hpp"

struct HttpApp {
    exact::Task<std::string> loadProfile() {
        auto reply = co_await exact::http::get("https://api.example.test/profile").send();
        co_return std::string(reply.text());
    }

    exact::Task<std::string> saveItem(std::string kind) {
        if (kind == "denied") {
            auto reply = co_await exact::http::get("https://denied.example.test/nope").send();
            co_return std::string(reply.text());
        }
        auto reply = co_await exact::http::post("https://api.example.test/items")
            .header("X-Client", "suite")
            .json(std::string_view("tea"))
            .send();
        auto tag = reply.header("x-tag").value_or("");
        co_return std::to_string(reply.status) + ":" + std::string(tag) + ":" + std::string(reply.text());
    }
};

EXACT_EXPORT(HttpApp, loadProfile, saveItem);
