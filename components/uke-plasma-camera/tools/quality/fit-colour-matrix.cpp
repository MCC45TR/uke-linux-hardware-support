// SPDX-License-Identifier: MIT

#include <algorithm>
#include <array>
#include <cmath>
#include <filesystem>
#include <fcntl.h>
#include <unistd.h>
#include <map>
#include <fstream>
#include <iomanip>
#include <iostream>
#include <locale>
#include <numeric>
#include <set>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>

namespace {
using Rgb = std::array<double, 3>;
using Matrix = std::array<Rgb, 3>;

struct Patch {
    bool fit;
    Rgb camera{};
    Rgb reference{};
};

// Current Fedora SoftISP input for both sensors in xiaomi-uke-firmware.
constexpr auto current = Matrix{{{1.105150, -0.088050, -0.017100},
                                 {-0.044850, 1.061950, -0.017100},
                                 {-0.044850, -0.088050, 1.132900}}};
constexpr auto heading = "split patch camera_r camera_g camera_b target_r target_g target_b";

bool signal(double value) {
    // Inputs are unclipped, black-subtracted linear values normalized to white.
    return std::isfinite(value) && value > 0 && value < 1;
}

std::vector<Patch> read_chart(std::istream &input) {
    std::string line;
    if (!std::getline(input, line) || line != heading)
        throw std::runtime_error("Unexpected linear chart header");

    std::vector<Patch> patches;
    std::set<std::string> names;
    while (std::getline(input, line)) {
        if (line.size() > 512 || patches.size() >= 96)
            throw std::runtime_error("Chart exceeds the supported size");
        std::istringstream fields(line);
        fields.imbue(std::locale::classic());
        std::string split, name, rest;
        Patch p{};
        if (!(fields >> split >> name >> p.camera[0] >> p.camera[1] >> p.camera[2]
                >> p.reference[0] >> p.reference[1] >> p.reference[2])
            || (fields >> rest) || (split != "fit" && split != "holdout")
            || !names.insert(name).second
            || !std::ranges::all_of(p.camera, signal) || !std::ranges::all_of(p.reference, signal))
            throw std::runtime_error("Malformed, clipped or duplicate chart patch");
        p.fit = split == "fit";
        patches.push_back(p);
    }
    if (input.bad())
        throw std::runtime_error("Chart read failed");
    const auto fitting = std::ranges::count_if(patches, [](const auto &patch) { return patch.fit; });
    if (fitting < 6 || patches.size() - static_cast<std::size_t>(fitting) < 6)
        throw std::runtime_error("The chart needs at least six fitting and six independent holdout patches");
    std::set<Rgb> targets;
    for (const auto &patch : patches)
        if (patch.fit)
            targets.insert(patch.reference);
    for (const auto &patch : patches)
        if (!patch.fit && targets.contains(patch.reference))
            throw std::runtime_error("A holdout patch repeats a fitting colour");
    return patches;
}

Matrix fit(const std::vector<Patch> &patches) {
    // Each output row sums to one. The fit can correct hue and saturation
    // without changing a neutral provided by the upstream white balance.
    struct Directions {
        double xx = 0, xy = 0, yy = 0;

        double determinant() const { return xx * yy - xy * xy; }
        bool independent() const {
            const auto trace = xx + yy;
            return determinant() > trace * trace * 1e-6;
        }
    } fitting, holdout;
    Rgb xz{}, yz{};
    for (const auto &patch : patches) {
        const auto &[r, g, b] = patch.camera;
        const auto x = r - b;
        const auto y = g - b;
        auto &span = patch.fit ? fitting : holdout;
        span.xx += x * x;
        span.xy += x * y;
        span.yy += y * y;
        if (!patch.fit)
            continue;
        for (unsigned int channel = 0; channel < 3; ++channel) {
            const auto z = patch.reference[channel] - b;
            xz[channel] += x * z;
            yz[channel] += y * z;
        }
    }
    if (!fitting.independent())
        throw std::runtime_error("Fitting patches do not span independent color directions");
    if (!holdout.independent())
        throw std::runtime_error("Holdout patches do not span independent color directions");

    const auto determinant = fitting.determinant();
    const auto &[xx, xy, yy] = fitting;
    Matrix result{};
    for (unsigned int i = 0; i < 3; ++i) {
        auto &[red, green, blue] = result[i];
        red = (xz[i] * yy - yz[i] * xy) / determinant;
        green = (yz[i] * xx - xz[i] * xy) / determinant;
        blue = 1 - red - green;
    }
    return result;
}

struct Score {
    double rms;
    double worst;
    unsigned int clipped;
};

Score assess(const std::vector<Patch> &patches, const Matrix &matrix) {
    double squared = 0, worst = 0;
    unsigned int count = 0, clipped = 0;
    for (const auto &patch : patches) {
        if (patch.fit)
            continue;
        double squared_patch = 0;
        for (unsigned int channel = 0; channel < 3; ++channel) {
            const auto &row = matrix[channel];
            const auto value = std::inner_product(row.begin(), row.end(), patch.camera.begin(), 0.0);
            if (!signal(value))
                ++clipped;
            const auto delta = value - patch.reference[channel];
            squared_patch += delta * delta;
        }
        squared += squared_patch;
        worst = std::max(worst, squared_patch);
        ++count;
    }
    return {std::sqrt(squared / count), std::sqrt(worst), clipped};
}
}

