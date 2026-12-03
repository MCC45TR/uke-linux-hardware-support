// SPDX-License-Identifier: MIT
#include "nfc-reader.hpp"
#include "model-data.hpp"
#include "native.hpp"
#include <QClipboard>
#include <QNdefNfcTextRecord>
#include <QNdefNfcUriRecord>
#include <QDesktopServices>
#include <QGuiApplication>
#include <QUrl>
#include <KLocalizedString>
#include <algorithm>
#include <iterator>
#include <memory>
namespace uq {
static QString webAddress(const QByteArray &payload) {
    // These are the uncompressed and four HTTP(S) RTD-URI identifiers.
    static constexpr const char *prefixes[] = {"", "http://www.", "https://www.", "http://", "https://"};
    if (payload.size() < 2 || static_cast<unsigned char>(payload.front()) >= std::size(prefixes)
        || std::any_of(payload.begin() + 1, payload.end(), [](unsigned char byte) {
               return byte <= 0x20 || byte == 0x7f || byte == '\\';
           }))
        return {};
    const auto uri = QUrl::fromEncoded(QByteArray(prefixes[static_cast<unsigned char>(payload.front())]) + payload.sliced(1), QUrl::StrictMode);
    if (!uri.isValid() || uri.host().isEmpty() || uri.authority().contains(QLatin1Char('@'))
        || (uri.scheme() != QLatin1String("https") && uri.scheme() != QLatin1String("http")))
        return {};
    const auto encoded = uri.toEncoded();
    return encoded.size() <= 2048 ? QString::fromLatin1(encoded) : QString();
}

QVariantList ndefRows(const QNdefMessage &message) {
    QVariantList rows;
    std::size_t bytes = 0;
    for(const auto &record:message) {
        const auto payload = record.payload();
        if(uke_qt_ndef_read_limit(rows.size(), bytes, payload.size())) {
            rows<<QVariantMap{{"title",i18n("Read limit")},{"value",i18n("Additional or oversized records were omitted")}};break;
        }
        bytes += payload.size();
        QString text,title,address;
        bool canCopyText = false;
        if(record.isRecordType<QNdefNfcTextRecord>()) {
            const std::unique_ptr<char, decltype(&uke_qt_text_drop)> decoded(
                uke_qt_ndef_text(reinterpret_cast<const std::uint8_t *>(payload.constData()), payload.size()), uke_qt_text_drop);
            if (!decoded) continue;
            title = i18n("Text");
            text = QJsonDocument::fromJson(QByteArray(decoded.get())).object().value("value").toString();
            canCopyText = !text.trimmed().isEmpty() && text.size() <= 2048;
        } else if(record.isRecordType<QNdefNfcUriRecord>()) {
            address = webAddress(payload);
            title = address.isEmpty() ? i18n("Address (display only)") : i18n("Web address");
            text = address.isEmpty() ? QNdefNfcUriRecord(record).uri().toString() : address;
        } else {title=i18n("Other NDEF record");text=i18n("Type %1 · %2 bytes",safe(record.type().left(64).toStdString()),payload.size());}
        QVariantMap row{{"title",title},{"value",safe(text.left(2048).toStdString())}};
        if (canCopyText)
            row.insert("canCopyText", true);
        if (!address.isEmpty())
            row.insert("webAddress", address);
        rows << row;
    }
    return rows;
}
NfcReader::NfcReader(bool simulation, QObject *parent, bool restricted)
    : QObject(parent), session_(uke_qt_nfc_new(simulation, restricted), uke_qt_nfc_drop),
      recordActionsEnabled_(!simulation && !restricted) {
    timeout_.setSingleShot(true);
    timeout_.setInterval(uke_qt_nfc_scan_timeout_ms());
    connect(&timeout_, &QTimer::timeout, this, [this] {
        complete(i18n("Reading timed out. Bring a supported tag closer and try again."));
    });
    report_ = {{"busy", false}, {"supported", false}, {"message", i18n("Check for a connected NFC reader before scanning.")}};
}

NfcReader::~NfcReader() {
    release();
}

void NfcReader::release() {
    uke_qt_nfc_stop_scan(session_.get());
    timeout_.stop();
    if (auto *target = target_.data()) {
        target_ = nullptr;
        QObject::disconnect(target, nullptr, this, nullptr);
        target->disconnect();
        target->deleteLater();
    }
    if (manager_)
        manager_->stopTargetDetection();
}

void NfcReader::complete(const QString &message) {
    release();
    report_.remove("webLinkToConfirm");
    report_["busy"] = false;
    report_["message"] = message;
    emit changed();
}

void NfcReader::completeRead(const QNdefMessage &message) {
    report_.remove("copied");
    report_["records"] = ndefRows(message);
    complete(message.isEmpty() ? i18n("The tag returned an empty NDEF message.") : i18n("NDEF records read."));
}

bool NfcReader::inspectReader() {
    cancelWebLink();
    const auto probe = uke_qt_nfc_probe(session_.get());
    if (probe == UkeQtNfcSimulated) {
        report_["message"] = i18n("Simulation does not access NFC hardware.");
        emit changed();
    }
    if (probe != UkeQtNfcReady)
        return false;

    if (manager_)
        manager_->deleteLater();
    auto *manager = new QNearFieldManager(this);
    manager_ = manager;
    connect(manager, &QNearFieldManager::targetDetected, this, [this, manager](QNearFieldTarget *target) {
        if (manager != manager_ || !uke_qt_nfc_accept_target(session_.get())) {
            target->deleteLater();
            return;
        }
        target_ = target;
        report_["tagType"] = int(target->type());
        if (!(target->accessMethods() & QNearFieldTarget::NdefAccess)) {
            complete(i18n("A tag was detected, but this reader cannot read its NDEF records."));
            return;
        }
        connect(target, &QNearFieldTarget::ndefMessageRead, this, [this, target](const QNdefMessage &message) {
            if (target_ != target)
                return;
            completeRead(message);
        });
        connect(target, &QNearFieldTarget::error, this, [this, target] {
            if (target_ == target)
                complete(i18n("The reader could not read this tag. Check its format and position."));
        });
        report_["message"] = i18n("Tag detected; reading NDEF records…");
        emit changed();
        if (target_ == target && !target->readNdefMessages().isValid())
            complete(i18n("The reader refused the NDEF read request."));
    });
    connect(manager, &QNearFieldManager::targetLost, this, [this, manager](QNearFieldTarget *target) {
        if (manager == manager_ && target_ == target)
            complete(i18n("The tag moved out of range before the read finished."));
    });
    const bool supported = manager->isSupported(QNearFieldTarget::NdefAccess);
    report_["supported"] = supported;
    report_["busy"] = false;
    report_["message"] = supported ? i18n("A compatible NFC reader is available.")
        : i18n("No compatible NFC reader is available. The built-in FM19511 is a tag, not a reader. Connect a supported USB NFC reader for NDEF reading.");
    emit changed();
    return supported;
}

void NfcReader::inspect() {
    inspectReader();
}

void NfcReader::startService() {
    const auto launch = uke_qt_nfc_service_start(session_.get());
    if (!launch.attempted)
        return;
    cancelWebLink();
    if (launch.fd < 0) {
        finishService(UkeQtNfcFailed);
        return;
    }
    serviceNotifier_ = std::make_unique<QSocketNotifier>(launch.fd, QSocketNotifier::Read, this);
    connect(serviceNotifier_.get(), &QSocketNotifier::activated, this, [this] {
        const auto result = uke_qt_nfc_service_take(session_.get());
        if (result == UkeQtNfcPending)
            return;
        auto *notifier = serviceNotifier_.release();
        notifier->setEnabled(false);
        notifier->disconnect(this);
        notifier->deleteLater();
        uke_qt_nfc_service_finish(session_.get());
        finishService(result);
    });
    report_["busy"] = true;
    report_["startingService"] = true;
    report_["message"] = i18n("Starting the distribution NFC reader service…");
    emit changed();
}

void NfcReader::finishService(UkeQtNfcServiceResult result) {
    report_["busy"] = false;
    report_["startingService"] = false;
    if (result == UkeQtNfcStarted) {
        inspect();
    } else {
        report_["message"] = i18n("The NFC reader service could not be started. Check administrator authorization and the neard service.");
        emit changed();
    }
}

void NfcReader::start() {
    if (!inspectReader() || !uke_qt_nfc_seek(session_.get(), report_.value("supported").toBool()))
        return;
    report_.remove("records");
    report_.remove("tagType");
    report_.remove("copied");
    report_["busy"] = true;
    report_["message"] = i18n("Hold an NDEF tag near the connected reader. Reading stops after 30 seconds.");
    timeout_.start();
    if (!manager_->startTargetDetection(QNearFieldTarget::NdefAccess)) {
        complete(i18n("Could not start NFC detection. Check the reader service and access permissions."));
        return;
    }
    emit changed();
}

void NfcReader::stop() {
    complete(i18n("NFC reading stopped."));
}

void NfcReader::clear() {
    release();
    report_.remove("records");
    report_.remove("tagType");
    report_.remove("webLinkToConfirm");
    report_.remove("copied");
    report_["busy"] = false;
    report_["message"] = i18n("Read content cleared.");
    emit changed();
}

bool NfcReader::reviewWebLink(int index) {
    cancelWebLink();
    if (!recordActionsEnabled_ || report_.value("busy").toBool())
        return false;
    const auto records = report_.value("records").toList();
    const auto address = records.value(index).toMap().value("webAddress").toString();
    if (address.isEmpty())
        return false;
    report_["webLinkToConfirm"] = address;
    emit changed();
    return true;
}

bool NfcReader::copyRecordText(int index, const QString &shownText) {
    const auto record = report_.value("records").toList().value(index).toMap();
    if (!record.value("canCopyText").toBool() || record.value("value").toString() != shownText)
        return false;
    return copyToClipboard(shownText);
}

bool NfcReader::copyReviewedWebLink() {
    return copyToClipboard(report_.value("webLinkToConfirm").toString());
}

bool NfcReader::copyToClipboard(const QString &text) {
    if (!recordActionsEnabled_ || report_.value("busy").toBool() || text.isEmpty())
        return false;
    auto *clipboard = QGuiApplication::clipboard();
    if (!clipboard)
        return false;
    clipboard->setText(text, QClipboard::Clipboard);
    report_.remove("webLinkToConfirm");
    report_["copied"] = true;
    emit changed();
    return true;
}

void NfcReader::confirmWebLink() {
    const auto address = report_.take("webLinkToConfirm").toString();
    if (address.isEmpty())
        return;
    const bool opened = QDesktopServices::openUrl(QUrl::fromEncoded(address.toLatin1(), QUrl::StrictMode));
    report_["message"] = opened ? i18n("Web address sent to the browser.") : i18n("Could not open the web address.");
    emit changed();
}

void NfcReader::cancelWebLink() {
    if (report_.remove("webLinkToConfirm"))
        emit changed();
}
}
