// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include <KLocalizedString>
#include <QDate>
#include <QFile>
#include "changelog-policy.hpp"
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <memory>

namespace uq {
namespace {
constexpr qsizetype maxChangelogBytes = 128 * 1024;

// Release text shares one context, separate from commands and settings labels.
QString releaseText(const QString &source) {
  return i18nc("release note", source.toUtf8().constData());
}

QVariantMap readChangelog(const QByteArray &bytes) {
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> parsed(
      uke_qt_read_changelog(reinterpret_cast<const std::uint8_t *>(bytes.constData()), bytes.size()),
      uke_qt_text_drop);
  if (!parsed) return {};
  const auto report = QJsonDocument::fromJson(QByteArray(parsed.get())).object();
  QVariantMap result;
  for (const auto *section : {"entries", "kernel_releases"}) {
    QVariantList cards;
    const auto entries = report.value(QLatin1StringView(section)).toArray();
    for (const auto &entry : entries) {
      auto card = entry.toObject().toVariantMap();
      const auto date = QDate::fromString(card.take("date").toString(), Qt::ISODate);
      const auto version = card.value("version").toString();
      QStringList source{card.value("title").toString()};
      card["title"] = releaseText(source.first());
      auto rows = card.value("rows").toList();
      for (auto &item : rows) {
        auto row = item.toMap();
        source.append(row.value("title").toString());
        row["title"] = releaseText(source.last());
        item = row;
      }
      card["sourceText"] = source.join(' ');
      card["rows"] = rows;
      card["message"] = i18n("%1 · %2", version, QLocale().toString(date, QLocale::ShortFormat));
      cards << card;
    }
    result.insert(QString::fromLatin1(section), cards);
  }
  return result;
}
}

void Settings::loadChangelog() {
  if (changelogReply_) return;
  if (changelog_.value("entries").toList().isEmpty()) {
    QFile shipped(":/uke-control-qt/changelog/index.json");
    if (shipped.open(QIODevice::ReadOnly)) {
      const auto local=readChangelog(shipped.read(maxChangelogBytes));
      for (auto it=local.cbegin();it!=local.cend();++it) changelog_.insert(it.key(),it.value());
    }
  }
  if (fixture_.enabled || changelogOnline_) { emit changelogChanged(); return; }
  if (!changelogNetwork_) changelogNetwork_=new QNetworkAccessManager(this);
  QNetworkRequest request(QUrl("https://raw.githubusercontent.com/MCC45TR/uke-linux-hardware-support/control-changelog/uke-control-qt/changelog/index.json"));
  request.setAttribute(QNetworkRequest::RedirectPolicyAttribute,QNetworkRequest::SameOriginRedirectPolicy);
  request.setTransferTimeout(7500);
  auto *reply=changelogNetwork_->get(request);
  reply->setReadBufferSize(maxChangelogBytes+1);
  changelogReply_=reply;
  auto bytes=std::make_shared<QByteArray>();
  const auto collect=[reply,bytes] {
    bytes->append(reply->read(maxChangelogBytes + 1 - bytes->size()));
    if (bytes->size()>maxChangelogBytes) reply->abort();
  };
  connect(reply,&QNetworkReply::readyRead,this,collect);
  connect(reply,&QNetworkReply::finished,this,[this,reply,bytes,collect] {
    changelogReply_=nullptr;
    if (reply->error()==QNetworkReply::NoError) {
      collect();
      const auto remote=bytes->size()<=maxChangelogBytes ? readChangelog(*bytes) : QVariantMap{};
      for (const auto *key : {"entries", "kernel_releases"}) {
        const auto candidate = remote.value(key).toList();
        if (!uq::changelog::coversHistory(candidate, changelog_.value(key).toList())) continue;
        changelog_[key] = candidate;
        if (QLatin1StringView(key) == QLatin1StringView("entries")) changelogOnline_ = true;
      }
    }
    changelog_["message"]=changelogOnline_ ? QString() : i18n("Showing the release notes included with Uke Control.");
    reply->deleteLater();
    emit changelogChanged();
  });
  emit changelogChanged();
}
} // namespace uq
