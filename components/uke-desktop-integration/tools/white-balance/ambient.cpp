// SPDX-License-Identifier: MIT
#include "display.hpp"
#include "profile.hpp"

#include <QApplication>
#include <QDBusInterface>
#include <QDBusReply>
#include <QDialog>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFileDialog>
#include <QFileInfo>
#include <QLabel>
#include <QProcess>
#include <QProcessEnvironment>
#include <QPushButton>
#include <QRegularExpression>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTimer>
#include <QVBoxLayout>

#include <algorithm>
#include <cmath>
#include <memory>
#include <optional>

namespace white_balance {
namespace {

constexpr int sampleInterval = 10000;
constexpr int sampleTimeout = 6000;
constexpr int staleAfter = 25000;
constexpr qint64 maximumProfileSize = 8 * 1024 * 1024;

struct Cct {
    qulonglong ticks;
    double value;
};

std::optional<Cct> colorSample(const QString &report)
{
    static const QRegularExpression pattern(QStringLiteral(
        R"(\Acct_front timestamp_ticks=([0-9]+) status=3 units=unverified data=([0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?)\z)"));
    const auto match = pattern.match(report.trimmed());
    if (!match.hasMatch())
        return std::nullopt;
    bool timeOk = false, valueOk = false;
    const auto time = match.capturedView(1).toULongLong(&timeOk);
    const double value = match.capturedView(2).toDouble(&valueOk);
    if (!timeOk || !time || !valueOk || !std::isnormal(value) || value <= 0.0)
        return std::nullopt;
    return Cct{time, value};
}

// Compare values from the same sensor with the value captured under the reference light.
// No absolute Kelvin interpretation is required. A factor of two reaches the limit.
double relativeShift(double sample, double reference)
{
    const double deviation = std::clamp((std::log(sample) - std::log(reference)) / std::log(2.0), -1.0, 1.0);
    constexpr double deadband = 0.04;
    return std::copysign(std::max(0.0, std::abs(deviation) - deadband) / (1.0 - deadband), deviation);
}

bool sameSelection(const Output &a, const Output &b)
{
    return a.sdrReady && b.sdrReady && a.source == b.source && a.profile == b.profile &&
           a.preferAccuracy == b.preferAccuracy;
}

bool screenUnlocked()
{
    QDBusInterface saver(QStringLiteral("org.freedesktop.ScreenSaver"), QStringLiteral("/ScreenSaver"),
                        QStringLiteral("org.freedesktop.ScreenSaver"));
    saver.setTimeout(1000);
    const QDBusReply<bool> locked = saver.call(QStringLiteral("GetActive"));
    return locked.isValid() && !locked.value();
}

bool nightLightOff()
{
    QDBusInterface night(QStringLiteral("org.kde.KWin"), QStringLiteral("/org/kde/KWin/NightLight"),
                        QStringLiteral("org.kde.KWin.NightLight"));
    night.setTimeout(1000);
    const QVariant enabled = night.property("enabled");
    const QVariant running = night.property("running");
    const QVariant temperature = night.property("currentTemperature");
    return enabled.isValid() && running.isValid() && !enabled.toBool() && !running.toBool() &&
           temperature.toUInt() == 6500;
}

class AmbientWindow : public QDialog {
public:
    explicit AmbientWindow(const QString &initialProfile)
    {
        setWindowTitle(local("O82 Ambient White Balance", "O82 Ortama Uyumlu Beyaz Ayarı"));
        setWindowFlags(windowFlags() | Qt::WindowMinimizeButtonHint);
        auto *layout = new QVBoxLayout(this);
        auto *hint = new QLabel(local(
            "Start under the same light you used to match the white card. Minimize this window to keep adapting.",
            "Beyaz kartı eşlediğin ışık altında başlat. Uyumun sürmesi için pencereyi küçültebilirsin."), this);
        hint->setWordWrap(true);
        layout->addWidget(hint);
        choose_ = new QPushButton(local("Choose calibration ICC…", "Kalibrasyon ICC dosyasını seç…"), this);
        layout->addWidget(choose_);
        profileName_ = new QLabel(this);
        profileName_->setTextFormat(Qt::PlainText);
        profileName_->setWordWrap(true);
        layout->addWidget(profileName_);
        start_ = new QPushButton(this);
        layout->addWidget(start_);
        status_ = new QLabel(this);
        status_->setWordWrap(true);
        status_->setTextFormat(Qt::PlainText);
        layout->addWidget(status_);
        resize(430, 190);

        const auto download = QStandardPaths::writableLocation(QStandardPaths::DownloadLocation);
        const auto defaultProfile = QDir(download).filePath(QStringLiteral("uke-o82-white-balance.icc"));
        if (!initialProfile.isEmpty())
            path_ = QFileInfo(initialProfile).absoluteFilePath();
        else if (QFileInfo(defaultProfile).isFile())
            path_ = defaultProfile;
        refreshButtons();
        connect(choose_, &QPushButton::clicked, this, [this, download] {
            const auto path = QFileDialog::getOpenFileName(this, choose_->text(), path_.isEmpty() ? download : path_,
                                                          local("ICC profiles (*.icc *.icm)", "ICC profilleri (*.icc *.icm)"));
            if (!path.isEmpty()) {
                path_ = path;
                status_->clear();
                refreshButtons();
            }
        });
        connect(start_, &QPushButton::clicked, this, [this] {
            if (directory_)
                stop(local("Adaptation stopped.", "Ortam uyarlaması durdu."));
            else
                start();
        });

        auto env = QProcessEnvironment::systemEnvironment();
        env.insert(QStringLiteral("LC_ALL"), QStringLiteral("C.UTF-8"));
        sample_.setProcessEnvironment(env);
        sample_.setStandardErrorFile(QProcess::nullDevice());
        deadline_.setSingleShot(true);
        connect(&deadline_, &QTimer::timeout, this, [this] { sample_.kill(); });
        connect(&sample_, &QProcess::finished, this, &AmbientWindow::sampleReady);
        connect(&sample_, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
            if (directory_ && error == QProcess::FailedToStart)
                sampleReady(-1, QProcess::CrashExit);
        });
        poll_.setInterval(sampleInterval);
        connect(&poll_, &QTimer::timeout, this, &AmbientWindow::requestSample);
    }

