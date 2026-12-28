// SPDX-License-Identifier: MIT
#include "local-ai-session.hpp"

#include <KLocalizedString>
#include <QCryptographicHash>
#include <QDateTime>
#include <QDir>
#include <QFileInfo>
#include <QProcessEnvironment>
#include <QRegularExpression>
#include <QStandardPaths>
#include <csignal>
#include <sys/prctl.h>
#include <unistd.h>

namespace uq {
namespace {
constexpr auto launcher = "/usr/bin/uke-local-ai";

QVariantList modelTimingKey(const QFileInfo &file) {
  return {file.canonicalFilePath(), file.size(), file.lastModified(), file.metadataChangeTime()};
}

}

LocalAiSession::LocalAiSession(QObject *parent) : QObject(parent) {
  const pid_t owner = ::getpid();
  for (QProcess *process : {&server_, &client_}) {
    process->setUnixProcessParameters(QProcess::UnixProcessFlag::CreateNewSession |
                                      QProcess::UnixProcessFlag::DisableCoreDumps);
    process->setChildProcessModifier([owner] {
      if (::prctl(PR_SET_PDEATHSIG, SIGTERM) != 0 || ::getppid() != owner)
        ::_exit(125);
    });
    process->setStandardErrorFile(QProcess::nullDevice());
    connect(process, &QProcess::started, this, [this, process] {
      group(*process).attach(*process);
      if (phase_ == Phase::stopping)
        group(*process).send(*process, SIGTERM);
    });
    connect(process, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
      if (error == QProcess::FailedToStart) {
        if (phase_ == Phase::stopping)
          finishIfStopped();
        else
          stop(i18n("Could not start the local AI helper."));
      }
    });
  }
  connect(&server_, &QProcess::readyReadStandardOutput, this, &LocalAiSession::readLocation);
  connect(&server_, &QProcess::finished, this, [this] {
    if (phase_ == Phase::stopping)
      finishIfStopped();
    else if (busy())
      stop(i18n("The model stopped. Check the GGUF file and inference settings."));
  });
  connect(&client_, &QProcess::started, this, [this] {
    if (phase_ != Phase::generating)
      return;
    phaseClock_.start();
    const auto written = client_.write(prompt_);
    const auto size = prompt_.size();
    prompt_.clear();
    client_.closeWriteChannel();
    if (written != size)
      stop(i18n("Could not pass the prompt to the local model."));
  });
  connect(&client_, &QProcess::readyReadStandardOutput, this, &LocalAiSession::readAnswer);
  connect(&client_, &QProcess::finished, this, [this](int code, QProcess::ExitStatus status) {
    if (phase_ == Phase::stopping) {
      finishIfStopped();
    } else if (phase_ == Phase::generating) {
      readAnswer();
      if (phase_ == Phase::generating) {
        const bool complete = code == 0 && status == QProcess::NormalExit && !answer_.trimmed().isEmpty();
        if (complete)
          recordTiming();
        stop(complete ? QString() : i18n("No complete answer. Try a shorter prompt or a different model."));
      }
    }
  });

