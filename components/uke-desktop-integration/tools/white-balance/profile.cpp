// SPDX-License-Identifier: MIT
#include "profile.hpp"

#include <QFile>
#include <QSaveFile>
#include <QTemporaryDir>
#include <lcms2.h>

#include <algorithm>
#include <cmath>
#include <memory>

namespace white_balance {
namespace {

constexpr int entries = 256;

double toLinear(double srgb)
{
    return srgb <= 0.04045 ? srgb / 12.92 : std::pow((srgb + 0.055) / 1.055, 2.4);
}

double toSrgb(double linear)
{
    return linear <= 0.0031308 ? 12.92 * linear : 1.055 * std::pow(linear, 1.0 / 2.4) - 0.055;
}

double corrected(double input, int white)
{
    return toSrgb(toLinear(input) * toLinear(white / 255.0));
}

using Profile = std::unique_ptr<void, decltype(&cmsCloseProfile)>;
using Curve = std::unique_ptr<cmsToneCurve, decltype(&cmsFreeToneCurve)>;
using Description = std::unique_ptr<cmsMLU, decltype(&cmsMLUfree)>;

QByteArray serialize(cmsHPROFILE profile)
{
    cmsUInt32Number size = 0;
    if (!cmsSaveProfileToMem(profile, nullptr, &size) || !size)
        return {};
    QByteArray data(size, Qt::Uninitialized);
    if (!cmsSaveProfileToMem(profile, data.data(), &size))
        return {};
    data.resize(size);
    return data;
}

}

Rgb preview(int gray, Rgb white)
{
    for (auto &channel : white)
        channel = std::lround(255.0 * corrected(gray / 255.0, channel));
    return white;
}

QByteArray iccProfile(Rgb white, const QByteArray &base)
{
    if (!std::all_of(white.begin(), white.end(), [](int level) {
            return level >= minimum && level <= maximum;
        }))
        return {};

    Profile profile(base.isEmpty() ? cmsCreate_sRGBProfile() : cmsOpenProfileFromMem(base.constData(), base.size()),
                    cmsCloseProfile);
    Description description(cmsMLUalloc(nullptr, 1), cmsMLUfree);
    if (!profile || !description || cmsGetDeviceClass(profile.get()) != cmsSigDisplayClass ||
        cmsGetColorSpace(profile.get()) != cmsSigRgbData || cmsIsTag(profile.get(), cmsSigVcgtTag) ||
        !cmsMLUsetASCII(description.get(), "en", "US", "Uke O82 visual white balance") ||
        !cmsWriteTag(profile.get(), cmsSigProfileDescriptionTag, description.get()))
        return {};

    cmsSetProfileVersion(profile.get(), 2.4);
    std::array<Curve, 3> curves{Curve(nullptr, cmsFreeToneCurve), Curve(nullptr, cmsFreeToneCurve),
                              Curve(nullptr, cmsFreeToneCurve)};
    std::array<cmsToneCurve *, 3> vcgt{};
    for (std::size_t channel = 0; channel < curves.size(); ++channel) {
        std::array<cmsUInt16Number, entries> samples{};
        for (int gray = 0; gray < entries; ++gray)
            samples[gray] = std::lround(65535.0 * corrected(gray / 255.0, white[channel]));
        curves[channel].reset(cmsBuildTabulatedToneCurve16(nullptr, samples.size(), samples.data()));
        if (!curves[channel])
            return {};
        vcgt[channel] = curves[channel].get();
    }
    if (!cmsWriteTag(profile.get(), cmsSigVcgtTag, vcgt.data()))
        return {};

    return serialize(profile.get());
}

QByteArray ambientProfile(const QByteArray &base, double shift)
{
    if (base.isEmpty() || !std::isfinite(shift) || std::abs(shift) > 1.0)
        return {};

    Profile profile(cmsOpenProfileFromMem(base.constData(), base.size()), cmsCloseProfile);
    if (!profile || cmsGetDeviceClass(profile.get()) != cmsSigDisplayClass ||
        cmsGetColorSpace(profile.get()) != cmsSigRgbData)
        return {};
    const auto source = static_cast<cmsToneCurve **>(cmsReadTag(profile.get(), cmsSigVcgtTag));
    if (!source || !std::all_of(source, source + 3, [](const auto *curve) {
            return curve && cmsIsToneCurveMonotonic(curve) && !cmsIsToneCurveDescending(curve) &&
                   cmsEvalToneCurve16(curve, 0) == 0 && cmsEvalToneCurve16(curve, 65535) > 0;
        }))
        return {};
    if (shift == 0.0)
        return base;

    // Apply the ambient gain after the original calibration. Keep one VCGT.
    constexpr double maximumAttenuation = 0.18;
    const std::array gains{1.0 - maximumAttenuation * std::max(shift, 0.0),
                           1.0, 1.0 - maximumAttenuation * std::max(-shift, 0.0)};
    std::array<Curve, 3> curves{Curve(nullptr, cmsFreeToneCurve), Curve(nullptr, cmsFreeToneCurve),
                              Curve(nullptr, cmsFreeToneCurve)};
    std::array<cmsToneCurve *, 3> vcgt{};
    for (std::size_t channel = 0; channel < curves.size(); ++channel) {
        std::array<cmsUInt16Number, entries> samples{};
        for (int gray = 0; gray < entries; ++gray) {
            const double input = cmsEvalToneCurve16(source[channel], gray * 257) / 65535.0;
            samples[gray] = std::lround(65535.0 * toSrgb(toLinear(input) * gains[channel]));
        }
        curves[channel].reset(cmsBuildTabulatedToneCurve16(nullptr, samples.size(), samples.data()));
        if (!curves[channel])
            return {};
        vcgt[channel] = curves[channel].get();
    }
    return cmsWriteTag(profile.get(), cmsSigVcgtTag, vcgt.data()) ? serialize(profile.get()) : QByteArray{};
}

bool writePrivate(const QString &path, const QByteArray &data, QString *error)
{
    if (data.isEmpty()) {
        *error = QStringLiteral("ICC");
        return false;
    }
    QSaveFile file(path);
    file.setDirectWriteFallback(false);
    if (!file.open(QIODevice::WriteOnly) ||
        !file.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner) ||
        file.write(data) != data.size() || !file.commit()) {
        *error = file.errorString();
        return false;
    }
    return true;
}

