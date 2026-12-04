// SPDX-License-Identifier: MIT
#pragma once
#include "model-data.hpp"

namespace uq {
QVariantList areaModel();
QVariantList taskGroups(int area);
QVariantList searchActions(const QString &query);
QVariantList catalogActions(const QString &query, int area, const QString &kind);
int actionArea(const Action &action);
QString actionRole(const Action &action);
QString accessLabel(const Action &action);
QVariantMap actionItem(const Action &action);
} // namespace uq
