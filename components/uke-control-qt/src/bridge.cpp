// SPDX-License-Identifier: MIT
#include "bridge.hpp"
#include "navigation.hpp"
#include <stdexcept>
#include <KLocalizedString>
#include <KConfigGroup>
#include "config-sync.hpp"
#include <KSharedConfig>
#include <QDBusConnection>
#include <QDBusInterface>
#include <QDBusMessage>
#include <QFileInfo>
#include <QProcess>
#include <QSettings>
namespace uq {
static QString q(const std::string &s) { return QString::fromStdString(s); }
static QString localized(const Text &t) { return q(QLocale().language()==QLocale::Turkish?t.tr:t.en); }
QVariantList Bridge::areas() const { return areaModel(); }
QVariantList Bridge::groups() const { return taskGroups(section_); }
int Bridge::areaForAction(const QString &id) const {
  try { return actionArea(action(id.toStdString())); }
  catch (const std::exception &) { return 0; }
}
QVariantList Bridge::search(const QString &text) const {
  return searchActions(text);
}
QVariantList Bridge::catalog(const QString &text, int area, const QString &kind) const {
  return catalogActions(text, area, kind);
}
Bridge::Bridge(Fixture fixture, bool readOnly, QObject *parent)
    : QObject(parent), fixture_(std::move(fixture)), settings_(fixture_, this, readOnly),
      waydroid_(fixture_, readOnly, this), readOnly_(readOnly) {
  simulated_.setSingleShot(true);
  connect(&simulated_, &QTimer::timeout, this, [this] {
    auto result = fixture_.result(readId_);
    result.elapsed_ms = elapsed_.elapsed();
    showResult(result);
  });
}
Bridge::~Bridge() { cancelRead(); }

namespace {
struct KeyboardFlag { const char *key; bool pc; bool fallback; };
constexpr KeyboardFlag keyboardFlags[] = {
    {"blurBackground", false, false}, {"showTab", false, false},
    {"keyPreview", false, false},
    {"slideToHide", false, true},
    {"showArrows", false, false},
    {"showModifiers", false, false},
    {"showNumbers", false, false},
    {"showHomeEnd", false, false},
    {"showAlternativeHints", false, false},
    {"showWordSuggestions", false, false},
    {"emojiKey", false, false},
    {"tabletLayout", false, false},
    {"staticTouch", false, true},
    {"padAbove", true, false},
    {"sideControls", true, true},
    {"typingGuard", true, true},
    {"naturalScrolling", true, false},
    {"dragLock", true, false},
    {"edgeMotion", true, true},
    {"leftButton", true, true},
    {"middleButton", true, false},
    {"rightButton", true, true},
    {"ansi", true, false},
    {"numberPad", true, false},
    {"functionRow", true, true},
    {"navigation", true, true},
    {"modifiers", true, true},
};
struct KeyboardRange { const char *key; bool pc; int fallback, minimum, maximum, step; };
constexpr KeyboardRange keyboardRanges[] = {
    {"dockPercent", false, 30, 20, 50, 1},
    {"floatPercent", false, 40, 30, 65, 1},
    {"backgroundOpacity", false, 70, 10, 100, 10},
    {"keyOpacity", false, 20, 10, 100, 10},
    {"staticPercent", false, 55, 40, 70, 1},
    {"touchpadWidth", true, 56, 40, 100, 1},
    {"pointerSpeed", true, 100, 40, 300, 10},
};
QString preferencePath(bool pc, const QString &key) {
  return (pc ? QStringLiteral("PCKeyboard/") : QStringLiteral("Appearance/")) + key;
}
}

QVariantMap Bridge::keyboardPreferences() const {
  const auto config = KSharedConfig::openConfig(QStringLiteral("plasmakeyboardrc"), KConfig::NoGlobals);
  config->reparseConfiguration();
  const KConfigGroup group(config, "General");
  QSettings uke(QSettings::NativeFormat, QSettings::UserScope, QStringLiteral("Uke"),
                QStringLiteral("Uke Plasma Keyboard"));
  const auto kwinConfig = KSharedConfig::openConfig(QStringLiteral("kwinrc"), KConfig::NoGlobals);
  kwinConfig->reparseConfiguration();
  const KConfigGroup wayland(kwinConfig, "Wayland");
  QVariantMap values{
      {QStringLiteral("mode"), wayland.readEntry("VirtualKeyboardMode", 1)},
      {QStringLiteral("soundEnabled"), group.readEntry("soundEnabled", false)},
      {QStringLiteral("vibrationEnabled"), group.readEntry("vibrationEnabled", true)},
      {QStringLiteral("keyboardNavigationEnabled"), group.readEntry("keyboardNavigationEnabled", false)},
      {QStringLiteral("autoCapitalizationEnabled"), group.readEntry("autoCapitalizationEnabled", true)},
      {QStringLiteral("diacriticsPopupEnabled"), group.readEntry("diacriticsPopupEnabled", true)},
      {QStringLiteral("diacriticsHoldThresholdMs"), group.readEntry("diacriticsHoldThresholdMs", 600)},
      {QStringLiteral("ukeSelected"), QFileInfo(wayland.readEntry("InputMethod", QString())).fileName() == QStringLiteral("org.uke.PlasmaKeyboardRust.desktop")},
  };
  for (const auto &flag : keyboardFlags) {
    const auto key = QString::fromLatin1(flag.key);
    values.insert(key, uke.value(preferencePath(flag.pc, key), flag.fallback).toBool());
  }
  for (const auto &range : keyboardRanges) {
    const auto key = QString::fromLatin1(range.key);
    bool ok = false;
    const double raw = uke.value(preferencePath(range.pc, key)).toDouble(&ok);
    const double percent = range.pc ? raw * 100.0 : raw;
    values.insert(key, ok && percent >= range.minimum && percent <= range.maximum
                            ? qRound(percent) : range.fallback);
  }
  return values;
}

bool Bridge::setKeyboardPreference(const QString &key, const QVariant &value) {
  if (readOnly_ || simulation())
    return false;
  if (key == QStringLiteral("mode")) {
    bool valid = false;
    const int mode = value.toInt(&valid);
    if (!valid || mode < 0 || mode > 2)
      return false;
    QDBusInterface keyboard(QStringLiteral("org.kde.KWin"), QStringLiteral("/VirtualKeyboard"),
                            QStringLiteral("org.kde.kwin.VirtualKeyboard"));
    keyboard.setTimeout(500);
    return keyboard.isValid() && keyboard.setProperty("mode", mode);
  }
  QString path;
  QVariant encoded;
  for (const auto &flag : keyboardFlags) {
    if (key != QLatin1String(flag.key))
      continue;
    if (value.metaType().id() != QMetaType::Bool)
      return false;
    path = preferencePath(flag.pc, key);
    encoded = value;
    break;
  }
  for (const auto &range : keyboardRanges) {
    if (key != QLatin1String(range.key))
      continue;
    if (value.metaType().id() != QMetaType::Int && value.metaType().id() != QMetaType::Double)
      return false;
    const auto number = value.toDouble();
    if (!(number >= range.minimum && number <= range.maximum) ||
        number != qRound(number) || (qRound(number) - range.minimum) % range.step != 0)
      return false;
    path = preferencePath(range.pc, key);
    encoded = range.pc ? QVariant(number / 100.0) : QVariant(qRound(number));
    break;
  }
  if (!path.isEmpty()) {
    QSettings uke(QSettings::NativeFormat, QSettings::UserScope, QStringLiteral("Uke"),
                  QStringLiteral("Uke Plasma Keyboard"));
    uke.setValue(path, encoded);
    uke.sync();
    if (uke.status() != QSettings::NoError)
      return false;
    auto reload = QDBusMessage::createMethodCall(QStringLiteral("org.uke.PlasmaKeyboardRust"),
        QStringLiteral("/org/uke/PlasmaKeyboardRust"), QStringLiteral("org.uke.PlasmaKeyboardRust"),
        QStringLiteral("ReloadPreferences"));
    reload.setAutoStartService(false);
    QDBusConnection::sessionBus().call(reload, QDBus::NoBlock);
    return true;
  }
  const auto config = KSharedConfig::openConfig(QStringLiteral("plasmakeyboardrc"), KConfig::NoGlobals);
  KConfigGroup group(config, "General");
  if (key == QStringLiteral("diacriticsHoldThresholdMs")) {
    bool valid = false;
    const int interval = value.toInt(&valid);
    if (!valid || interval < 100 || interval > 1500)
      return false;
    group.writeEntry(key, interval, KConfig::Notify);
  } else if (value.metaType().id() == QMetaType::Bool &&
             (key == QStringLiteral("soundEnabled") || key == QStringLiteral("vibrationEnabled") ||
              key == QStringLiteral("keyboardNavigationEnabled") || key == QStringLiteral("autoCapitalizationEnabled") ||
              key == QStringLiteral("diacriticsPopupEnabled"))) {
    group.writeEntry(key, value.toBool(), KConfig::Notify);
  } else {
    return false;
  }
  return uq::syncConfig(group);
}

bool Bridge::keyboardAction(const QString &action) const {
  if (readOnly_ || simulation())
    return false;
  if (action == QStringLiteral("provider"))
    return QProcess::startDetached(QStringLiteral("systemsettings"), {QStringLiteral("kcm_virtualkeyboard")});
  if (action == QStringLiteral("languages"))
    return QProcess::startDetached(QStringLiteral("systemsettings"), {QStringLiteral("kcm_plasmakeyboard")});
  if (action == QStringLiteral("float") || action == QStringLiteral("desktop"))
    return QProcess::startDetached(QStringLiteral("uke-plasma-keyboard-rs"), {QStringLiteral("--") + action});
  return false;
}
void Bridge::clearMessage() {
  message_.clear();
  messageError_ = false;
  emit messageChanged();
}
void Bridge::fail(const std::exception &error) {
  message_ = safe(error.what());
  messageError_ = true;
  emit messageChanged();
}
void Bridge::selectArea(int index) {
  if (index < 0 || index >= areas().size())
    return;
  leaveGuide();
  section_ = index;
  emit sectionChanged();
}
void Bridge::leaveGuide() {
  cancelRead();
  cancelReview();
  guide_.clear();
  draft_.clear();
  observation_.clear();
  readId_.clear();
  readOrigin_.clear();
  observationStale_ = false;
  clearMessage();
  emit guideChanged();
  emit observationChanged();
}
bool Bridge::openAction(const QString &id) {
  try {
    const auto &a = action(id.toStdString());
    leaveGuide();
    QJsonObject context{{"id", id}, {"turkish", QLocale().language() == QLocale::Turkish}};
    if (a.id == "usb.role")
      context["role"] = settings_.usbPolicy().value("role").toString();
    if (a.id == "boot.set-slot")
      context["slot"] = settings_.bootReport().value("current_slot").toString();
    const auto request = QJsonDocument(context).toJson(QJsonDocument::Compact);
    const std::unique_ptr<char, decltype(&uke_qt_text_drop)> answer(uke_qt_action_guide(
        reinterpret_cast<const std::uint8_t *>(request.constData()), request.size()), uke_qt_text_drop);
    if (!answer)
      throw std::runtime_error("The action guide could not be loaded");
    const auto model = QJsonDocument::fromJson(QByteArray(answer.get())).object();
    const auto initial = model.value("draft").toObject();
    for (auto entry = initial.constBegin(); entry != initial.constEnd(); ++entry)
      draft_.emplace(entry.key().toStdString(), entry.value().toString().toStdString());

    auto guide = model.value("guide").toObject().toVariantMap();
    auto parameters = guide.value("parameters").toList();
    for (auto &entry : parameters) {
      auto parameter = entry.toMap();
      const auto caption = parameter.take("caption").toString();
      if (caption == "flashlight") {
        parameter["title"] = i18n("Brightness level");
        parameter["description"] = i18n("Low uses 50% brightness. High uses 100%.");
        const QMap<QString, QString> labels{{"off", i18n("Off")}, {"low", i18n("Low")}, {"high", i18n("High")}};
        auto choices = parameter.value("choices").toList();
        for (auto &option : choices) {
          auto choice = option.toMap();
          choice["title"] = labels.value(choice.take("label").toString());
          option = choice;
        }
        parameter["choices"] = choices;
      } else if (caption == "charge-limit") {
        parameter["title"] = i18n("Charge limit (%)");
        parameter["description"] = i18n("Choose the percentage at which charging should stop. The charging provider decides which values can be applied.");
      } else if (caption == "led") {
        parameter["title"] = i18n("Brightness (%)");
        parameter["description"] = i18n("Choose the requested brightness. The device applies the hardware step it supports.");
      }
      if (parameter.take("lookup").toBool())
        parameter["choices"] = settings_.choices(parameter.value("kind").toString());
      entry = parameter;
    }
    guide["parameters"] = parameters;
    guide["areaTitle"] = areaModel()[actionArea(a)].toMap().value("title");
    guide["role"] = actionRole(a);
    guide["accessLabel"] = accessLabel(a);
    guide["icon"] = actionIcon(a);
    guide["title"] = friendlyTitle(a);
    guide["description"] = summary(a);
    guide_ = std::move(guide);
    emit guideChanged();
    emit draftChanged();
    return true;
  } catch (const std::exception &error) {
    fail(error);
    return false;
  }
}
void Bridge::setDraft(const QString &key, const QString &value) {
  if (guide_.isEmpty() || !draft_.contains(key.toStdString()) ||
      value.size() > 4096)
    return;
  // Intermediate text is a draft. plan() validates every field before any read,
  // review or handoff. QML cannot supply executable arguments.
  cancelReview();
  if (draft_[key.toStdString()] == value.toStdString()) return;
  draft_[key.toStdString()] = value.toStdString();
  if (guide_.value("id").toString() == "charge.night-schedule" && key == "mode" && value == "off") {
    if (const auto wake = draft_.find("wake"); wake != draft_.end())
      wake->second.clear();
  }
  emit draftChanged();
  if (!readId_.empty() && (readOrigin_ != "inspect" || readValues_.contains(key.toStdString()))) {
    observationStale_ = true;
    showResult(result_);
  }
}
void Bridge::resetDraft() {
  if (guide_.isEmpty()) return;
  const auto values = defaults(action(guide_.value("id").toString().toStdString()));
  for (const auto &[key, value] : values) setDraft(q(key), q(value));
  auto parameters = guide_.value("parameters").toList();
  for (auto &entry : parameters) {
    auto parameter = entry.toMap();
    parameter["value"] = q(values.at(parameter.value("key").toString().toStdString()));
    entry = parameter;
  }
  guide_["parameters"] = parameters;
  clearMessage();
  emit guideChanged();
}
void Bridge::startRead(const Plan &request, const QString &origin) {
  if (request.effect != Effect::read ||
      request.presentation != Presentation::capture)
    throw std::runtime_error(
        "This observation requires reviewed terminal access.");
  cancelRead();
  clearMessage();
  readId_ = request.action_id;
  readValues_ = request.values;
  readOrigin_ = origin;
  observationStale_ = false;
  elapsed_.start();
  Result result;
  result.action_id = readId_;
  result.running = true;
  showResult(result);
  if (fixture_.enabled)
    simulated_.start(fixture_.delay(readId_));
  else {
    try {
      query_ = std::make_unique<Query>(readId_, readValues_, Query::Updates::Progress);
      query_->watch(this, [this](const Result &sample) {
        if (!sample.running)
          query_.reset();
        showResult(sample);
      });
    } catch (const std::exception &error) {
      result.running = false;
      result.exit_status = 69;
      result.error = error.what();
      showResult(result);
    }
  }
}
void Bridge::submit() {
  clearMessage();
  try {
    const auto request =
        plan(guide_.value("id").toString().toStdString(), draft_);
    if (request.effect == Effect::read &&
        request.presentation == Presentation::capture)
      startRead(request);
    else
      prepare(request);
  } catch (const std::exception &error) {
    fail(error);
  }
}
void Bridge::readRelated(const QString &relation) {
  clearMessage();
  try {
    const auto &a = action(guide_.value("id").toString().toStdString());
    const auto id = relation == "inspect"   ? a.inspect
                    : relation == "preview" ? a.preview
                                            : "";
    if (id.empty())
      throw std::runtime_error("This related observation is unavailable.");
    auto values = defaults(action(id));
    for (auto &[key, value] : values)
      if (draft_.contains(key))
        value = draft_.at(key);
    const auto request = plan(id, values);
    if (request.effect == Effect::read &&
        request.presentation == Presentation::capture)
      startRead(request, relation);
    else
      prepare(request);
  } catch (const std::exception &error) {
    fail(error);
  }
}
void Bridge::refresh() {
  if (readId_.empty() || result_.running)
    return;
  try {
    auto values = readValues_;
    for (auto &[key, value] : values)
      if (draft_.contains(key)) value = draft_.at(key);
    startRead(plan(readId_, values), readOrigin_);
  } catch (const std::exception &error) {
    fail(error);
  }
}
void Bridge::cancelRead() {
  simulated_.stop();
  query_.reset();
  if (result_.running) {
    auto result = result_;
    result.running = false;
    result.cancelled = true;
    showResult(result);
  }
}
void Bridge::showResult(const Result &result) {
  result_ = result;
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> encoded(uke_qt_observation_view(
      result.action_id.c_str(), reinterpret_cast<const std::uint8_t *>(result.output.data()), result.output.size(),
      {result.exit_status, result.running, result.cancelled, result.timed_out, result.truncated}),
      uke_qt_text_drop);
  const auto view = encoded ? QJsonDocument::fromJson(QByteArray(encoded.get())).object() : QJsonObject{};
  QVariantList rows;
  for (const auto &entry : view.value("rows").toArray()) {
    const auto row = entry.toObject();
    const auto key = row.value("key").toString();
    const auto kind = row.value("kind").toString();
    const auto value = row.value("value");
    QString text;
    if (kind == "array")
      text = QString::number(value.toInt()) + " entries";
    else if (kind == "object")
      text = QString::number(value.toInt()) + " fields";
    else if (value.isNull())
      text = "Unknown (not reported)";
    else if (value.isBool())
      text = value.toBool() ? "true" : "false";
    else if (value.isDouble())
      text = QString::number(value.toDouble(), 'g', 16);
    else
      text = safe(value.toString().toStdString());
    rows << QVariantMap{{"key", safe(key.toStdString())},
                        {"label", fieldTitle(key)},
                        {"value", text},
                        {"depth", row.value("depth").toInt()}};
  }
  if (view.value("text_result").toBool())
    rows << QVariantMap{{"key", "Text result"}, {"label", fieldTitle("Text result")},
                        {"value", safe(result.output)}, {"depth", 0}};
  static const QMap<QString, QString> states{
      {"running", "Reading…"}, {"cancelled", "Read cancelled"},
      {"timed_out", "Read timed out"}, {"complete", "Read complete"},
      {"unavailable", "Provider unavailable"}, {"failed", "Information unavailable"},
  };
  static const QMap<QString, QString> notices{
      {"cancelled", "Read cancelled. Output may be partial."},
      {"timed_out", "The read timed out. Output may be partial."},
      {"failed", "The provider could not report this information. See the error details."},
      {"empty", "The provider returned no information."},
      {"unavailable", "This provider is unavailable in the current session. No device values can be shown."},
  };
  auto notice = notices.value(view.value("notice").toString());
  if (view.value("truncated").toBool())
    notice += " Output was truncated; inspect the bounded raw result.";
  if (view.value("limit_reached").toBool())
    notice += " Showing the first 2,000 values.";
  QVariantList options;
  for (const auto &p : action(result.action_id).parameters) {
    if (!readValues_.contains(p.id) || readValues_.at(p.id).empty()) continue;
    QString value = safe(readValues_.at(p.id));
    for (const auto &choice : p.choices)
      if (choice.value == readValues_.at(p.id)) value = localized(choice.title);
    options << QVariantMap{{"title", localized(p.title)}, {"value", value}};
  }
  observation_ = {{"title", friendlyTitle(action(result.action_id))},
                  {"bootReport", view.value("boot_report").toObject().toVariantMap()},
                  {"origin", readOrigin_},
                  {"stale", observationStale_},
                  {"options", options},
                  {"icon", view.value("icon").toString("dialog-warning")},
                  {"running", result.running},
                  {"state", states.value(view.value("state").toString(), "Information unavailable")},
                  {"notice", notice},
                  {"failed", view.value("failed").toBool()},
                  {"rows", rows},
                  {"raw", safe(result.output)},
                  {"error", safe(result.error)},
                  {"exitStatus", result.exit_status},
                  {"cancelled", result.cancelled},
                  {"stamp", QDateTime::currentDateTime().toString("HH:mm:ss")}};
  emit observationChanged();
}
void Bridge::prepare(const Plan &request) {
  settings_.stop();
  const auto &a = action(request.action_id);
  reviewed_ = request;
  QVariantList values;
  for (const auto &p : a.parameters) {
    QString value = safe(request.values.at(p.id));
    if (a.id == "charge.night-schedule" && p.id == "wake") {
      if (request.values.at("mode") == "off")
        continue;
      if (value.isEmpty())
        value = i18n("Learn from overnight charging");
    }
    for (const auto &choice : p.choices)
      if (choice.value == request.values.at(p.id))
        value = localized(choice.title);
    values << QVariantMap{{"title", localized(p.title)}, {"value", value}};
  }
  const bool blocked =
      fixture_.enabled || (readOnly_ && request.effect != Effect::read);
  QString warning;
  if (request.effect == Effect::maintenance)
    warning = i18n("Maintenance can modify storage or prepare reboot. Preserve "
              "backups and the documented recovery route. Existing backend "
              "approvals remain required.");
  if (request.effect == Effect::publish)
    warning = i18n("This publishes externally. Review the generated summary and "
              "exact repository before continuing.");
  const bool inApp = request.action_id == "charge.thresholds";
  if (request.access == Access::root) {
    if (!warning.isEmpty()) warning += QLatin1Char(' ');
    warning += inApp ? i18n("Administrator authentication is required to apply both thresholds.")
                     : i18n("Administrator authentication may be requested in the terminal.");
  }
  review_ = {
      {"read", request.effect == Effect::read},
      {"inApp", inApp},
      {"role", actionRole(a)},
      {"access", accessLabel(a)},
      {"title", friendlyTitle(a)},
      {"description", summary(a)},
      {"values", values},
      {"token", q(request.confirmation_token)},
      {"blocked", blocked},
      {"reason",
       fixture_.enabled
           ? i18n("Simulation: all real commands and terminal handoffs are blocked.")
           : i18n("Read-only session: this change is blocked.")},
      {"warning", warning},
      {"command", safe(request.command)}};
  emit reviewChanged();
}
void Bridge::cancelReview() {
  reviewed_.reset();
  review_.clear();
  emit reviewChanged();
}
bool Bridge::confirmReview(bool consent, const QString &token) {
  if (!reviewed_ || !consent || fixture_.enabled ||
      (readOnly_ && reviewed_->effect != Effect::read) ||
      token != q(reviewed_->confirmation_token))
    return false;
  try {
    const auto request = *reviewed_;
    if (request.action_id == "charge.thresholds") {
      if (!settings_.applyChargingThresholds(q(request.values.at("start")), q(request.values.at("end"))))
        return false;
      cancelReview();
      return true;
    }
    cancelReview();
    const auto result = launchTerminal(request, consent, token.toStdString());
    messageError_ = !result.launched;
    message_ = result.launched
                   ? i18n("The terminal is open. Complete any authentication there and check the final result before returning here.")
                   : safe(result.error);
    emit messageChanged();
    return result.launched;
  } catch (const std::exception &error) {
    fail(error);
    return false;
  }
}
} // namespace uq
