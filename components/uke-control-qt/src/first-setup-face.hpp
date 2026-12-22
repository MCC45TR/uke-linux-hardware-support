// SPDX-License-Identifier: MIT
#pragma once

#include "first-setup.hpp"
#include <KConfig>
#include <KConfigGroup>
#include <QLockFile>
#include <QStandardPaths>
#include <pwd.h>

namespace first_setup {
// Plasma Setup copies its kdeglobals to the new home after createUser.
// This is a request to start the regular PolicyKit flow, never authorization.
inline QString globalsPath() {
    return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)
        + QStringLiteral("/kdeglobals");
}

inline bool syncConfig(KConfig &config) {
#if KCONFIG_VERSION >= QT_VERSION_CHECK(6, 33, 0)
    return config.syncNow();
#else
    return config.sync();
#endif
}

inline bool setFaceRequest(const QString &path, const QString &account) {
    KConfig config(path, KConfig::SimpleConfig);
    auto group = config.group(QStringLiteral("UkeFirstSetup"));
    if (account.isEmpty()) {
        if (!group.hasKey("FaceAccount") && !group.hasKey("EnrollFace")) return true;
        group.deleteEntry("FaceAccount");
        group.deleteEntry("EnrollFace");
    } else {
        group.writeEntry("FaceAccount", account);
        group.writeEntry("EnrollFace", true);
    }
    if (!syncConfig(config)) return false;
    config.reparseConfiguration();
    return group.readEntry("EnrollFace", false) == !account.isEmpty()
        && group.readEntry("FaceAccount", QString()) == account;
}

inline bool takeFaceRequest(const QString &path, const QString &account) {
    if (account.isEmpty()) return false;
    QLockFile lock(path + QStringLiteral(".uke-face.lock"));
    if (!lock.tryLock()) return false;
    KConfig config(path, KConfig::SimpleConfig);
    const auto group = config.group(QStringLiteral("UkeFirstSetup"));
    if (!group.readEntry("EnrollFace", false)) return false;
    const bool matches = group.readEntry("FaceAccount", QString()) == account;
    return setFaceRequest(path, {}) && matches;
}

inline bool firstFaceLogin() {
    if (getuid() < 1000 || getuid() == 65534 || geteuid() != getuid() ||
        !trustedFile(complete) ||
        !qEnvironmentVariable("XDG_CURRENT_DESKTOP").split(QLatin1Char(':'))
             .contains(QStringLiteral("KDE"), Qt::CaseInsensitive)) return false;
    const auto *user = getpwuid(getuid());
    return user && takeFaceRequest(globalsPath(), QString::fromLocal8Bit(user->pw_name));
}
}
