// SPDX-License-Identifier: MIT
// Run with a private XDG_CONFIG_HOME, Qt Quick OpenGL and the qml directory as argv[1].
#include "qt_lease.h"
#include <QGuiApplication>
#include <QQmlEngine>
#include <QTemporaryDir>
#include <QQmlComponent>

int main(int argc, char **argv) {
    if (argc != 2) return 1;
    qputenv("QML_NO_TOUCH_COMPRESSION", "1");
    QGuiApplication app(argc,argv);
    app.setOrganizationName("UkeSceneTest");
    QTemporaryDir privateCache;
    if (!privateCache.isValid()) return 11;
    qputenv("XDG_CACHE_HOME",privateCache.path().toUtf8());
    const auto input = privateCache.filePath("wallpaper.png");
    QImage source(720,480,QImage::Format_RGB32);
    source.fill(QColor("#0f42b6"));
    if (!source.save(input)) return 11;
    const auto url = uke::panelWallpaper(input, false);
    const auto cached = QUrl(url).toLocalFile();
    if (!QFileInfo::exists(cached) || QImage(cached).size() != QSize(240,160)) return 12;
    const auto time = QFileInfo(cached).lastModified();
    if (uke::panelWallpaper(input, false) != url || QFileInfo(cached).lastModified() != time) return 13;
    if (!source.scaled(450,300).save(input) || uke::panelWallpaper(input, false) == url) return 14;
    if (!uke::panelWallpaper("https://invalid.example/image", false).isEmpty()) return 15;
    qWarning() << "Wallpaper cache reused and refreshed";
    QQmlEngine engine;
    QQmlComponent c(&engine);
    c.setData(R"(import QtQuick
StaticKeyboard {
    id: test
    property int pressedKey: 0
    preferences: QtObject { function playStaticKey() {} }
    property int moves: 0
    property int swipes: 0
    leased: true
    palette.window: "#23231f"
    palette.buttonText: "#eeeeee"
    palette.highlight: "#abb065"
    tabletScreen: null
    touchLayout: false
    keyboardFraction: .48
    keycaps: Array(450).fill("a")
    nativePanel: QtObject {
        signal blurCapabilityChanged()
        function desktopKey(key, down) { if (down) test.pressedKey = key }
        function desktopTouch(points) { if (points.length !== 0) test.moves++; if (points.length === 9) test.swipes++; return 0 }
        function cancelDesktopTouch() {}
        function startPanelLease(a) {}
        function paintPanelLease() {}
        function setBackgroundBlur(a,b,c,d) {return false}
    }
})", QUrl::fromLocalFile(QString::fromUtf8(argv[1])+"/Test.qml"));
    std::unique_ptr<QObject> obj(c.create());
    if (!obj){qWarning()<<c.errors();return 1;}
    auto root=obj->property("leaseRoot").value<QQuickItem *>();
    if(!root)return 2;
    obj->setProperty("leaseSize",QSizeF(1280,854));
    auto scene=uke::newPanelScene(root);
    if(!scene)return 3;
    QImage img(3200,2136,QImage::Format_RGB32);
    for(int i=0;i<6;i++){
        app.processEvents();
        if (!scene->draw(img.bits(), img.bytesPerLine())) return 4;
        const QSizeF expected(1280,854);
        if (root->size()!=expected || root->parentItem()->size()!=expected
            || root->window()->effectiveDevicePixelRatio()!=2.5) return 6;
    }
    for (int phase : {1, 3}) {
        QByteArray data(9, 0);
        data[0] = 42;
        qToLittleEndian<quint16>(quint16(.96 * 65535), data.data() + 4);
        qToLittleEndian<quint16>(quint16(.09 * 65535), data.data() + 6);
        data[8] = phase;
        scene->contacts(data);
        app.processEvents();
    }
    qWarning() << "pressed" << obj->property("pressedKey") << "background" << img.pixelColor(3000,1900);
    if (obj->property("pressedKey").toInt()!=88 || img.pixelColor(3000,1900)!=QColor("#23231f")) return 5;
    // Resolve hit positions from the rendered item tree. These events enter
    // through the same normalized contact packets as the leased touch panel.
    auto find = [&](auto &&self, QQuickItem *parent, const QString &name) -> QQuickItem * {
        if (parent->objectName() == name) return parent;
        for (auto child : parent->childItems()) {
            if (auto item = self(self, child, name)) return item;
        }
        return nullptr;
    };
    auto tap = [&](QPointF pos, int expected) {
        obj->setProperty("pressedKey", 0);
        QByteArray data(9, 0);
        data[0] = 41;
        qToLittleEndian<quint16>(qRound(pos.x() * 65535 / root->width()), data.data() + 4);
        qToLittleEndian<quint16>(qRound(pos.y() * 65535 / root->height()), data.data() + 6);
        for (int phase : {1, 3}) {
            data[8] = phase;
            scene->contacts(data);
            app.processEvents();
        }
        const int actual = obj->property("pressedKey").toInt();
        if (actual != expected) qWarning() << "touch" << pos << "expected" << expected << "got" << actual;
        return actual == expected;
    };
    auto keys = find(find, root, "pc-keys");
    if (!keys) return 17;
    auto pc = keys->parentItem()->property("pcSettings").value<QObject *>();
    if (!pc || !pc->setProperty("numberPad", true)) return 18;
    for (bool ansi : {false, true}) {
        pc->setProperty("ansi", ansi);
        for (int i=0; i<3; ++i) {
            app.processEvents();
            if (!scene->draw(img.bits(), img.bytesPerLine())) return 19;
        }
        int count = 0;
        for (int code=1; code<=127; ++code) {
            auto key = find(find, keys, "pc-key-" + QString::number(code));
            if (!key || !key->isVisible()) continue;
            if (!tap(key->mapToItem(root, key->boundingRect().center()), code)) return 20;
            ++count;
        }
        // Fn toggles the local layer without sending a Linux key code.
        auto fn = find(find, keys, "pc-fn");
        if (!fn || !fn->isVisible()) return 23;
        const auto center = fn->mapToItem(root, fn->boundingRect().center());
        auto deck = keys->parentItem();
        if (!tap(center, 0) || !deck->property("fnLocked").toBool()
            || !tap(center, 0) || deck->property("fnLocked").toBool()) return 24;
        ++count;
        if (count != (ansi ? 104 : 105)) return 21;
        if (!ansi) {
            auto enter = find(find, keys, "pc-key-28");
            auto adjacent = find(find, keys, "pc-key-43");
            const qreal x = enter->property("isoShoulder").toReal()/2;
            const qreal step = enter->property("isoStepHeight").toReal();
            const qreal below = adjacent->mapToItem(enter, QPointF(0, 0)).y();
            if (!tap(enter->mapToItem(root, {x, step/2}), 28)
                || !tap(enter->mapToItem(root, {x, (step+below)/2}), 0)
                || !tap(enter->mapToItem(root, {x, below + adjacent->height()/2}), 43)) return 22;
        }
        qWarning() << (ansi ? "ANSI" : "ISO") << "touch targets" << count;
    }
    pc->setProperty("ansi", false);
    pc->setProperty("numberPad", false);
    for (int i=0; i<=100; ++i) {
        QByteArray data(9, 0);
        data[0] = 43;
        qToLittleEndian<quint16>(quint16(20000+i*210), data.data()+4);
        qToLittleEndian<quint16>(quint16(.79*65535), data.data()+6);
        data[8] = i==0 ? 1 : i==100 ? 3 : 2;
        scene->contacts(data);
        app.processEvents();
    }
    // Movement must not depend on drawing the next frame.
    if (obj->property("moves").toInt() != 100) return 9;
    for (int direction = 0; direction < 4; ++direction) {
        for (int i = 0; i <= 12; ++i) {
            QByteArray data(27, 0);
            for (int j = 0; j < 3; ++j) {
                char *p = data.data() + j * 9;
                p[0] = 30 + j;
                const int delta = (direction % 2 ? -1 : 1) * (i-6) * 650;
                qToLittleEndian<quint16>(28000+j*4400+(direction<2 ? delta : 0), p+4);
                qToLittleEndian<quint16>(48000+(direction>=2 ? delta : 0), p+6);
                p[8] = i==0 ? 1 : i==12 ? 3 : 2;
            }
            scene->contacts(data);
            app.processEvents();
        }
        qWarning() << "direction" << direction << "three-finger frames" << obj->property("swipes");
        if (obj->property("swipes").toInt() != (direction+1)*12) return 10;
    }
    obj->setProperty("wallpaperUrl",url);
    obj->setProperty("blurEnabled",true);
    app.processEvents();
    if (!obj->property("backgroundBlurActive").toBool() || !scene->draw(img.bits(), img.bytesPerLine())
        || img.pixelColor(3000,1900).blue() <= 31) return 16;
    obj->setProperty("blurEnabled",false);
    obj->setProperty("touchLayout", true);
    obj->setProperty("keyboardFraction", .6);
    app.processEvents();
    if (!scene->draw(img.bits(), img.bytesPerLine())) return 7;
    auto *host = obj->property("keyboardHost").value<QQuickItem *>();
    if (!host || host->width() != 1280 || host->height() < 400) return 8;
    return 0;
}
