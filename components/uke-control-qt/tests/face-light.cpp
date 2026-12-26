// SPDX-License-Identifier: MIT
#include "../src/face-light-settings.hpp"
#include <QCoreApplication>
#include <QTemporaryDir>

int main(int argc, char **argv)
{
    QTemporaryDir dir;
    if (!dir.isValid()) return 1;
    qputenv("XDG_CONFIG_HOME", dir.path().toUtf8());
    qputenv("XDG_CONFIG_DIRS", dir.path().toUtf8());
    QCoreApplication app(argc, argv);
    using namespace uq::light;
    QVariantMap state;
    read(state);
    if (state["light"].toBool() || state["boost"].toBool() || save("boost-on")) return 2;
    if (!save("light-on")) return 3;
    read(state);
    if (!state["light"].toBool() || state["boost"].toBool() || !save("boost-on")) return 4;
    read(state);
    if (!state["boost"].toBool() || !save("light-off")) return 5;
    read(state);
    if (state["light"].toBool() || state["boost"].toBool()) return 6;
    auto wallpaper = [](QString change = {}) {
        KConfig config(QStringLiteral("kscreenlockerrc"), KConfig::NoGlobals);
        auto group = config.group("Greeter");
        if (!change.isEmpty()) group.writeEntry(key, change);
        return group.readEntry(key, QString());
    };
    if (!wallpaper().isEmpty()) return 7;
    wallpaper("org.kde.color");
    if (!save("light-on") || !save("light-off") || wallpaper() != "org.kde.color") return 8;
    if (!save("light-on")) return 9;
    wallpaper("external.change");
    if (!save("light-off") || wallpaper() != "external.change") return 10;
}
