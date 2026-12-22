// SPDX-License-Identifier: MIT
#include "../src/panel-vrr.hpp"

int main() {
    const QByteArray panel = R"({"name":"DSI-1","enabled":true,"connected":true,"vrrPolicy":2})";
    const auto read = [](const QByteArray &entry, const QString &name = "DSI-1") {
        return uq::panelVrr(R"({"outputs":[{"name":"DP-1","enabled":true,"connected":true,"vrrPolicy":1},)"
                            + entry + "]}", name);
    };
    if (read(panel) != "automatic" || read(QByteArray(panel).replace(":2", ":1")) != "always" ||
        read(QByteArray(panel).replace(":2", ":0")) != "never") return 1;
    if (!read(panel, "DP-1").isEmpty() || !read(panel, "DSI-2").isEmpty() ||
        !read(panel + "," + panel).isEmpty() || !read("{}").isEmpty() ||
        !read(QByteArray(panel).replace("DSI-1", "DSI-1.off"), "DSI-1.off").isEmpty()) return 2;
    for (const auto &field : {"enabled", "connected"})
        if (!read(QByteArray(panel).replace(QByteArray(field) + "\":true", QByteArray(field) + "\":false")).isEmpty()) return 3;
    for (const auto &bad : {"-1", "3", "1.5", "false", "null", "\"1\""})
        if (!read(QByteArray(panel).replace(":2", QByteArray(":") + bad)).isEmpty()) return 4;
    if (!read(QByteArray(panel).replace(",\"vrrPolicy\":2", "")).isEmpty()) return 5;
    const auto outputs = QByteArray("{\"outputs\":[") + panel + "," + QByteArray(panel).replace("DSI-1", "DP-1") + "]}";
    if (!uq::hasExternalOutput(outputs) || uq::hasExternalOutput(QByteArray(outputs).replace("DP-1", "DSI-2"))
        || uq::hasExternalOutput(QByteArray(outputs).replace("DP-1\",\"enabled\":true", "DP-1\",\"enabled\":false"))
        || uq::hasExternalOutput(QByteArray(outputs).replace("connected\":true", "connected\":false"))
        || uq::hasExternalOutput("{bad")) return 6;
    return 0;
}