    ~AmbientWindow() override { stop({}); }

private:
    void refreshButtons()
    {
        const bool running = static_cast<bool>(directory_);
        choose_->setEnabled(!running);
        start_->setEnabled(running || !path_.isEmpty());
        start_->setText(running ? local("Stop", "Durdur") : local("Start adapting", "Uyarlamayı başlat"));
        profileName_->setText(path_.isEmpty() ? local("Select the ICC saved after matching the white card.",
                                                     "Beyaz kartı eşledikten sonra kaydettiğin ICC’yi seç.")
                                              : QFileInfo(path_).fileName());
    }

    void start()
    {
        const auto prior = currentOutput();
        if (!supportedPanel() || !prior.sdrReady ||
            !((prior.source == "sRGB" && prior.profile == "none") ||
              (prior.source == "ICC" && QFileInfo(prior.profile).isFile()))) {
            status_->setText(local("The internal O82 output needs an SDR sRGB or ICC selection.",
                                   "Dahili O82 ekranında SDR sRGB veya ICC seçimi gerekiyor."));
            return;
        }
        if (!nightLightOff()) {
            status_->setText(local("Turn off Night Light in Plasma before starting adaptation.",
                                   "Uyarlamayı başlatmadan önce Plasma’da Gece Işığı’nı kapat."));
            return;
        }
        QFile profile(path_);
        if (!QFileInfo(path_).isFile() || !profile.open(QIODevice::ReadOnly) || profile.size() <= 0 ||
            profile.size() > maximumProfileSize) {
            status_->setText(local("Could not read the selected ICC.", "Seçilen ICC okunamadı."));
            return;
        }
        const auto source = profile.read(maximumProfileSize + 1);
        if (source.size() > maximumProfileSize || ambientProfile(source, 0.0).isEmpty()) {
            status_->setText(local("Choose a valid white balance ICC with calibration curves.",
                                   "Kalibrasyon eğrileri olan geçerli bir beyaz ayarı ICC’si seç."));
            return;
        }
        auto directory = std::make_unique<QTemporaryDir>(
            QDir(QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation))
                .filePath(QStringLiteral("uke-o82-ambient-XXXXXX")));
        if (!directory->isValid()) {
            status_->setText(local("Could not open a private runtime directory.", "Özel çalışma klasörü açılamadı."));
            return;
        }
        source_ = source;
        previous_ = prior;
        directory_ = std::move(directory);
        reference_ = 0.0;
        shift_ = applied_ = 0.0;
        ticks_ = sequence_ = 0;
        lastSample_.invalidate();
        refreshButtons();
        status_->setText(local("Reading the reference light…", "Referans ışık okunuyor…"));
        poll_.start();
        requestSample();
    }

