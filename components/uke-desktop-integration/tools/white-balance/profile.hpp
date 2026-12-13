// SPDX-License-Identifier: MIT
#pragma once
#include <QByteArray>
#include <QString>
#include <array>

namespace white_balance {

using Rgb = std::array<int, 3>;
inline constexpr int minimum = 128;
inline constexpr int maximum = 255;
inline constexpr Rgb neutral{maximum, maximum, maximum};

Rgb preview(int gray, Rgb white);
QByteArray iccProfile(Rgb white, const QByteArray &base = {});
QByteArray ambientProfile(const QByteArray &base, double shift);
bool writePrivate(const QString &path, const QByteArray &data, QString *error);
bool save(const QString &path, Rgb white, QString *error, const QByteArray &base = {});
bool selfTest();

}
