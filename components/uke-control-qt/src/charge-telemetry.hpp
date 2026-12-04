// SPDX-License-Identifier: MIT
#pragma once
#include "native.hpp"
#include <QObject>
#include <QVariantMap>
#include <memory>

class QSocketNotifier;

namespace uq {
class ChargeTelemetry : public QObject {
  Q_OBJECT
  Q_PROPERTY(QVariantMap state READ state NOTIFY changed)
public:
  explicit ChargeTelemetry(QObject *parent = nullptr);
  ~ChargeTelemetry() override;
  QVariantMap state() const { return state_; }
  void setActive(bool active);

signals:
  void changed();

private:
  std::unique_ptr<UkeQtChargeTelemetry, decltype(&uke_qt_charge_telemetry_drop)> task_{
      nullptr, uke_qt_charge_telemetry_drop};
  std::unique_ptr<QSocketNotifier> events_;
  QVariantMap state_;
};
} // namespace uq