bool save(const QString &path, Rgb white, QString *error, const QByteArray &base)
{
    return writePrivate(path, iccProfile(white, base), error);
}

bool selfTest()
{
    if (!iccProfile({127, 255, 255}).isEmpty() || !iccProfile({256, 255, 255}).isEmpty())
        return false;

    for (const auto white : {neutral, Rgb{238, 249, 255}, Rgb{255, 153, 128}, Rgb{128, 128, 128}}) {
        const auto bytes = iccProfile(white);
        if (bytes.isEmpty() || preview(255, white) != white)
            return false;

        Profile profile(cmsOpenProfileFromMem(bytes.constData(), bytes.size()), cmsCloseProfile);
        if (!profile || cmsGetDeviceClass(profile.get()) != cmsSigDisplayClass ||
            cmsGetColorSpace(profile.get()) != cmsSigRgbData ||
            !cmsIsTag(profile.get(), cmsSigRedTRCTag) || cmsIsTag(profile.get(), cmsSigBToA1Tag))
            return false;

        const auto curves = static_cast<cmsToneCurve **>(cmsReadTag(profile.get(), cmsSigVcgtTag));
        if (!curves)
            return false;
        for (std::size_t channel = 0; channel < white.size(); ++channel) {
            if (!curves[channel] || !cmsIsToneCurveMonotonic(curves[channel]) ||
                cmsEvalToneCurve16(curves[channel], 0) != 0 ||
                std::abs(int(cmsEvalToneCurve16(curves[channel], 65535)) - white[channel] * 257) > 1)
                return false;
            for (int level = 0; level < entries; ++level) {
                const int actual = cmsEvalToneCurve16(curves[channel], level * 257);
                if (std::abs(actual / 257.0 - preview(level, white)[channel]) > 0.51)
                    return false;
            }
        }
    }

    QTemporaryDir dir;
    QString error;
    const auto path = dir.filePath(QStringLiteral("white.icc"));
    const auto baseline = iccProfile({247, 241, 253});
    if (baseline.isEmpty() || ambientProfile(baseline, 0.0) != baseline ||
        !ambientProfile(baseline, 1.01).isEmpty() || !ambientProfile("invalid", 0.5).isEmpty())
        return false;
    for (const double shift : {-1.0, 1.0}) {
        const auto data = ambientProfile(baseline, shift);
        Profile adjusted(cmsOpenProfileFromMem(data.constData(), data.size()), cmsCloseProfile);
        if (!adjusted)
            return false;
        const auto vcgt = static_cast<cmsToneCurve **>(cmsReadTag(adjusted.get(), cmsSigVcgtTag));
        const Rgb original{247, 241, 253};
        if (!vcgt)
            return false;
        for (std::size_t channel = 0; channel < original.size(); ++channel) {
            const bool attenuated = channel == (shift < 0.0 ? 2U : 0U);
            const int white = cmsEvalToneCurve16(vcgt[channel], 65535);
            const int expected = std::lround(65535.0 * toSrgb(toLinear(original[channel] / 255.0) *
                                                            (attenuated ? 0.82 : 1.0)));
            if (!cmsIsToneCurveMonotonic(vcgt[channel]) || std::abs(white - expected) > 1)
                return false;
        }
    }
    if (!dir.isValid() || !save(path, {247, 255, 246}, &error) ||
        !iccProfile(neutral, iccProfile(neutral)).isEmpty())
        return false;
    QFile file(path);
    return file.open(QIODevice::ReadOnly) && (file.permissions() & (QFileDevice::ReadGroup | QFileDevice::WriteGroup |
           QFileDevice::ExeGroup | QFileDevice::ReadOther | QFileDevice::WriteOther | QFileDevice::ExeOther)) == 0 &&
           file.size() > 0;
}

}
