// SPDX-License-Identifier: MIT
#pragma once
#include "native.hpp"
#include <QtCore>
#include <functional>
#include <map>
#include <memory>
#include <string>
#include <string_view>
#include <vector>
namespace uq {
struct Text { std::string en, tr; };
enum class Effect { read, local_file, device, packages, maintenance, publish };
enum class Access { user, active_session, root };
enum class Presentation { capture, terminal };
enum class Kind { choice, integer, path, absolute_path, identifier, interface,
                  usb_device, input_device, partition_uuid, color, swap_size, repository, clock_time, sensor_source };
struct Choice { std::string value; Text title, description; };
struct Parameter {
  std::string id;
  Text title, description;
  Kind kind;
  std::string initial;
  std::vector<Choice> choices;
  std::uint64_t minimum = 0, maximum = 0;
  bool optional = false;
};
struct Action {
  std::string id, category;
  Text title, description;
  std::vector<Parameter> parameters;
  Effect effect;
  Access access;
  Presentation presentation;
  unsigned timeout_seconds = 0;
  std::string inspect, preview;
  bool tests_package = false;
};
using Values = std::map<std::string, std::string>;
struct Plan {
  std::string action_id;
  Values values;
  std::vector<std::string> argv;
  Effect effect;
  Access access;
  Presentation presentation;
  unsigned timeout_seconds;
  bool confirmation_required;
  std::string confirmation_token, command;
};
struct Result {
  std::string action_id, output, error;
  int exit_status = -1;
  bool running = false, cancelled = false, timed_out = false, truncated = false;
  std::uint64_t elapsed_ms = 0;
  bool output_usable = false;
};
struct LaunchResult { bool launched; std::string error; };
const std::vector<Action> &actions();
const Action &action(std::string_view id);
Values defaults(const Action &action);
std::string effect_name(Effect effect);
std::string access_name(Access access);
Plan plan(std::string_view id, const Values &values);
LaunchResult launchTerminal(const Plan &request, bool approved, const std::string &confirmation);
class Query {
  std::unique_ptr<UkeQtQuery, decltype(&uke_qt_query_drop)> query_{nullptr, uke_qt_query_drop};
  std::unique_ptr<QSocketNotifier> notifier_;
  std::string id_;

public:
  enum class Updates { Completion, Progress };
  explicit Query(std::string_view id, const Values &values = {}, Updates updates = Updates::Completion);
  ~Query();
  Query(const Query &) = delete;
  Query &operator=(const Query &) = delete;
  void watch(QObject *receiver, std::function<void(const Result &)> deliver);
};
struct Fixture {
  bool enabled = false;
  QJsonObject results;
  static Fixture load(const QString &path);
  Result result(const std::string &id) const;
  int delay(const std::string &id) const;
};
QString safe(const std::string &text);
QString friendlyTitle(const Action &action);
QString actionIcon(const Action &action);
QString fieldTitle(const QString &key);
QString summary(const Action &action);
} // namespace uq
