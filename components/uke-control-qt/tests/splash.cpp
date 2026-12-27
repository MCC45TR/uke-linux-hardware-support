// SPDX-License-Identifier: MIT
#include "../src/splash-settings.hpp"
#include <QFileInfo>
#include <QJSValue>
#include <QQmlComponent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <memory>

class SplashTest final : public QObject {
    Q_OBJECT
public:
    Q_INVOKABLE QString i18nd(const QString &, const QString &text) { return text; }

private:
    static QQuickItem *key(QQuickItem *root, const QString &label) {
        if (root->property("text").toString() == label &&
            root->metaObject()->indexOfSignal("clicked()") >= 0) return root;
        for (auto *child : root->childItems()) {
            if (auto *found = key(child, label)) return found;
        }
        return nullptr;
    }

private slots:
    void protocol() {
        const QByteArray data = "profile=normal\nlogo=auto\naccent=blue\nbar=line\nmotion=1\nlarge=0\ncontrast=0\n"
                                "battery=0\nstages=1\npercent=1\nkernel=0\nslot=0\nerrors=1\nfade=1\n";
        uq::SplashSettings model(true, false);
        QCOMPARE(model.parse(data), model.preferences());
        QVERIFY(model.parse(data + "fade=1\n").isEmpty());
        QVERIFY(model.parse(data.left(data.size()-7)).isEmpty());
        QVERIFY(model.parse(QByteArray(data).replace("blue", "unknown")).isEmpty());
        QVERIFY(!model.writable());
        QVERIFY(!model.canRestart("recovery"));
        QVERIFY(!model.canRestart("bootloader"));
        QVERIFY(!model.canRestart("fastbootd"));
        model.restart("recovery");
        model.apply(model.preferences());
        QVERIFY(!model.busy());
    }

    void unavailableHelper() {
        if (QFileInfo(QStringLiteral("/usr/libexec/uke-splashctl")).isExecutable()) return;
        uq::SplashSettings model(false, true);
        model.refresh();
        QVERIFY(!model.busy());
        QVERIFY(!model.writable());
        QCOMPARE(model.message(), QStringLiteral("unavailable"));
        QVERIFY(model.result().isEmpty());
    }

