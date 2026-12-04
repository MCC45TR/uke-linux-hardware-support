// SPDX-License-Identifier: MIT
#include "tui-menu.hpp"
#include <iostream>
#include <json/json.h>

int main()
{
    namespace legacy = uke::tui_menu;
    Json::Value result(Json::arrayValue);
    for (const auto& menu : legacy::menus()) {
        Json::Value entry(Json::objectValue);
        entry["id"] = menu.id;
        entry["parent"] = menu.parent;
        entry["title"].append(menu.title.en);
        entry["title"].append(menu.title.tr);
        entry["description"].append(menu.description.en);
        entry["description"].append(menu.description.tr);
        entry["action"] = menu.action;
        entry["topic"] = menu.topic;
        entry["items"] = Json::Value(Json::arrayValue);
        for (const auto& item : legacy::items(menu.id)) {
            Json::Value value(Json::objectValue);
            value["id"] = item.id;
            value["action"] = item.action;
            entry["items"].append(value);
        }
        result.append(entry);
    }
    Json::StreamWriterBuilder writer;
    writer["indentation"] = "";
    writer["emitUTF8"] = true;
    std::cout << Json::writeString(writer, result) << '\n';
}