    void requestSample()
    {
        if (sample_.state() != QProcess::NotRunning)
            return;
        if (!screenUnlocked()) {
            status_->setText(local("Waiting for the screen to unlock.", "Ekranın kilidinin açılması bekleniyor."));
            return;
        }
        if (!supportedPanel() || !nightLightOff()) {
            stop(local("Adaptation stopped because the display color mode changed.",
                       "Ekranın renk modu değiştiği için uyarlama durdu."));
            return;
        }
        sample_.start(QStringLiteral("/usr/bin/uke-control"),
                      {QStringLiteral("test"), QStringLiteral("sample"), QStringLiteral("cct_front")});
        deadline_.start(sampleTimeout);
    }

    void sampleReady(int code, QProcess::ExitStatus exit)
    {
        deadline_.stop();
        const auto data = sample_.readAllStandardOutput();
        if (!directory_ || !screenUnlocked())
            return;
        const auto state = currentOutput();
        const bool owns = live_.isEmpty() ? sameSelection(state, previous_) :
                          state.sdrReady && state.source == "ICC" && state.profile == live_ && state.preferAccuracy;
        if (!owns) {
            stop(local("Adaptation stopped because the display color mode changed.",
                       "Ekranın renk modu değiştiği için uyarlama durdu."));
            return;
        }
        const auto sample = code == 0 && exit == QProcess::NormalExit && data.size() <= 4096
                                ? colorSample(QString::fromUtf8(data)) : std::nullopt;
        if (!sample || sample->ticks <= ticks_) {
            if (lastSample_.isValid() && lastSample_.hasExpired(staleAfter) && applied_ != 0.0) {
                shift_ = 0.0;
                if (!apply(0.0))
                    return;
            }
            status_->setText(local("Waiting for a reliable light reading.", "Güvenilir ışık ölçümü bekleniyor."));
            return;
        }
        const bool first = reference_ == 0.0;
        if (first)
            reference_ = sample->value;
        ticks_ = sample->ticks;
        lastSample_.start();
        const double target = relativeShift(sample->value, reference_);
        shift_ += 0.4 * (target - shift_);
        if (target == 0.0 && std::abs(shift_) < 0.08)
            shift_ = 0.0;
        if ((first || std::abs(shift_ - applied_) >= 0.08 || (shift_ == 0.0 && applied_ != 0.0)) && !apply(shift_))
            return;
        status_->setText(applied_ < 0.0 ? local("Adapting to warmer light.", "Daha sıcak ışığa uyarlanıyor.") :
                         applied_ > 0.0 ? local("Adapting to cooler light.", "Daha soğuk ışığa uyarlanıyor.") :
                                          local("Using the reference white balance.", "Referans beyaz ayarı kullanılıyor."));
    }