    void panel() {
        uq::SplashSettings model(true, false);
        QQmlEngine engine;
        engine.rootContext()->setContextObject(this);
        QQmlComponent component(&engine, QUrl::fromLocalFile(QStringLiteral(UKE_SPLASH_PANEL)));
        QVERIFY2(component.isReady(), qPrintable(component.errorString()));
        QQuickWindow window;
        std::unique_ptr<QObject> panel(component.createWithInitialProperties({
            {"controller", QVariant::fromValue(static_cast<QObject *>(&model))}
        }));
        QVERIFY2(panel, qPrintable(component.errorString()));
        auto *item = qobject_cast<QQuickItem *>(panel.get());
        QVERIFY(item);
        window.resize(360, 720);
        item->setParentItem(window.contentItem());
        item->setWidth(360);
        window.show();
        QTRY_VERIFY(item->implicitHeight() > 500);
        const auto save = item->findChild<QObject *>("saveSplash");
        QVERIFY(save);
        QVERIFY(!save->property("enabled").toBool());
        QVERIFY(QMetaObject::invokeMethod(item, "choose", Q_ARG(QVariant, "profile"), Q_ARG(QVariant, "technical")));
        QVERIFY(item->property("dirty").toBool());
        QVERIFY(!save->property("enabled").toBool());
        auto *preview = item->findChild<QObject *>("sampleTitle");
        QVERIFY(preview);
        auto *logo = item->findChild<QQuickItem *>("pocoWordmark");
        auto *meter = item->findChild<QQuickItem *>("splashMeter");
        QVERIFY(logo && meter);
        QTRY_COMPARE(logo->property("status").toInt(), 1); // Image.Ready
        QCOMPARE(meter->property("span").toDouble(), 0.64);
        item->setProperty("sample", 0);
        QTRY_VERIFY(meter->property("phase").toDouble() > 0);
        item->setProperty("sample", 1);
        QVERIFY(preview->property("text").toString().contains("64%"));
        item->setProperty("sample", 2);
        QVERIFY(!preview->property("text").toString().contains("64%"));
        const auto draft = item->property("draft").value<QJSValue>().toVariant().toMap();
        QCOMPARE(draft.size(), 14);
        item->setProperty("sample", 4);
        QVERIFY(!meter->isVisible());
        auto *tap = item->findChild<QQuickItem *>("demoTap");
        auto *undo = item->findChild<QQuickItem *>("demoDelete");
        auto *detail = item->findChild<QQuickItem *>("demoDetail");
        auto *mask = item->findChild<QQuickItem *>("demoMask");
        QVERIFY(tap && undo && detail && mask);
        auto *pad = item->findChild<QQuickItem *>("demoKeys");
        QVERIFY(pad);
        QTRY_VERIFY(pad->width() > 0 && pad->width() < 360 && pad->property("interactive").toBool());
        QTRY_VERIFY(key(pad, QStringLiteral("ğ")));
        QVERIFY(key(pad, QStringLiteral("ğ"))->width() >= 48);
        window.resize(920, 900);
        item->setWidth(920);
        QTRY_VERIFY(pad->width() >= 800 && !pad->property("interactive").toBool());
        QTRY_VERIFY(tap->isVisible() && tap->height() >= 48);
        QVERIFY(detail->property("text").toString().contains("only counts taps"));
        QTRY_VERIFY(tap->mapToScene(tap->boundingRect().center()).y() > 200);
        const QPoint point = tap->mapToScene(tap->boundingRect().center()).toPoint();
        QVERIFY(window.size().width() > point.x() && window.size().height() > point.y());
        auto *touch = QTest::createTouchDevice();
        QTest::touchEvent(&window, touch).press(0, point, &window);
        QTest::touchEvent(&window, touch).release(0, point, &window);
        QTRY_COMPARE(item->property("taps").toInt(), 1);
        const auto press = [pad](const QString &label) {
            auto *button = key(pad, label);
            return button && QMetaObject::invokeMethod(button, "clicked");
        };
        QVERIFY(press(QStringLiteral("ğ")));
        QVERIFY(press(QStringLiteral("ABC")));
        QVERIFY(press(QStringLiteral("İ")));
        QVERIFY(press(QStringLiteral("#+=")));
        QVERIFY(press(QStringLiteral("₺")));
        QVERIFY(press(QStringLiteral("&")));
        QCOMPARE(item->property("taps").toInt(), 5);
        QVERIFY(press(QStringLiteral("abc")));
        QCOMPARE(item->property("keyPage").toInt(), 0);
        QVERIFY(press(QStringLiteral("ABC")));
        QVERIFY(press(QStringLiteral("OK")));
        QCOMPARE(item->property("taps").toInt(), 0);
        QCOMPARE(item->property("keyPage").toInt(), 0);
        QVERIFY(press(QStringLiteral("#+=")));
        QVERIFY(press(QStringLiteral("~")));
        QVERIFY(press(QStringLiteral("×")));
        QCOMPARE(item->property("taps").toInt(), 0);
        QCOMPARE(item->property("keyPage").toInt(), 0);
        QVERIFY(press(QStringLiteral("<-")));
        QCOMPARE(item->property("taps").toInt(), 0);
        for (int n = 0; n < 15; ++n) QVERIFY(QMetaObject::invokeMethod(tap, "clicked"));
        QCOMPARE(item->property("taps").toInt(), 12);
        QCOMPARE(mask->property("text").toString(), QStringLiteral("●").repeated(12));
        QVERIFY(QMetaObject::invokeMethod(undo, "clicked"));
        QCOMPARE(item->property("taps").toInt(), 11);
        item->setProperty("sample", 5);
        QCOMPARE(item->property("taps").toInt(), 0);
        QVERIFY(!tap->isVisible());
        QVERIFY(detail->property("text").toString().contains("2 minutes"));
        item->setProperty("sample", 6);
        QVERIFY(preview->property("text").toString().contains("overheating"));
        QVERIFY(!detail->property("text").toString().contains("minutes"));
        QVERIFY(!model.busy());
        QCOMPARE(item->property("draft").value<QJSValue>().toVariant().toMap(), draft);
    }
};
QTEST_MAIN(SplashTest)
#include "splash.moc"
