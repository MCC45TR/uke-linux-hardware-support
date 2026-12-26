// SPDX-License-Identifier: MIT
#include "../src/saver-refresh.hpp"
#include <cassert>

int main() {
    auto mode = [](QString id, double hz, int w = 3200) {
        return QJsonObject{{"id", id}, {"refreshRate", hz},
                           {"size", QJsonObject{{"width", w}, {"height", 2136}}}};
    };
    auto panel = [](QJsonArray modes, QString id) {
        return QJsonObject{{"name", "DSI-1"}, {"type", 7}, {"currentModeId", id},
                           {"enabled", true}, {"connected", true}, {"modes", modes}};
    };
    auto read = [](QJsonArray outputs) {
        return uq::SaverRefresh::read({{"outputs", outputs}});
    };
    const auto low = mode("4", 59.999);
    for (int hz : {90, 120, 144}) {
        const auto normal = mode("1", hz);
        const QJsonArray modes{normal, mode("2", 60., 1600), mode("3", 50.), low};
        const auto s = read({panel(modes, "1")});
        assert(s.target(false, {}).isEmpty());
        assert(s.target(true, {}) == low);
        const QJsonObject journal{{"output", "DSI-1"}, {"original", normal}, {"applied", low}};
        const auto saved = read({panel(modes, "4")});
        assert(saved.target(true, journal).isEmpty());
        assert(saved.target(true, {}).isEmpty());
        assert(saved.target(false, journal) == normal);
        const auto manual = read({panel(modes, "3")});
        assert(manual.target(false, journal).isEmpty());
        assert(manual.target(true, {}).isEmpty());
        assert(read({panel({low}, "4")}).target(false, journal).isEmpty());
        assert(read({panel({normal}, "1")}).target(true, {}).isEmpty());
        auto external = panel(modes, "1");
        external["name"] = "DP-1";
        assert(read({external}).target(true, {}).isEmpty());
        assert(read({external, panel(modes, "1")}).target(true, {}) == low);
        assert(read({panel(modes, "1"), panel(modes, "1")}).target(true, {}).isEmpty());
        assert(read({panel({normal, mode("x", 60)}, "1")}).target(true, {}).isEmpty());
    }
}