    bool apply(double shift)
    {
        if (!supportedPanel() || !nightLightOff()) {
            stop(local("Adaptation stopped because the display color mode changed.",
                       "Ekranın renk modu değiştiği için uyarlama durdu."));
            return false;
        }
        const auto next = directory_->filePath(QStringLiteral("white-%1.icc").arg(++sequence_));
        QString error;
        if (!writePrivate(next, ambientProfile(source_, shift), &error)) {
            stop(local("Could not create the ambient ICC.", "Ortam uyarlaması için ICC oluşturulamadı."));
            return false;
        }
        pending_ = next;
        if (!setIcc(next, true)) {
            stop(local("KWin did not confirm the ambient ICC.", "KWin ortam ICC’sini doğrulamadı."));
            return false;
        }
        if (!live_.isEmpty())
            QFile::remove(live_);
        live_ = next;
        pending_.clear();
        applied_ = shift;
        return true;
    }

    void stop(const QString &message)
    {
        if (!directory_)
            return;
        poll_.stop();
        deadline_.stop();
        const auto state = currentOutput();
        const bool selected = (!live_.isEmpty() && state.profile == live_) ||
                              (!pending_.isEmpty() && state.profile == pending_);
        bool restored = true;
        if (selected && state.sdrReady && state.source == "ICC" && state.preferAccuracy) {
            if (previous_.source == "ICC")
                restored = setIcc(previous_.profile, previous_.preferAccuracy);
            else
                restored = setSrgb(previous_.preferAccuracy);
        } else if (selected || ((!live_.isEmpty() || !pending_.isEmpty()) && state.profile.isEmpty())) {
            restored = false;
        }
        if (!restored)
            directory_->setAutoRemove(false);
        directory_.reset();
        if (sample_.state() != QProcess::NotRunning) {
            sample_.kill();
            sample_.waitForFinished(1000);
        }
        live_.clear();
        pending_.clear();
        source_.clear();
        status_->setText(restored ? message : local("KWin could not verify the previous profile. The current ICC was retained.",
                                                    "KWin önceki profili doğrulayamadı. Geçerli ICC korundu."));
        refreshButtons();
    }

    QPushButton *choose_;
    QPushButton *start_;
    QLabel *profileName_;
    QLabel *status_;
    QString path_;
    QByteArray source_;
    QString live_;
    QString pending_;
    Output previous_;
    std::unique_ptr<QTemporaryDir> directory_;
    QProcess sample_;
    QTimer poll_;
    QTimer deadline_;
    QElapsedTimer lastSample_;
    double reference_ = 0.0;
    double shift_ = 0.0;
    double applied_ = 0.0;
    qulonglong ticks_ = 0;
    qulonglong sequence_ = 0;
};

}

int runAmbient(const QString &initialProfile)
{
    AmbientWindow window(initialProfile);
    // exec keeps the controller alive when its window is minimized.
    window.exec();
    return 0;
}

bool ambientSelfTest()
{
    const auto sample = colorSample(QStringLiteral("cct_front timestamp_ticks=21878325433 status=3 units=unverified data=8.3e+3 \n"));
    return sample && sample->ticks == 21878325433ULL && sample->value == 8300.0 &&
           !colorSample(QStringLiteral("cct_front timestamp_ticks=20 status=2 units=unverified data=7100")) &&
           !colorSample(QStringLiteral("cct_front timestamp_ticks=20 status=3 units=unverified data=0")) &&
           !colorSample(QStringLiteral("cct_front timestamp_ticks=20 status=3 units=unverified data=7100 123")) &&
           !colorSample(QStringLiteral("cct_front timestamp_ticks=0 status=3 units=unverified data=7100")) &&
           relativeShift(1.0, 1.0) == 0.0 && relativeShift(1.01, 1.0) == 0.0 &&
           relativeShift(0.25, 1.0) == -1.0 && relativeShift(4.0, 1.0) == 1.0 &&
           relativeShift(0.8, 1.0) < 0.0 && relativeShift(1.25, 1.0) > 0.0;
}

}
