// SPDX-License-Identifier: MIT
#pragma once

#include <array>
#include <cstdint>
#include <vector>

namespace first_setup {
constexpr char appsSocketName[] = "/run/uke-first-apps.sock";
struct Application {
    const char *name;
    const char *package;
};
constexpr std::array<Application, 30> applications{{
    {"Google Chrome", "google-chrome-stable"},
    {"SolidCraft", "solidcraft"},
    {"Brave", "brave-browser"},
    {"Firefox", "firefox"},
    {"Blender", "blender"},
    {"RawTherapee", "rawtherapee"},
    {"Xournal++", "xournalpp"},
    {"Krita", "krita"},
    {"Audacity", "audacity"},
    {"Shotcut", "shotcut"},
    {"Kdenlive", "kdenlive"},
    {"OBS Studio", "obs-studio"},
    {"VLC", "vlc"},
    {"LibreOffice Writer", "libreoffice-writer"},
    {"LibreOffice Calc", "libreoffice-calc"},
    {"LibreOffice Impress", "libreoffice-impress"},
    {"darktable", "darktable"},
    {"digiKam", "digikam"},
    {"Scribus", "scribus"},
    {"Godot", "godot"},
    {"Thunderbird", "thunderbird"},
    {"FileZilla", "filezilla"},
    {"KeePassXC", "keepassxc"},
    {"qBittorrent", "qbittorrent"},
    {"Transmission", "transmission-gtk"},
    {"Remmina", "remmina"},
    {"MuseScore", "musescore"},
    {"Stellarium", "stellarium"},
    {"Marble", "marble"},
    {"PrusaSlicer", "prusa-slicer"},
}};
constexpr std::uint32_t applicationMask = (1u << applications.size()) - 1;
using ApplicationRequest = std::array<char, 4>;

constexpr ApplicationRequest encodeApplicationSelection(std::uint32_t selection) {
    return {static_cast<char>(selection), static_cast<char>(selection >> 8),
            static_cast<char>(selection >> 16), static_cast<char>(selection >> 24)};
}

constexpr std::uint32_t decodeApplicationSelection(const ApplicationRequest &message) {
    std::uint32_t selection = 0;
    for (unsigned i = 0; i < message.size(); ++i)
        selection |= std::uint32_t(static_cast<unsigned char>(message[i])) << (8 * i);
    return selection;
}

inline bool validApplicationSelection(unsigned selection) {
    return selection != 0 && (selection & ~applicationMask) == 0;
}

inline std::vector<const char *> selectedPackages(unsigned selection) {
    std::vector<const char *> packages;
    if (!validApplicationSelection(selection)) return packages;
    for (unsigned i = 0; i < applications.size(); ++i)
        if (selection & (1u << i)) packages.push_back(applications[i].package);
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