int main(int argc, char **argv) {
    try {
        if (argc < 6 || argc > 19)
            throw std::runtime_error("Usage: fit-colour-matrix SENSOR NEW_DIRECTORY CHART1 CHART2 CHART3 [CHART...]");
        const std::string sensor(argv[1]);
        if (sensor != "ov08d10" && sensor != "ov13b10")
            throw std::runtime_error("Unknown sensor");
        std::map<int, Matrix> matrices;
        std::set<std::set<Rgb>> seen;
        for (int i = 3; i < argc; ++i) {
            if (!std::filesystem::is_regular_file(argv[i]) || std::filesystem::file_size(argv[i]) > 64 * 1024)
                throw std::runtime_error("Chart must be a regular file of at most 64 KiB");
            std::ifstream chart(argv[i]);
            std::string line, tag, model, extra;
            int ct = 0;
            std::getline(chart, line);
            std::istringstream metadata(line);
            if (!(metadata >> tag >> model >> ct) || tag != "uke-linear-v1" || model != sensor ||
                ct <= 0 || ct > 65535 || (metadata >> extra) || matrices.contains(ct))
                throw std::runtime_error("Mismatched sensor or invalid or duplicate colour temperature");
            const auto patches = read_chart(chart);
            std::set<Rgb> samples;
            for (const auto &patch : patches)
                if (!samples.insert(patch.camera).second)
                    throw std::runtime_error("Repeated measurement");
            if (!seen.insert(samples).second)
                throw std::runtime_error("Repeated chart");
            auto matrix = fit(patches);
            // Score the float values consumed by libipa.
            for (auto &row : matrix)
                for (double &value : row) {
                    value = static_cast<float>(value);
                    if (!std::isfinite(value))
                        throw std::runtime_error("Non-finite coefficient");
                }
            for (const auto &p : patches)
                for (const auto &row : matrix)
                    if (!signal(std::inner_product(row.begin(), row.end(), p.camera.begin(), 0.0)))
                        throw std::runtime_error("Matrix clips chart colours");
            const auto baseline = assess(patches, current);
            const auto candidate = assess(patches, matrix);
            std::cerr << sensor << ' ' << ct << " K, holdout RMS " << baseline.rms << " -> "
                      << candidate.rms << ", worst " << baseline.worst << " -> " << candidate.worst
                      << ", clipped channels " << candidate.clipped << '\n';
            if (candidate.clipped || !(candidate.rms < baseline.rms && candidate.worst <= baseline.worst))
                throw std::runtime_error("Candidate failed the held-out comparison with current tuning");
            matrices.emplace(ct, matrix);
        }

        std::ostringstream yaml;
        yaml << "%YAML 1.1\n---\nversion: 1\nalgorithms:\n  - BlackLevel:\n";
        if (sensor == "ov13b10")
            yaml << "      blackLevel: 4096\n";
        yaml << "  - Awb:\n  - Ccm:\n      ccms:\n" << std::setprecision(12);
        for (const auto &[ct, matrix] : matrices) {
            yaml << "        - ct: " << ct << "\n          ccm: [";
            for (int index = 0; index < 9; ++index)
                yaml << (index ? ", " : "") << matrix[index / 3][index % 3];
            yaml << "]\n";
        }
        yaml << "  - Adjust:\n  - Agc:\n...\n";
        const auto text = yaml.str();
        const auto dir = std::filesystem::path(argv[2]);
        if (!std::filesystem::create_directory(dir))
            throw std::runtime_error("Output directory already exists");
        const auto path = dir / (sensor + ".yaml");
        const int fd = open(path.c_str(), O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
        if (fd < 0)
            throw std::runtime_error("Cannot create output");
        const auto size = write(fd, text.data(), text.size());
        if (close(fd) != 0 || size != static_cast<ssize_t>(text.size())) {
            std::filesystem::remove(path);
            throw std::runtime_error("Failed to write profile");
        }
        return 0;
    } catch (const std::exception &failure) {
        std::cerr << failure.what() << '\n';
        return 1;
    }
}
