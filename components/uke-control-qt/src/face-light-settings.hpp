// SPDX-License-Identifier: MIT
#pragma once
#include <KConfig>
#include <KConfigGroup>
#include "config-sync.hpp"
#include <QVariantMap>

namespace uq::light {
inline const QString plugin = QStringLiteral("org.senemos.uke.facelight");
inline const QString key = QStringLiteral("WallpaperPlugin");

inline bool enabled(KConfig &config)
{
    return config.group("Greeter").readEntry(key, QString()) == plugin
        && config.group("UkeFaceLight").readEntry("Enabled", false);
}

inline void read(QVariantMap &state)
{
    KConfig config(QStringLiteral("kscreenlockerrc"), KConfig::NoGlobals);
    state["light"] = enabled(config);
    state["boost"] = enabled(config) && config.group("UkeFaceLight").readEntry("Boost", false);
}

inline bool save(const QString &action)
{
    KConfig config(QStringLiteral("kscreenlockerrc"), KConfig::NoGlobals);
    auto greeter = config.group("Greeter");
    auto prefs = config.group("UkeFaceLight");
    if (action == "boost-on" || action == "boost-off") {
        if (!enabled(config) || prefs.isEntryImmutable("Boost"))
            return false;
        prefs.writeEntry("Boost", action == "boost-on");
    } else {
        const auto current = greeter.readEntry(key, QString());
        if (prefs.isImmutable() || prefs.isEntryImmutable("Enabled") || prefs.isEntryImmutable("Boost")
            || prefs.isEntryImmutable("PreviousPlugin") || greeter.isEntryImmutable(key))
            return false;
        if (action == "light-on") {
            if (enabled(config)) return true;
            if (current != plugin)
                prefs.writeEntry("PreviousPlugin", current);
            greeter.writeEntry(key, plugin, KConfig::Notify);
        } else if (action == "light-off") {
            // Never undo an independent change made by Plasma System Settings.
            if (current == plugin) {
                const auto previous = prefs.readEntry("PreviousPlugin", QString());
                if (previous.isEmpty() || previous == plugin)
                    greeter.deleteEntry(key, KConfig::Notify);
                else
                    greeter.writeEntry(key, previous, KConfig::Notify);
            }
            prefs.deleteEntry("PreviousPlugin");
        } else {
            return false;
        }
        prefs.writeEntry("Enabled", action == "light-on");
        prefs.writeEntry("Boost", false);
    }
    return uq::syncConfig(config);
}
}
