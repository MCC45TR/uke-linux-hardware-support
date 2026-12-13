// SPDX-License-Identifier: GPL-2.0-or-later
#include "exposure-delay.h"
#include <cassert>
#include <cstdio>

int main()
{
    using namespace eis;
    std::vector<DelayTrial> turns;
    const DelaySettings cfg{1000000, 61000000, 1000000, 3000000, 0.001, 0.00005};
    for (int i = 0; i < 4; ++i) {
        DelayTrial t{{}, 190000000, 490000000, {}, i == 3};
        for (int n = 0; n < 300; ++n)
            t.samples.push_back({n * 2000000LL, {std::sin(0.011 * n + i), 0.3 * i, 0.01 * n}});
        t.observed = integrate(t.samples, 153000000, 453000000, cfg.maximumGapNs).value();
        turns.push_back(t);
    }
    const auto fit = fitDelay(turns, cfg);
    assert(fit && fit->delayNs == 37000000 && fit->verificationRms < 1e-6);
    auto bad = turns;
    bad[0].samples.erase(bad[0].samples.begin() + 100);
    assert(!fitDelay(bad, cfg));
    bad = turns;
    bad.back().observed = {1,0,0,0};
    assert(!fitDelay(bad, cfg));
    bad = turns;
    bad.pop_back();
    assert(!fitDelay(bad, cfg));
    for (auto &t : turns) {
        t.observed = {1,0,0,0};
        for (auto &sample : t.samples) sample.cameraRadiansPerSecond = {};
    }
    assert(!fitDelay(turns, cfg));
    puts("Recovered synthetic 37 ms delay. Rejected gaps, failed/missing holdout and stationary input.");
}
