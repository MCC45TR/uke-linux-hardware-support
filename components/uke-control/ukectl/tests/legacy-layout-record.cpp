// SPDX-License-Identifier: MIT
// Reproduce the former layout worker's JsonCpp record bytes for compatibility checks.

#include <json/json.h>
#include <iostream>
#include <memory>

int main() {
    Json::CharReaderBuilder reader;
    reader["rejectDupKeys"] = true;
    Json::Value value;
    std::string errors;
    if (!Json::parseFromStream(reader, std::cin, &value, &errors)) return 1;
    Json::StreamWriterBuilder writer;
    writer["indentation"] = "  ";
    std::cout << Json::writeString(writer, value) << '\n';
}
