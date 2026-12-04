// SPDX-License-Identifier: MIT
#include "model-data.hpp"

#include <QSocketNotifier>
#include <algorithm>
#include <array>
#include <stdexcept>

namespace uq {
namespace {
QByteArray encode(const Values &values) {
  QJsonObject parameters;
  for (const auto &[key, value] : values)
    parameters.insert(QString::fromStdString(key), QString::fromStdString(value));
  return QJsonDocument(parameters).toJson(QJsonDocument::Compact);
}

std::runtime_error requestError(char *message) {
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> owned(message, uke_qt_text_drop);
  return std::runtime_error(owned ? owned.get() : "The action request failed");
}

constexpr std::array effects{"read", "local_file", "device", "packages", "maintenance", "publish"};
constexpr std::array accessTypes{"user", "active_local_session", "root"};
constexpr std::array presentations{"capture", "terminal"};
constexpr std::array kinds{"choice", "integer", "path", "absolute_path", "identifier", "interface",
                           "usb_device", "input_device", "partition_uuid", "rgb_hex", "swap_size", "repository", "clock_time",
                           "sensor_source"};

template <typename Enum, std::size_t Size>
Enum tag(const QJsonValue &value, const std::array<const char *, Size> &names) {
  const auto name = value.toString();
  const auto found = std::find_if(names.begin(), names.end(),
                                  [&](const char *candidate) { return name == QLatin1StringView(candidate); });
  if (found == names.end())
    throw std::runtime_error("The Rust action catalog contains an unknown field value");
  return static_cast<Enum>(found - names.begin());
}

std::string string(const QJsonValue &value) { return value.toString().toStdString(); }

Text bilingual(const QJsonValue &value) {
  const auto data = value.toObject();
  return {string(data.value("en")), string(data.value("tr"))};
}

Parameter parameter(const QJsonObject &data) {
  Parameter result{string(data.value("id")), bilingual(data.value("title")),
                   bilingual(data.value("description")), tag<Kind>(data.value("kind"), kinds),
                   string(data.value("default")), {},
                   std::uint64_t(data.value("minimum").toInteger()),
                   std::uint64_t(data.value("maximum").toInteger()), data.value("optional").toBool()};
  const auto choices = data.value("choices").toArray();
  for (const auto &value : choices) {
    const auto choice = value.toObject();
    result.choices.push_back({string(choice.value("value")), bilingual(choice.value("title")),
                              bilingual(choice.value("description"))});
  }
  return result;
}

std::vector<Action> loadActions() {
  char *error = nullptr;
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> response(uke_qt_catalog(&error), uke_qt_text_drop);
  if (!response)
    throw requestError(error);
  const auto catalog = QJsonDocument::fromJson(QByteArray(response.get())).object();
  if (catalog.value("schema") != "org.uke.control.actions.v1" || catalog.value("api_version").toInt() != 1)
    throw std::runtime_error("The Rust action catalog uses an unsupported schema");
  const auto entries = catalog.value("actions").toArray();
  if (entries.isEmpty())
    throw std::runtime_error("The Rust action catalog is empty");
  std::vector<Action> result;
  result.reserve(entries.size());
  for (const auto &value : entries) {
    const auto data = value.toObject();
    Action action{string(data.value("id")), string(data.value("category")),
                  bilingual(data.value("title")), bilingual(data.value("description")), {},
                  tag<Effect>(data.value("effect"), effects), tag<Access>(data.value("access"), accessTypes),
                  tag<Presentation>(data.value("presentation"), presentations),
                  unsigned(data.value("query_timeout_seconds").toInt()),
                  string(data.value("inspect_action")), string(data.value("preview_action")),
                  data.value("optional_tests_package").toBool()};
    const auto parameters = data.value("parameters").toArray();
    for (const auto &item : parameters)
      action.parameters.push_back(parameter(item.toObject()));
    result.push_back(std::move(action));
  }
  return result;
}
}

const std::vector<Action> &actions() {
  static const auto catalog = loadActions();
  return catalog;
}

const Action &action(std::string_view id) {
  const auto &catalog = actions();
  const auto found = std::find_if(catalog.begin(), catalog.end(),
                                 [&](const Action &entry) { return entry.id == id; });
  if (found == catalog.end())
    throw std::invalid_argument("Unknown action identifier");
  return *found;
}

Values defaults(const Action &description) {
  Values result;
  for (const auto &item : description.parameters)
    result.emplace(item.id, item.initial);
  return result;
}

std::string effect_name(Effect effect) { return effects.at(static_cast<std::size_t>(effect)); }
std::string access_name(Access access) { return accessTypes.at(static_cast<std::size_t>(access)); }

Plan plan(std::string_view id, const Values &values) {
  const std::string name(id);
  const auto encoded = encode(values);
  char *error = nullptr;
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> response(
      uke_qt_plan(name.c_str(), encoded.constData(), &error), uke_qt_text_drop);
  if (!response)
    throw requestError(error);
  const auto data = QJsonDocument::fromJson(QByteArray(response.get())).object();
  const auto &description = action(id);
  Plan result{name, {}, {}, description.effect, description.access, description.presentation,
              description.timeout_seconds, data.value("confirmation_required").toBool(),
              string(data.value("confirmation_token")), string(data.value("display_command"))};
  const auto parameters = data.value("parameters").toObject();
  for (auto it = parameters.begin(); it != parameters.end(); ++it)
    result.values.emplace(it.key().toStdString(), it.value().toString().toStdString());
  const auto arguments = data.value("argv").toArray();
  for (const auto &argument : arguments)
    result.argv.push_back(argument.toString().toStdString());
  if (data.value("schema") != "org.uke.control.action-plan.v1" || result.argv.empty())
    throw std::runtime_error("The action plan is invalid");
  return result;
}

LaunchResult launchTerminal(const Plan &request, bool approved, const std::string &confirmation) {
  const auto encoded = encode(request.values);
  char *message = nullptr;
  const bool launched = uke_qt_launch(request.action_id.c_str(), encoded.constData(),
                                      confirmation.c_str(), approved, &message);
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> owned(message, uke_qt_text_drop);
  return {launched, owned ? owned.get() : ""};
}

Query::Query(std::string_view id, const Values &values, Updates updates) : id_(id) {
  const auto encoded = encode(values);
  char *error = nullptr;
  query_.reset(uke_qt_query_start(id_.c_str(), encoded.constData(), updates == Updates::Progress, &error));
  if (!query_)
    throw requestError(error);
}

Query::~Query() {
  if (auto *notifier = notifier_.release()) {
    notifier->setEnabled(false);
    notifier->disconnect();
    notifier->deleteLater();
  }
}

void Query::watch(QObject *receiver, std::function<void(const Result &)> deliver) {
  notifier_ = std::make_unique<QSocketNotifier>(uke_qt_query_fd(query_.get()), QSocketNotifier::Read, receiver);
  QObject::connect(notifier_.get(), &QSocketNotifier::activated, receiver, [this, deliver = std::move(deliver)] {
    const std::unique_ptr<UkeQtQueryEntry, decltype(&uke_qt_query_entry_drop)> entry(
        uke_qt_query_take(query_.get()), uke_qt_query_entry_drop);
    if (!entry)
      return;
    UkeQtQueryState state{};
    uke_qt_query_state(entry.get(), &state);
    Result result;
    result.action_id = id_;
    result.output.assign(reinterpret_cast<const char *>(state.output), state.outputSize);
    result.error.assign(reinterpret_cast<const char *>(state.error), state.errorSize);
    result.elapsed_ms = state.elapsedMs;
    result.exit_status = state.status;
    result.running = state.running;
    result.cancelled = state.cancelled;
    result.timed_out = state.timedOut;
    result.truncated = state.truncated;
    result.output_usable = state.outputUsable;
    if (!result.running)
      notifier_->setEnabled(false);
    deliver(result);
  });
}
}
