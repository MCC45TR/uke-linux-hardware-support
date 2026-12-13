// SPDX-License-Identifier: MIT
#include "policy.hpp"

#include <cassert>
#include <limits>

using uke::refresh::Mode;
using uke::refresh::choose;

int main()
{
    const std::vector<Mode> modes{{"s", 2400, 1602, 48}, {"1", 3200, 2136, 144},
                                 {"2", 3200, 2136, 120}, {"3", 3200, 2136, 60},
                                 {"4", 3200, 2136, 50}, {"5", 3200, 2136, 48.003},
                                 {"6", 3200, 2136, 30}, {"7", 3200, 2136, 90}};
    const auto &normal = modes[1];
    assert(choose(modes, normal, 24000.0 / 1001, false)->id == "5");
    assert(choose(modes, normal, 25, false)->id == "4");
    assert(choose(modes, normal, 30, false)->id == "3");
    assert(choose(modes, normal, 60, false)->id == "3");
    assert(choose(modes, normal, 90, false)->id == "7");
    assert(choose(modes, normal, 120, false)->id == "2");
    assert(choose(modes, normal, 144, false)->id == "1");
    assert(choose(modes, normal, {}, true)->id == "3");
    assert(!choose(modes, normal, {}, false));
    assert(!choose(modes, modes[4], {}, true));
    assert(!choose(modes, modes[3], 90, false));
    assert(!choose(modes, normal, std::numeric_limits<double>::quiet_NaN(), true));
    assert(!choose(modes, normal, 0, false));
}
