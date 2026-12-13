// SPDX-License-Identifier: MIT
#pragma once
#include <QString>
#include <QStringList>
#include <utility>

namespace white_balance {

struct Output {
    bool sdrReady = false;
    QString source;
    QString profile;
    bool preferAccuracy = false;
};

QString local(const char *en, const char *tr);
bool supportedPanel();
std::pair<bool, QString> kscreen(const QStringList &args, int timeout = 4000);
Output currentOutput(int timeout = 4000);
QString colorPreference(bool accuracy);
bool setIcc(const QString &path, bool accuracy);
bool setSrgb(bool accuracy);

int runAmbient(const QString &initialProfile);
bool ambientSelfTest();

}
