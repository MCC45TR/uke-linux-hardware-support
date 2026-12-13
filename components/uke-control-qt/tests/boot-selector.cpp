// SPDX-License-Identifier: MIT
#include "../src/boot-selector-settings.hpp"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <memory>

class MockSettings : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap preferences READ snapshot NOTIFY changed)
    Q_PROPERTY(bool busy MEMBER busy NOTIFY changed)
    Q_PROPERTY(QString message MEMBER message NOTIFY changed)
public:
    QVariantMap preferences;
    QVariantMap snapshot() const { return preferences; }
    bool busy = false;
    QString message;
    QString appliedMode;
    Q_INVOKABLE QString i18n(const QString &text) { return text; }
    Q_INVOKABLE void apply(const QString &mode, const QString &, int, bool, const QString &) {
        appliedMode = mode;
    }
signals:
    void changed();
};

class BootSelectorTest : public QObject {
    Q_OBJECT
    const QByteArray bootId = "f1d24775-385b-40a1-a8a5-0ec3f5036cfa";
    QByteArray status() const {
        return "uke-boot-selector-v1\n6d30d115-e151-47ab-9fde-1d043eda6566\n" +
            bootId + "\nmenu\nfedora\n5\n0\nandroid\n42\n";
    }

private slots:
    void validatesActivePublication() {
        const auto config = uq::parseBootSelectorStatus(status(), bootId);
        QCOMPARE(config.value("preferred").toString(), QStringLiteral("fedora"));
        QCOMPARE(config.value("timeout").toInt(), 5);
        QCOMPARE(config.value("generation").toString(), QStringLiteral("42"));
        QVERIFY(uq::parseBootSelectorStatus({}, bootId).isEmpty());
        QVERIFY(uq::parseBootSelectorStatus(status(), QByteArray(36, 'a')).isEmpty());
        QVERIFY(uq::parseBootSelectorStatus(status().replace("\n5\n", "\n61\n"), bootId).isEmpty());
        QVERIFY(uq::parseBootSelectorStatus(status().replace("\n42\n", "\n0\n"), bootId).isEmpty());
        QVERIFY(uq::parseBootSelectorStatus(status().append("extra\n"), bootId).isEmpty());
    }

    void sharedBootPanel() {
        MockSettings mock;
        QQmlEngine engine;
        engine.rootContext()->setContextObject(&mock);
        engine.rootContext()->setContextProperty("themeIcons", QVariantMap{
            {QStringLiteral("names"), QVariantMap{{QStringLiteral("dialog-ok"), QStringLiteral("dialog-ok")}}}});
        QQmlComponent component(&engine, QUrl::fromLocalFile(QStringLiteral(UKE_BOOT_SELECTOR_PANEL)));
        QVERIFY2(component.isReady(), qPrintable(component.errorString()));
        std::unique_ptr<QObject> panel(component.createWithInitialProperties(
            {{QStringLiteral("controller"), QVariant::fromValue(static_cast<QObject *>(&mock))}, {QStringLiteral("readOnly"), false}}));
        QVERIFY2(panel, qPrintable(component.errorString()));
        QQuickWindow window;
        window.resize(800, 600);
        auto *item = qobject_cast<QQuickItem *>(panel.get());
        QVERIFY(item);
        item->setParentItem(window.contentItem());
        item->setWidth(600);
        window.show();
        QCOMPARE(panel->property("visible").toBool(), false);
        mock.preferences = uq::parseBootSelectorStatus(status(), bootId);
        emit mock.changed();
        QTRY_VERIFY(panel->property("visible").toBool());
        const auto apply = panel->findChild<QObject *>(QStringLiteral("applySharedBootSettings"));
        QVERIFY(apply);
        QCOMPARE(apply->property("enabled").toBool(), false);
        QVERIFY(panel->setProperty("mode", QStringLiteral("cover")));
        QTRY_VERIFY(apply->property("enabled").toBool());
        QVERIFY(QMetaObject::invokeMethod(apply, "clicked"));
        QCOMPARE(mock.appliedMode, QStringLiteral("cover"));
        QVERIFY(panel->setProperty("readOnly", true));
        QTRY_VERIFY(!apply->property("enabled").toBool());
    }
};

QTEST_MAIN(BootSelectorTest)
#include "boot-selector.moc"
