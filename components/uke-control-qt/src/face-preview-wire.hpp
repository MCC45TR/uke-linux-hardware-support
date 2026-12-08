// SPDX-License-Identifier: MIT
#pragma once

#include <array>
#include <cstdint>
#include <cstring>
#include <optional>

#include <QByteArray>
#include <QImage>

namespace uq {

// Native-endian packets from the same machine's authorized Core helper.
struct FacePreviewFrame {
    enum Framing { Searching, Multiple, Closer, Center, Checking, HoldStill, Blink, TurnLeft, TurnRight,
                   LookForward, Finishing, Dark, Unclear, LookStraight };
    QImage image;
    Framing framing;
    int accepted;

    static constexpr qsizetype headerBytes = 5 * sizeof(std::uint32_t);
    static constexpr qsizetype frameBytes = headerBytes + 360 * 270 * 2;

    static std::optional<FacePreviewFrame> read(const char *bytes)
    {
        std::array<std::uint32_t, 5> header;
        std::memcpy(header.data(), bytes, headerBytes);
        const auto [magic, width, height, framing, accepted] = header;
        if (magic != 0x554b4650 || framing > LookStraight || accepted > 4
            || !((width == 360 && height == 270) || (width == 270 && height == 360)))
            return std::nullopt;
        const QImage frame(reinterpret_cast<const uchar *>(bytes + headerBytes), width, height,
                           width * 2, QImage::Format_RGB16);
        return FacePreviewFrame{frame.copy(), static_cast<Framing>(framing), static_cast<int>(accepted)};
    }
};

}
