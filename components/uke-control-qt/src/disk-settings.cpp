// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include <KLocalizedString>
#include <QFileInfo>
#include <QSysInfo>

namespace uq {
QVariantMap Settings::diskEncryption() const {
    const auto dir = QStringLiteral("/usr/libexec/senemos-uke/") + QSysInfo::kernelVersion();
    const bool supported = !fixture_.enabled && !restricted_ &&
        QFileInfo(dir + "/root-setup").isExecutable() && QFileInfo::exists("/dev/uke-hwkm-luks");
    return {{"supported", supported}, {"busy", diskBusy_}, {"result", diskResult_},
            {"setup", qEnvironmentVariableIsSet("UKE_FIRST_DISK_SETUP")}};
}

void Settings::convertRoot(bool encrypt, const QString &password, bool confirmed) {
    if (!confirmed || diskBusy_ || !topic_ || topic_->id != "storage" ||
        !diskEncryption().value("supported").toBool() || errors_.contains("overview.storage")) return;
    int roots = 0;
    for (const auto &entry : storagePartitions_) {
        const auto row = entry.toMap();
        if (!row.value("root").toBool()) continue;
        if (row.value("encrypted").toBool() == encrypt ||
            (encrypt && row.value("filesystem").toString() != "ext4")) return;
        ++roots;
    }
    if (roots != 1 || password.size() < (encrypt ? 12 : 6) || password.size() > 512 || password.contains(QChar::Null)) return;
    diskBusy_ = true;
    diskResult_.clear();
    auto *job = new QProcess(this);
    job->setStandardErrorFile(QProcess::nullDevice());
    job->setStandardOutputFile(QProcess::nullDevice());
    const auto finish = [this, job](int code) {
        job->deleteLater();
        diskBusy_ = false;
        switch (code) {
        case 0: diskResult_ = i18n("Restarting for offline conversion. Keep power connected."); break;
        case 70: diskResult_ = i18n("Both boot slots need compatible kernels and an approved active slot."); break;
        case 71: diskResult_ = i18n("Connect power and charge to at least 80%."); break;
        case 72: diskResult_ = i18n("Connect one writable ext4 USB drive labeled UKE_RECOVERY."); break;
        case 74: diskResult_ = i18n("Close applications to free memory and try again."); break;
        case 75: diskResult_ = i18n("The password could not be verified."); break;
        case 126: diskResult_ = i18n("Authorization canceled."); break;
        default: diskResult_ = i18n("Conversion could not start. Check the selected root, backup and available space.");
        }
        emit changed();
    };
    connect(job, &QProcess::finished, this, [finish](int code, QProcess::ExitStatus status) {
        finish(status == QProcess::NormalExit ? code : 1);
    });
    connect(job, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) finish(1);
    });
    job->start("/usr/bin/pkexec", {"--disable-internal-agent", "/usr/libexec/uke-control-qt/root-encryption",
                                    encrypt ? "encrypt" : "decrypt"});
    QByteArray bytes = password.toUtf8();
    job->write(bytes.constData(), bytes.size());
    bytes.fill('\0');
    job->closeWriteChannel();
    emit changed();
}
}
