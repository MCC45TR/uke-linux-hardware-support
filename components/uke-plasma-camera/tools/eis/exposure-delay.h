// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once

#include "motion.h"
#include <algorithm>
#include <cmath>
#include <vector>

namespace eis
{
struct DelayTrial {
    std::vector<GyroSample> samples;
    std::int64_t firstCompletionNs, lastCompletionNs;
    Rotation observed;
    bool verification;
};

struct DelaySettings {
    std::int64_t lowerNs, upperNs, stepNs, maximumGapNs;
    double maximumError, minimumSeparation;
};

struct DelayFit {
    std::int64_t delayNs;
    double trainingRms, verificationRms;
};

// Fit the effective exposure instant relative to DMA completion. Search every
// trial over the same interval. Never choose a delay using the holdout set.
inline std::optional<DelayFit> fitDelay(std::span<const DelayTrial> trials, DelaySettings cfg)
{
    if (cfg.lowerNs <= 0 || cfg.lowerNs >= cfg.upperNs || cfg.upperNs > INT32_MAX ||
        cfg.stepNs <= 0 || cfg.maximumGapNs <= 0 || (cfg.upperNs - cfg.lowerNs) % cfg.stepNs ||
        (cfg.upperNs - cfg.lowerNs) / cfg.stepNs > 4096 || !std::isfinite(cfg.maximumError) ||
        !std::isfinite(cfg.minimumSeparation) || cfg.maximumError <= 0 || cfg.minimumSeparation <= 0) return {};
    const auto error = [&cfg](const DelayTrial &trial, std::int64_t delay) -> std::optional<double> {
        if (trial.firstCompletionNs <= cfg.upperNs || trial.lastCompletionNs <= trial.firstCompletionNs) return {};
        const auto q = integrate(trial.samples, trial.firstCompletionNs - delay,
                                 trial.lastCompletionNs - delay, cfg.maximumGapNs);
        const auto r = trial.observed;
        const double norm = std::hypot(r.w, std::hypot(r.x, r.y, r.z));
        if (!q || !std::isfinite(norm) || std::abs(norm - 1) > 1e-6) return {};
        const double dot = q->w * r.w + q->x * r.x + q->y * r.y + q->z * r.z;
        return 2 * std::acos(std::min(1.0, std::abs(dot)));
    };
    std::vector<double> scores;
    for (auto d = cfg.lowerNs; d <= cfg.upperNs; d += cfg.stepNs) {
        unsigned int count = 0;
        double sum = 0;
        for (const auto &trial : trials) {
            if (trial.verification) continue;
            const auto e = error(trial, d);
            if (!e) return {};
            sum += *e * *e;
            ++count;
        }
        if (count < 3) return {};
        scores.push_back(std::sqrt(sum / count));
    }
    const auto best = std::min_element(scores.begin(), scores.end());
    if (best == scores.begin() || best + 1 == scores.end()) return {};
    for (auto it = scores.begin(); it != scores.end(); ++it)
        if (it != best && *it - *best < cfg.minimumSeparation) return {};
    const auto delay = cfg.lowerNs + (best - scores.begin()) * cfg.stepNs;
    double sum = 0;
    unsigned int count = 0;
    for (const auto &trial : trials) {
        const auto e = error(trial, delay);
        if (!e || *e > cfg.maximumError) return {};
        if (trial.verification) {
            sum += *e * *e;
            ++count;
        }
    }
    if (!count) return {};
    return DelayFit{delay, *best, std::sqrt(sum / count)};
}
}
