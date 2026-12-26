// SPDX-License-Identifier: MIT
#pragma once

#include "protocol.hpp"

#include <array>
#include <filesystem>

namespace uke::face {

using Embedding = std::array<float, 128>;
using Template = std::array<Embedding, 3>;

bool matching(const Embedding &left, const Embedding &right);
bool valid(const Template &value);
Result observe(const std::filesystem::path &models, Template &samples, const Template *stored, int connection,
               Operation operation, bool requireMotion, bool allowFill = false);
void benchmark(const std::filesystem::path &models);
void checkModels(const std::filesystem::path &models);

}