  probe_.setSingleShot(true);
  connect(&probe_, &QTimer::timeout, this, [this] {
    if (phase_ != Phase::loading || socketPath_.isEmpty()) return;
    health_.abort();
    health_.connectToServer(socketPath_);
    probeDelay_ = qMin(1050, probeDelay_ * 2);
    if (phase_ == Phase::loading) probe_.start(probeDelay_);
  });
  connect(&health_, &QLocalSocket::connected, this, [this] {
    if (phase_ != Phase::loading) { health_.abort(); return; }
    health_.write("GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
  });
  health_.setReadBufferSize(512);
  connect(&health_, &QLocalSocket::readyRead, this, &LocalAiSession::checkHealth);
  deadline_.setSingleShot(true);
  connect(&deadline_, &QTimer::timeout, this, [this] {
    if (phase_ == Phase::stopping) {
      clientGroup_.send(client_, SIGKILL);
      serverGroup_.send(server_, SIGKILL);
    } else if (busy()) {
      stop(i18n("The local model timed out."));
    }
  });
}

LocalAiSession::~LocalAiSession() {
  probe_.stop();
  deadline_.stop();
  health_.abort();
  for (QProcess *process : {&client_, &server_}) {
    disconnect(process, nullptr, this, nullptr);
    auto &owner = group(*process);
    if (process->state() == QProcess::Starting && process->waitForStarted(700)) owner.attach(*process);
    owner.send(*process, SIGTERM);
    if (process->state() == QProcess::Running) process->waitForFinished(700);
    owner.send(*process, SIGKILL);
    if (process->state() == QProcess::Running) process->waitForFinished(700);
  }
}

bool LocalAiSession::available() const {
  return ::geteuid() != 0 && QFileInfo(launcher).isExecutable() &&
         QFileInfo(QStringLiteral("/usr/bin/llama-server")).isExecutable();
}

bool LocalAiSession::vulkanAvailable() const {
  return QFileInfo(QStringLiteral("/usr/share/vulkan/icd.d/freedreno_icd.aarch64.json")).isReadable();
}

bool LocalAiSession::busy() const { return phase_ != Phase::idle; }

void LocalAiSession::run(const QUrl &model, const QString &prompt, bool vulkan,
                         int contextTokens, const QString &cacheFormat, const QString &gpuLayers) {
  if (busy() || !available() || (vulkan && !vulkanAvailable()))
    return;
  answer_.clear();
  const QFileInfo file(model.toLocalFile());
  if (!model.isLocalFile() || !model.host().isEmpty() || !file.isAbsolute() ||
      !file.isFile() || !file.isReadable() || file.suffix().compare(QStringLiteral("gguf"), Qt::CaseInsensitive) != 0) {
    message_ = i18n("Choose a readable GGUF file on this device.");
    emit changed();
    return;
  }
  const QByteArray encoded = prompt.toUtf8();
  if (prompt.trimmed().isEmpty() || encoded.size() > 8192 || encoded.contains('\0')) {
    message_ = i18n("Enter a prompt of up to 8 KiB.");
    emit changed();
    return;
  }

  bool validLayerCount = false;
  const int layerCount = gpuLayers.toInt(&validLayerCount);
  const bool validGpuLayers = gpuLayers.isEmpty() || (vulkan &&
      (gpuLayers == "auto" || gpuLayers == "all" ||
       (validLayerCount && layerCount >= 0 && QString::number(layerCount) == gpuLayers)));
  if (contextTokens <= 0 || !validGpuLayers ||
      (!cacheFormat.isEmpty() && cacheFormat != "f16" && cacheFormat != "q8_0")) {
    message_ = i18n("Choose a valid context size, cache format and GPU layer limit.");
    emit changed();
    return;
  }
  QStringList arguments{vulkan ? QStringLiteral("--vulkan") : QStringLiteral("--cpu"), file.absoluteFilePath()};
  if (contextTokens != 1024)
    arguments << "--ctx-size" << QString::number(contextTokens);
  if (!cacheFormat.isEmpty())
    arguments << "--kv-cache" << cacheFormat;
  if (!gpuLayers.isEmpty())
    arguments << "--gpu-layers" << gpuLayers;

  const QString runtime = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
  if (!runtime.isEmpty())
    runtime_ = std::make_unique<QTemporaryDir>(QDir(runtime).filePath(QStringLiteral("uke-ai-ui.XXXXXX")));
  if (!runtime_ || !runtime_->isValid()) {
    runtime_.reset();
    message_ = i18n("Could not create a private runtime directory.");
    emit changed();
    return;
  }

  auto environment = QProcessEnvironment::systemEnvironment();
  environment.insert(QStringLiteral("XDG_RUNTIME_DIR"), runtime_->path());
  server_.setProcessEnvironment(environment);
  client_.setProcessEnvironment(environment);
  const auto modelKey = modelTimingKey(file);
  const QVariantList requestKey{
      QCryptographicHash::hash(encoded, QCryptographicHash::Sha256), contextTokens, cacheFormat};
  if (timingModelKey_ != modelKey || timingRequestKey_ != requestKey) {
    timings_.clear();
    timingModelKey_ = modelKey;
    timingRequestKey_ = requestKey;
  }
  timingModelPath_ = file.absoluteFilePath();
  timingBackend_ = vulkan ? QStringLiteral("vulkan") : QStringLiteral("cpu");
  timingLayers_ = gpuLayers;
  firstResponseMs_ = -1;
  decoder_ = QStringDecoder(QStringDecoder::Utf8);
  prompt_ = encoded;
  phase_ = Phase::loading;
  message_ = i18n("Loading model…");
  deadline_.start(60000);
  phaseClock_.start();
  server_.start(QString::fromLatin1(launcher), arguments);
  emit changed();
}

void LocalAiSession::readLocation() {
  const auto data = server_.readAllStandardOutput();
  if (phase_ != Phase::loading || !socketPath_.isEmpty())
    return;
  location_ += data;
  if (location_.size() > 512) {
    stop(i18n("The local helper returned an invalid socket path."));
    return;
  }
  const auto newline = location_.indexOf('\n');
  if (newline < 0)
    return;
  const QString path = QString::fromUtf8(location_.first(newline));
  const QString prefix = runtime_->path() + '/';
  static const QRegularExpression suffix(QStringLiteral("\\Auke-ai\\.[A-Za-z0-9]{8}/api\\.sock\\z"));
  if (!path.startsWith(prefix) || !suffix.match(path.sliced(prefix.size())).hasMatch()) {
    stop(i18n("The local helper returned an invalid socket path."));
    return;
  }
  socketPath_ = path;
  location_.clear();
  probeDelay_ = 175;
  probe_.start(probeDelay_);
  health_.connectToServer(socketPath_);
}

void LocalAiSession::checkHealth() {
  if (phase_ != Phase::loading || !health_.canReadLine())
    return;
  const auto status = health_.readLine();
  health_.abort();
  if (!status.startsWith("HTTP/1.1 200 ") && !status.startsWith("HTTP/1.0 200 "))
    return;
  probe_.stop();
  loadMs_ = phaseClock_.elapsed();
  phaseClock_.invalidate();
  phase_ = Phase::generating;
  message_ = i18n("Generating answer…");
  deadline_.start(125000);
  client_.start(QString::fromLatin1(launcher), {QStringLiteral("chat"), socketPath_, QStringLiteral("--stream")});
  emit changed();
}

void LocalAiSession::readAnswer() {
  const auto data = client_.readAllStandardOutput();
  if (phase_ != Phase::generating || data.isEmpty())
    return;
  const QString text = decoder_(data);
  if (firstResponseMs_ < 0 && phaseClock_.isValid() && !text.trimmed().isEmpty())
    firstResponseMs_ = phaseClock_.elapsed();
  answer_ += text;
  if (answer_.size() > 262144)
    stop(i18n("The local model exceeded the response limit."));
  else
    emit changed();
}

void LocalAiSession::recordTiming() {
  if (firstResponseMs_ < 0 || modelTimingKey(QFileInfo(timingModelPath_)) != timingModelKey_)
    return;
  timings_.insert(timingBackend_, QVariantMap{
      {QStringLiteral("loadMs"), loadMs_},
      {QStringLiteral("firstResponseMs"), firstResponseMs_},
      {QStringLiteral("responseMs"), phaseClock_.elapsed()},
      {QStringLiteral("layers"), timingLayers_}});
}

void LocalAiSession::cancel() {
  if (busy() && phase_ != Phase::stopping)
    stop(i18n("Canceled."));
}

void LocalAiSession::reset() {
  answer_.clear();
  timings_.clear();
  timingModelKey_.clear();
  timingRequestKey_.clear();
  if (busy())
    stop({});
  else {
    message_.clear();
    emit changed();
  }
}

void LocalAiSession::stop(QString message) {
  probe_.stop();
  health_.abort();
  prompt_.clear();
  message_ = std::move(message);
  phase_ = Phase::stopping;
  deadline_.start(2500);
  for (QProcess *process : {&client_, &server_}) {
    if (process->state() != QProcess::NotRunning)
      group(*process).send(*process, SIGTERM);
  }
  finishIfStopped();
}

void LocalAiSession::finishIfStopped() {
  if (server_.state() == QProcess::NotRunning && client_.state() == QProcess::NotRunning) {
    for (QProcess *process : {&client_, &server_}) {
      group(*process).send(*process, SIGKILL);
      group(*process).release();
    }
    deadline_.stop();
    runtime_.reset();
    socketPath_.clear();
    location_.clear();
    phase_ = Phase::idle;
  }
  emit changed();
}

} // namespace uq
