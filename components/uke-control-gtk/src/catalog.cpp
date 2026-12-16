// SPDX-License-Identifier: MIT
#include "client-access.hpp"
#include "catalog.hpp"
#include <algorithm>
#include <json/json.h>
#include <memory>
#include <set>
#include <stdexcept>

namespace uke::client {
namespace {
const Json::Value &document() {
  static const auto data = [] {
    Json::Value doc;
    Json::CharReaderBuilder builder;
    builder["rejectDupKeys"] = true;
    std::unique_ptr<Json::CharReader> reader(builder.newCharReader());
    if (!reader->parse(catalog_document, catalog_document + sizeof(catalog_document)-1,
                       &doc, nullptr) ||
        doc["catalog"]["schema"] != "org.uke.control.actions.v1" ||
        doc["catalog"]["api_version"].asInt() != 1 ||
        !doc["catalog"]["actions"].isArray() || !doc["templates"].isObject())
      throw std::runtime_error("Unsupported Uke Control action catalog");
    return doc;
  }();
  return data;
}
Text text(const Json::Value &v) { return {v["en"].asString(), v["tr"].asString()}; }
Parameter parameter(const Json::Value &v) {
  static const std::map<std::string,Kind> types{
      {"choice",Kind::choice}, {"integer",Kind::integer}, {"path",Kind::path},
      {"absolute_path",Kind::absolute_path}, {"identifier",Kind::identifier},
      {"interface",Kind::interface}, {"usb_device",Kind::usb_device},
      {"input_device",Kind::input_device}, {"partition_uuid",Kind::partition_uuid},
      {"rgb_hex",Kind::color}, {"swap_size",Kind::swap_size},
      {"repository",Kind::repository}, {"clock_time",Kind::path}, {"sensor_source",Kind::path}};
  Parameter p{v["id"].asString(), text(v["title"]), text(v["description"]),
              types.at(v["kind"].asString()), v["default"].asString(), {},
              v["minimum"].asUInt64(), v["maximum"].asUInt64(), v["optional"].asBool()};
  for (const auto &item : v["choices"])
    p.choices.push_back({item["value"].asString(),text(item["title"]),text(item["description"])});
  return p;
}
}

const std::vector<Category> &categories() {
  static const auto list = [] {
    std::vector<Category> result;
    for (const auto &item : document()["catalog"]["categories"])
      result.push_back({item["id"].asString(),text(item["title"]),text(item["description"])});
    return result;
  }();
  return list;
}

const std::vector<Action> &actions() {
  static const auto list = [] {
    const std::map<std::string,Effect> effects{
        {"read",Effect::read},{"local_file",Effect::local_file},{"device",Effect::device},
        {"packages",Effect::packages},{"maintenance",Effect::maintenance},{"publish",Effect::publish}};
    const std::map<std::string,Access> access{
        {"user",Access::user},{"active_local_session",Access::active_session},{"root",Access::root}};
    const std::map<std::string,Presentation> presentation{
        {"terminal",Presentation::terminal},{"capture",Presentation::capture}};
    std::set<std::string> ids;
    std::vector<Action> result;
    for (const auto &v : document()["catalog"]["actions"]) {
      Action a;
      a.id = v["id"].asString();
      a.category = v["category"].asString();
      a.title = text(v["title"]);
      a.description = text(v["description"]);
      a.effect = effects.at(v["effect"].asString());
      a.access = access.at(v["access"].asString());
      a.presentation = presentation.at(v["presentation"].asString());
      a.timeout_seconds = v["query_timeout_seconds"].asUInt();
      a.inspect = v["inspect_action"].asString();
      a.preview = v["preview_action"].asString();
      a.tests_package = v["optional_tests_package"].asBool();
      for (const auto &arg : document()["templates"][a.id]) a.arguments.push_back(arg.asString());
      for (const auto &param : v["parameters"]) a.parameters.push_back(parameter(param));
      if (a.id.empty() || !ids.insert(a.id).second || a.arguments.empty() ||
          (a.presentation == Presentation::capture &&
           (a.access == Access::root || a.effect != Effect::read || !a.timeout_seconds)))
        throw std::runtime_error("Invalid action descriptor for " + a.id);
      result.push_back(std::move(a));
    }
    return result;
  }();
  return list;
}
const Action &action(std::string_view id) {
  const auto &list = actions();
  auto it = std::find_if(list.begin(),list.end(),[id](const Action &item){return item.id == id;});
  if (it == list.end()) throw std::invalid_argument("Unknown action");
  return *it;
}
Values defaults(const Action &a) {
  Values values;
  for (const auto &p : a.parameters) values.emplace(p.id, p.initial);
  return values;
}
}
