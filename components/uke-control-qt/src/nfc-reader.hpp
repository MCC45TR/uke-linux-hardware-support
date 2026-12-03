// SPDX-License-Identifier: MIT
#pragma once
#include "native.hpp"
#include <QObject>
#include <QVariantMap>
#include <QTimer>
#include <QNearFieldManager>
#include <QNearFieldTarget>
#include <QNdefMessage>
#include <QPointer>
#include <QSocketNotifier>
#include <memory>
class KirigamiTests;
namespace uq {
QVariantList ndefRows(const QNdefMessage &message);
class NfcReader : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap report READ report NOTIFY changed)
    friend class ::KirigamiTests;
    std::unique_ptr<UkeQtNfc, decltype(&uke_qt_nfc_drop)> session_;
    std::unique_ptr<QSocketNotifier> serviceNotifier_;
    const bool recordActionsEnabled_;
    QNearFieldManager *manager_=nullptr;
    QPointer<QNearFieldTarget> target_;
    QTimer timeout_;
    QVariantMap report_;
    void release();
    void complete(const QString &message);
    void completeRead(const QNdefMessage &message);
    bool copyToClipboard(const QString &text);
    bool inspectReader();
    void finishService(UkeQtNfcServiceResult result);
public:
    explicit NfcReader(bool simulation,QObject *parent=nullptr,bool restricted=false);
    ~NfcReader() override;
    QVariantMap report() const {return report_;}
    Q_INVOKABLE void inspect();
    Q_INVOKABLE void startService();
    Q_INVOKABLE void start();
    Q_INVOKABLE void stop();
    Q_INVOKABLE void clear();
    Q_INVOKABLE bool reviewWebLink(int index);
    Q_INVOKABLE bool copyRecordText(int index, const QString &shownText);
    Q_INVOKABLE bool copyReviewedWebLink();
    Q_INVOKABLE void confirmWebLink();
    Q_INVOKABLE void cancelWebLink();
signals:
    void changed();
};
}
