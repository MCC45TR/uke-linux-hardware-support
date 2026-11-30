// SPDX-License-Identifier: MIT
// Generate a process-local libcamera test tuning from a fitted EEPROM read.
#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <iomanip>
#include <iostream>
#include <locale>
#include <string_view>

namespace {

constexpr std::size_t checksumOffset = 1869;
constexpr std::size_t validityOffset = 96;
constexpr std::size_t meshOffset = 101;
constexpr std::size_t sensorWidth = 17;
constexpr std::size_t sensorHeight = 13;
constexpr std::size_t outputWidth = 17;
constexpr std::size_t channelCount = 4;
constexpr double gainScale = 64.0;
constexpr double minimumGain = 1.0 / gainScale;
constexpr double maximumGain = 255.0 / gainScale;

using Payload = std::array<std::uint8_t, checksumOffset + 1>;
using Mesh = std::array<unsigned int, sensorWidth * sensorHeight * channelCount>;
using Table = std::array<double, outputWidth * outputWidth>;
using Tuning = std::array<Table, 3>;

bool readPayload(Payload &payload)
{
    std::cin.read(reinterpret_cast<char *>(payload.data()), payload.size());
    if (std::cin.gcount() != static_cast<std::streamsize>(payload.size()) ||
        std::cin.peek() != std::char_traits<char>::eof() || std::cin.bad() ||
        payload[validityOffset] != 1)
        return false;

    unsigned int checksum = 0;
    for (std::size_t i = validityOffset + 1; i < checksumOffset; ++i)
        checksum += payload[i];

    return checksum % 255 + 1 == payload[checksumOffset];
}

bool readMesh(const Payload &payload, Mesh &mesh)
{
    for (std::size_t i = 0; i < mesh.size(); ++i) {
        const std::size_t offset = meshOffset + 2 * i;
        mesh[i] = 256 * payload[offset] + payload[offset + 1];
        if (mesh[i] == 0)
            return false;
    }

    return true;
}

std::array<double, 3> rgb(const Mesh &mesh, std::size_t x, std::size_t y)
{
    const std::size_t cell = (y * sensorWidth + x) * channelCount;
    return {static_cast<double>(mesh[cell]),
            (mesh[cell + 1] + mesh[cell + 2]) / 2.0,
            static_cast<double>(mesh[cell + 3])};
}

bool makeTuning(const Mesh &mesh, Tuning &tuning)
{
    const auto reference = rgb(mesh, sensorWidth / 2, sensorHeight / 2);
    double peakGain = 0.0;
    for (std::size_t y = 0; y < outputWidth; ++y) {
        const double sourceY = y * (sensorHeight - 1.0) / (outputWidth - 1.0);
        const auto firstRow = static_cast<std::size_t>(sourceY);
        const auto nextRow = std::min(firstRow + 1, sensorHeight - 1);
        const double weight = sourceY - firstRow;

        for (std::size_t x = 0; x < outputWidth; ++x) {
            const auto first = rgb(mesh, x, firstRow);
            const auto next = rgb(mesh, x, nextRow);

            for (std::size_t channel = 0; channel < tuning.size(); ++channel) {
                const double sensitivity = first[channel] * (1 - weight) + next[channel] * weight;
                const double gain = reference[channel] / sensitivity;
                peakGain = std::max(peakGain, gain);
                tuning[channel][y * outputWidth + x] = gain;
            }
        }
    }

    // SoftISP uses UQ<2, 6>. A single scale preserves the spatial and
    // channel ratios when a fitted mesh needs more headroom.
    for (auto &channel : tuning) {
        for (double &gain : channel) {
            if (peakGain > maximumGain)
                gain = gain / peakGain * maximumGain;
            if (gain < minimumGain)
                return false;
        }
    }

    return true;
}

void writeTuning(const Tuning &tuning)
{
    constexpr std::array<std::string_view, 3> names{"r", "g", "b"};
    std::cout.imbue(std::locale::classic());
    std::cout << "%YAML 1.1\n---\nversion: 1\nalgorithms:\n"
                 "  - BlackLevel:\n"
                 "  - Awb:\n"
                 "  - Adjust:\n"
                 "  - Agc:\n"
                 "  - Lsc:\n"
                 "      type: table\n"
                 "      sets:\n"
                 "        - ct: 5000\n";
    std::cout << std::fixed << std::setprecision(6);

    for (std::size_t channel = 0; channel < tuning.size(); ++channel) {
        std::cout << "          " << names[channel] << ": [";
        for (std::size_t y = 0; y < outputWidth; ++y) {
            if (y != 0)
                std::cout << ",\n              ";

            for (std::size_t x = 0; x < outputWidth; ++x) {
                const auto index = y * outputWidth + x;
                if (x != 0)
                    std::cout << ", ";

                std::cout << tuning[channel][index];
            }
        }
        std::cout << "]\n";
    }
    std::cout << "...\n";
}

} // namespace

int main()
{
    Payload payload{};
    Mesh mesh{};
    Tuning tuning{};

    if (!readPayload(payload) || !readMesh(payload, mesh) || !makeTuning(mesh, tuning)) {
        std::cerr << "Invalid fitted lens shading input\n";
        return 65;
    }

    writeTuning(tuning);
    std::cout.flush();
    return std::cout ? 0 : 74;
}
