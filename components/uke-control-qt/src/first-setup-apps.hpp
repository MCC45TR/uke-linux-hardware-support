// SPDX-License-Identifier: MIT
#pragma once

#include <array>
#include <cstdint>
#include <vector>

namespace first_setup {
constexpr char appsSocketName[] = "/run/uke-first-apps.sock";
constexpr std::array<const char *, 5> applicationPackages{
    "google-chrome-stable", "solidcraft", "brave-browser", "firefox", "blender"
};
constexpr unsigned applicationMask = (1u << applicationPackages.size()) - 1;

inline bool validApplicationSelection(unsigned selection) {
    return selection != 0 && (selection & ~applicationMask) == 0;
}

inline std::vector<const char *> selectedPackages(unsigned selection) {
    std::vector<const char *> packages;
    if (!validApplicationSelection(selection)) return packages;
    for (unsigned i = 0; i < applicationPackages.size(); ++i)
        if (selection & (1u << i)) packages.push_back(applicationPackages[i]);
    return packages;
}

inline std::vector<const char *> repositoryPackages(unsigned selection) {
    std::vector<const char *> packages;
    if (!validApplicationSelection(selection)) return packages;
    if (selection & 1u) packages.push_back("thirparty-repos");
    if (selection & 4u) packages.push_back("thirparty-repos-brave");
    return packages;
}
}
