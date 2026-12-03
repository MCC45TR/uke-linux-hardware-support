// SPDX-License-Identifier: MIT
#include "application-source.hpp"
#include "native.hpp"
#include <memory>

namespace uq {
namespace {
using RustText = std::unique_ptr<char, decltype(&uke_qt_text_drop)>;
}

QJsonObject applicationScope(const QString &unit) {
    const auto name = unit.toUtf8();
    const RustText data(uke_qt_application_scope(name.constData(), name.size()), uke_qt_text_drop);
    return data ? QJsonDocument::fromJson(QByteArray(data.get())).object() : QJsonObject{};
}

}
