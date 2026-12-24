// SPDX-License-Identifier: MIT
#include "navigation.hpp"
#include "native.hpp"
#include <KLocalizedString>
namespace uq {
namespace {
QJsonArray selectActions(const QString &query, int area, const QString &kind, bool grouped) {
  QJsonObject labels;
  if (!query.trimmed().isEmpty()) {
    for (const auto &entry : actions())
      labels.insert(QString::fromStdString(entry.id), friendlyTitle(entry) + ' ' + actionRole(entry));
  }
  const auto request = QJsonDocument(QJsonObject{
      {"query", query}, {"area", area}, {"kind", kind}, {"grouped", grouped}, {"labels", labels},
  }).toJson(QJsonDocument::Compact);
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> response(
      uke_qt_navigate(reinterpret_cast<const std::uint8_t *>(request.constData()), request.size()), uke_qt_text_drop);
  return response ? QJsonDocument::fromJson(QByteArray(response.get())).array() : QJsonArray{};
}

QVariantList presentActions(const QJsonArray &ids) {
  QVariantList entries;
  entries.reserve(ids.size());
  for (const auto &id : ids)
    entries << actionItem(action(id.toString().toStdString()));
  return entries;
}
}

QVariantList areaModel() {
  struct Area {const char *id;QString title,caption;const char *icon;};
  const QList<Area> list{
    {"overview",i18n("Overview"),i18n("Device settings and information"),"preferences-system"},
    {"power",i18n("Battery and charging"),i18n("Battery use, charging and health"),"battery"},
    {"display",i18n("Display and lights"),i18n("Brightness, rotation and lights"),"video-display"},
    {"connections",i18n("Connections"),i18n("USB, NFC and Ethernet"),"network-wired"},
    {"media",i18n("Sound and video"),i18n("Manage audio devices and video tools."),"audio-card"},
    {"storage",i18n("Storage and memory"),i18n("Available space and memory"),"drive-harddisk"},
    {"updates",i18n("System and updates"),i18n("Software, kernels and device information"),"system-software-update"},
    {"diagnostics",i18n("Diagnostics and reports"),i18n("Local reports and saved measurements"),"document-properties"},
    {"recovery",i18n("Recovery and maintenance"),i18n("Recovery, maintenance and developer tools"),"security-high"},
    {"kernel-manager",i18n("Performance and sensors"),i18n("System activity, sensors and boot slots"),"cpu"}};
  QVariantList out;
  for(int i=0;i<list.size();++i) {const auto &a=list[i];out<<QVariantMap{{"id",a.id},{"title",a.title},{"icon",a.icon},{"caption",a.caption},{"description",a.caption},{"detail",a.caption},{"index",i},{"secondary",i==7||i==8}};}
  return out;
}
QString actionRole(const Action &a) {
  if(a.tests_package&&a.effect!=Effect::read)return i18n("Attended diagnostic");
  switch(a.effect) {
    case Effect::read:return a.presentation==Presentation::capture?i18n("Information"):i18n("Read in terminal");
    case Effect::device:return i18n("Preference");
    case Effect::packages:return i18n("Software operation");
    case Effect::local_file:return i18n("Files");
    case Effect::maintenance:return i18n("Maintenance");
    case Effect::publish:return i18n("External publication");
  }
  return {};
}
QString accessLabel(const Action &a) {
  switch(a.access) {case Access::root:return i18n("Administrator access");case Access::active_session:return i18n("Desktop session");case Access::user:return i18n("Standard user access");}
  return {};
}
int actionArea(const Action &a) {
  return uke_qt_action_area(a.id.c_str(), a.category.c_str(), a.effect == Effect::maintenance);
}
QVariantMap actionItem(const Action &a) {
  return {{"id",QString::fromStdString(a.id)},{"title",friendlyTitle(a)},{"description",summary(a)},{"icon",actionIcon(a)},{"role",actionRole(a)},{"access",accessLabel(a)},{"area",actionArea(a)},{"read",a.effect==Effect::read}};
}
QVariantList taskGroups(int area) {
  if (area < 0)
    return {};
  auto groups = catalogActions({}, area, {});
  if (!groups.isEmpty()) {
    auto group = groups.first().toMap();
    group["description"] = i18n("Technical actions in this category");
    groups.first() = group;
  }
  return groups;
}

QVariantList searchActions(const QString &query) {
  return presentActions(selectActions(query, -1, {}, false));
}

QVariantList catalogActions(const QString &query, int area, const QString &kind) {
  QVariantList groups;
  const auto areas = areaModel();
  const auto selection = selectActions(query, area, kind, true);
  for (const auto &entry : selection) {
    const auto group = entry.toObject();
    const auto section = group.value("area").toInt(-1);
    if (section >= 0 && section < areas.size())
      groups << QVariantMap{{"title", areas[section].toMap().value("title")},
                            {"entries", presentActions(group.value("actions").toArray())}};
  }
  return groups;
}
} // namespace uq
