// SPDX-License-Identifier: MIT
// CXX-Qt installs copies in both the crate root and its src/ directory.
#ifndef UKE_KEYBOARD_QT_LEASE_H
#define UKE_KEYBOARD_QT_LEASE_H
#include "qt_input_scale.h"
#include "qt_key_contact.h"
#include <QtCore/QEventLoop>
#include <QtCore/QCryptographicHash>
#include <QtCore/QDir>
#include <QtCore/QFileInfo>
#include <QtCore/QSaveFile>
#include <QtCore/QStandardPaths>
#include <QtCore/QUrl>
#include <QtGui/QImageReader>
#include <QtCore/QPointer>
#include <QtCore/QTimer>
#include <QtCore/QtEndian>
#include <QtGui/QOffscreenSurface>
#include <QtGui/QOpenGLContext>
#include <QtGui/QOpenGLFunctions>
#include <QtQuick/QSGSimpleRectNode>
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <QtGui/QPointingDevice>
#include <QtOpenGL/QOpenGLFramebufferObject>
#include <QtQuick/QQuickGraphicsDevice>
#include <QtQuick/QQuickItem>
#include <QtQuick/QQuickRenderControl>
#include <QtQuick/QQuickRenderTarget>
#include <QtQuick/QQuickWindow>
#include <qpa/qwindowsysteminterface.h>

namespace uke {
// Runs on a worker only for a visible, blurred lease. The cache contains
// just a low-resolution diffusion of the wallpaper, never the desktop.
inline QString panelWallpaper(QString path, bool dark) {
    if (path.isEmpty())
        path = QStringLiteral("/usr/share/wallpapers/Next");
    if (path.startsWith(QStringLiteral("file:"))) {
        const QUrl url(path);
        if (!url.isLocalFile() || !url.host().isEmpty())
            return {};
        path = url.toLocalFile();
    }
    if (!QDir::isAbsolutePath(path))
        return {};
    if (QFileInfo(path).isDir()) {
        QDir dir(path + QStringLiteral("/contents/images"));
        if (dark && QDir(dir.path() + QStringLiteral("_dark")).exists())
            dir.setPath(dir.path() + QStringLiteral("_dark"));
        QString best;
        qint64 pixels = 0;
        for (const auto &file : dir.entryInfoList(QDir::Files)) {
            const auto size = QImageReader(file.filePath()).size();
            const auto area = qint64(size.width()) * size.height();
            if (size.width() >= size.height() && size.isValid() && area <= 40000000
                && (!pixels || area < pixels)) {
                pixels = area;
                best = file.filePath();
            }
        }
        path = best;
    }
    const QFileInfo file(path);
    if (!file.isFile() || file.size() > 64000000)
        return {};
    const QString base = QStandardPaths::writableLocation(QStandardPaths::CacheLocation);
    if (base.isEmpty())
        return {};
    QDir cache(base + QStringLiteral("/panel-blur"));
    if (!cache.mkpath(QStringLiteral(".")))
        return {};
    const auto key = file.canonicalFilePath().toUtf8() + '\0'
        + QByteArray::number(file.lastModified().toMSecsSinceEpoch()) + ':'
        + QByteArray::number(file.size());
    const auto digest = QCryptographicHash::hash(key, QCryptographicHash::Sha256).toHex();
    const QString dest = cache.filePath(QString::fromLatin1(digest) + QStringLiteral(".png"));
    if (!QFileInfo::exists(dest)) {
        QImageReader reader(path);
        reader.setAutoTransform(true);
        const QSize size = reader.size();
        if (!size.isValid() || size.isEmpty() || qint64(size.width()) * size.height() > 40000000)
            return {};
        reader.setScaledSize(size.scaled(480, 320, Qt::KeepAspectRatio));
        auto image = reader.read();
        if (image.isNull())
            return {};
        image = image.scaled(42, 28, Qt::KeepAspectRatio, Qt::SmoothTransformation)
                    .scaled(240, 160, Qt::KeepAspectRatio, Qt::SmoothTransformation);
        QSaveFile output(dest);
        if (!output.open(QIODevice::WriteOnly) || !image.save(&output, "PNG") || !output.commit())
            return {};
        const auto files = cache.entryInfoList({QString(64, '?') + ".png"}, QDir::Files | QDir::NoSymLinks, QDir::Time);
        for (qsizetype i = 2; i < files.size(); ++i)
            cache.remove(files[i].fileName());
    }
    return QUrl::fromLocalFile(dest).toString();
}

// Qt owns the scene graph. Rust owns the lease, the two buffers and all input
// policy. The render-control window never acquires a Wayland surface.
class PanelScene final {
    QPointer<QQuickItem> item;
    QOpenGLContext context;
    QOffscreenSurface surface;
    QQuickRenderControl control;
    QQuickWindow window{&control};
    std::unique_ptr<QOpenGLFramebufferObject> target;
    // Both external texture names belong to this context. The EGLImage can
    // be destroyed as soon as the texture takes a reference to its storage.
    GLuint shared[2] = {};
    qreal scale = 1;
    bool selectingTarget = false;
    bool importTexture(EGLDisplay display, int fd, int pitch, GLuint texture) {
        auto create = reinterpret_cast<PFNEGLCREATEIMAGEKHRPROC>(eglGetProcAddress("eglCreateImageKHR"));
        auto destroy = reinterpret_cast<PFNEGLDESTROYIMAGEKHRPROC>(eglGetProcAddress("eglDestroyImageKHR"));
        using Attach = void (*)(GLenum, void *);
        auto attach = reinterpret_cast<Attach>(context.getProcAddress("glEGLImageTargetTexture2DOES"));
        if (!create || !destroy || !attach || fd < 0 || pitch < 3200*4 || pitch > 32768)
            return false;
        // drmModeAddFB depth 24, bpp 32, linear dumb allocation.
        constexpr EGLint xrgb = 'X' | ('R' << 8) | ('2' << 16) | ('4' << 24);
        const EGLint attributes[] = {
            EGL_WIDTH, 3200, EGL_HEIGHT, 2136, EGL_LINUX_DRM_FOURCC_EXT, xrgb,
            EGL_DMA_BUF_PLANE0_FD_EXT, fd, EGL_DMA_BUF_PLANE0_OFFSET_EXT, 0,
            EGL_DMA_BUF_PLANE0_PITCH_EXT, pitch, EGL_NONE
        };
        auto image = create(display, EGL_NO_CONTEXT, EGL_LINUX_DMA_BUF_EXT, nullptr, attributes);
        if (image == EGL_NO_IMAGE_KHR) {
            qWarning() << "Uke DSI EGL import failed" << eglGetError();
            return false;
        }
        auto *gl = context.functions();
        gl->glBindTexture(GL_TEXTURE_2D, texture);
        gl->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        gl->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        gl->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        gl->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        attach(GL_TEXTURE_2D, image);
        destroy(display, image);
        GLuint fbo = 0;
        gl->glGenFramebuffers(1, &fbo);
        gl->glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        gl->glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, texture, 0);
        const auto status = gl->glCheckFramebufferStatus(GL_FRAMEBUFFER);
        gl->glBindFramebuffer(GL_FRAMEBUFFER, 0);
        gl->glDeleteFramebuffers(1, &fbo);
        gl->glBindTexture(GL_TEXTURE_2D, 0);
        const auto error = gl->glGetError();
        if (error != GL_NO_ERROR || status != GL_FRAMEBUFFER_COMPLETE)
            qWarning() << "Uke DSI texture not renderable" << status << error;
        return texture && error == GL_NO_ERROR && status == GL_FRAMEBUFFER_COMPLETE;
    }
    void selectTexture(GLuint texture, bool direct) {
        auto output = QQuickRenderTarget::fromOpenGLTexture(texture, QSize(3200, 2136));
        output.setDevicePixelRatio(scale);
        // GL row zero must become the first (top) scanline in KMS.
        output.setMirrorVertically(direct);
        selectingTarget = true;
        window.setRenderTarget(output);
        selectingTarget = false;
    }
    QTimer timer;
    QPointingDevice touch{QStringLiteral("Uke panel"), 0x554b4550,
        QInputDevice::DeviceType::TouchScreen, QPointingDevice::PointerType::Finger,
        QInputDevice::Capability::Position, 16, 0};
    bool valid = false;
    bool firstFrame = true;
public:
    ~PanelScene() {
        timer.stop();
        if (item && item->window() == &window)
            item->setParentItem(nullptr);
        if (valid && context.makeCurrent(&surface)) {
            control.invalidate();
            target.reset();
            if (shared[0]) context.functions()->glDeleteTextures(2, shared);
            context.doneCurrent();
        }
    }
    bool init(QQuickItem *root) {
        if (!root || QQuickWindow::graphicsApi() != QSGRendererInterface::OpenGL)
            return false;
        context.setFormat(QSurfaceFormat::defaultFormat());
        if (!context.create())
            return false;
        surface.setFormat(context.format());
        surface.create();
        if (!surface.isValid() || !context.makeCurrent(&surface))
            return false;
        window.setGraphicsDevice(QQuickGraphicsDevice::fromOpenGLContext(&context));
        const QSize size = root->property("panelSize").toSize();
        if (size.width() < 320 || size.height() < 200 || size.width() > 3200
            || size.height() > 2136)
            return false;
        scale = 3200.0 / size.width();
        if (qAbs(size.height() * scale - 2136) > 2 * scale)
            return false;
        window.setGeometry(QRect(QPoint(), size));
        if (!(valid = control.initialize()))
            return false;
        context.doneCurrent();
        item = root;
        QWindowSystemInterface::registerInputDevice(&touch);
        timer.setSingleShot(true);
        timer.setInterval(0);
        QObject::connect(&timer, &QTimer::timeout, &timer, [this] {
            if (item)
                QMetaObject::invokeMethod(item, "paintPanel", Qt::QueuedConnection);
        });
        const auto schedule = [this] { if (!selectingTarget && !timer.isActive()) timer.start(); };
        QObject::connect(&control, &QQuickRenderControl::sceneChanged, &timer, schedule);
        QObject::connect(&control, &QQuickRenderControl::renderRequested, &timer, schedule);
        // A render-control window is never exposed. Its content item does
        // not receive the usual platform resize before anchors.fill resolves.
        window.contentItem()->setSize(size);
        item->setParentItem(window.contentItem());
        item->setSize(size);
        return true;
    }
    bool importTargets(int a, int pitchA, int b, int pitchB) {
        if (!valid || target || shared[0] || a == b || !context.makeCurrent(&surface))
            return false;
        auto display = eglGetCurrentDisplay();
        bool ok = false;
        if (display != EGL_NO_DISPLAY && context.hasExtension("GL_OES_EGL_image")) {
            const auto extensions = QByteArray(eglQueryString(display, EGL_EXTENSIONS)).split(' ');
            if (extensions.contains("EGL_EXT_image_dma_buf_import")) {
                auto *gl = context.functions();
                gl->glGenTextures(2, shared);
                ok = importTexture(display, a, pitchA, shared[0])
                    && importTexture(display, b, pitchB, shared[1]);
                if (!ok) {
                    gl->glDeleteTextures(2, shared);
                    shared[0] = shared[1] = 0;
                }
            }
        }
        context.doneCurrent();
        return ok;
    }
    bool drawShared(quint32 slot) {
        if (slot > 1 || !shared[slot] || !item || !context.makeCurrent(&surface))
            return false;
        selectTexture(shared[slot], true);
        const bool rendered = renderFrame();
        // The legacy KMS flip has no explicit input fence. Complete only
        // this private context before the display controller reads the BO.
        auto *gl = context.functions();
        gl->glFinish();
        const bool ok = rendered && gl->glGetError() == GL_NO_ERROR;
        context.doneCurrent();
        return ok;
    }
    bool draw(uchar *dst, int pitch) {
        if (!item || !dst || pitch < 3200 * 4 || !context.makeCurrent(&surface))
            return false;
        if (!target) {
            target = std::make_unique<QOpenGLFramebufferObject>(QSize(3200, 2136),
                QOpenGLFramebufferObject::CombinedDepthStencil);
            if (target->isValid())
                selectTexture(target->texture(), false);
        }
        if (!target->isValid() || !renderFrame()) {
            context.doneCurrent();
            return false;
        }
        auto image = target->toImage().convertToFormat(QImage::Format_RGB32);
        context.doneCurrent();
        if (image.size() != target->size())
            return false;
        for (int y=0; y < image.height(); ++y)
            memcpy(dst + pitch*y, image.constScanLine(y), 3200*4);
        return true;
    }
private:
    bool renderFrame() {
        control.polishItems();
        if (window.contentItem()->size().isEmpty() || item->size() != QSizeF(window.size()))
            return false;
        if (firstFrame) {
            if (!item->property("panelReady").toBool())
                return false;
            qInfo() << "Uke DSI keyboard layout" << item->size() << window.effectiveDevicePixelRatio();
            firstFrame = false;
        }
        control.beginFrame();
        control.sync();
        control.render();
        control.endFrame();
        return true;
    }
public:
    void contacts(const QByteArray &data) {
        if (!item || data.size()%9)
            return;
        if (data.isEmpty()) {
            QWindowSystemInterface::handleTouchCancelEvent(&window, &touch);
            return;
        }
        QList<QWindowSystemInterface::TouchPoint> points;
        const auto inputScale = keyInputScale(window);
        constexpr QEventPoint::State phases[] = {QEventPoint::State::Stationary,
            QEventPoint::State::Pressed,QEventPoint::State::Updated,QEventPoint::State::Released};
        for (qsizetype i=0; i<data.size(); i+=9) {
            const auto *b = reinterpret_cast<const uchar *>(data.constData()+i);
            if (b[8]>3)
                return;
            QWindowSystemInterface::TouchPoint p;
            p.id = qFromLittleEndian<qint32>(b);
            p.normalPosition = QPointF(qFromLittleEndian<quint16>(b+4)/65535.,
                                       qFromLittleEndian<quint16>(b+6)/65535.);
            p.state = phases[b[8]];
            p.pressure = b[8]==3 ? 0 : 1;
            p.area = QRectF(0,0,4,4);
            p.area.moveCenter(QPointF(p.normalPosition.x()*(window.width()-1),
                                     p.normalPosition.y()*(window.height()-1)) * inputScale);
            points.append(p);
        }
        QWindowSystemInterface::handleTouchEvent(&window, &touch, points);
    }
};

inline std::unique_ptr<PanelScene> newPanelScene(QQuickItem *item) {
    auto scene = std::make_unique<PanelScene>();
    if (!scene->init(item))
        return {};
    return scene;
}
// Offscreen renderer diagnostic. Exercise reuse of each imported buffer and
// leave distinct top/bottom markers for the caller to verify after teardown.
inline bool probePanelTargets(int first, int second, int pitch) {
    class Marker final : public QQuickItem {
    public:
        QColor top;
        QPointF pressed;
        void touchEvent(QTouchEvent *event) override {
            if (event->type() == QEvent::TouchBegin)
                pressed = event->point(0).position();
            event->accept();
        }
        QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override {
            if (!old) {
                old = new QSGNode;
                old->appendChildNode(new QSGSimpleRectNode(QRectF(0, 0, 1280, 427), top));
                old->appendChildNode(new QSGSimpleRectNode(QRectF(0, 427, 1280, 427), Qt::blue));
            }
            static_cast<QSGSimpleRectNode *>(old->firstChild())->setColor(top);
            return old;
        }
    } marker;
    marker.setFlag(QQuickItem::ItemHasContents);
    marker.setAcceptTouchEvents(true);
    marker.setProperty("joinKeyContacts", true);
    watchKeyContacts(&marker);
    marker.setSize(QSizeF(1280, 854));
    marker.setProperty("panelSize", QSize(1280, 854));
    marker.setProperty("panelReady", true);
    auto scene = newPanelScene(&marker);
    if (!scene || !scene->importTargets(first, pitch, second, pitch))
        return false;
    const QColor colors[] = {Qt::black, Qt::white, Qt::red, Qt::green};
    for (int i = 0; i < 4; ++i) {
        marker.top = colors[i];
        marker.update();
        if (!scene->drawShared(i % 2)) return false;
    }
    // Exercise both the leased surface and key relay in this isolated scene.
    // No event is sent to the compositor or to a real input device.
    QByteArray data(9, 0);
    data[0] = 1;
    qToLittleEndian<quint16>(49151, data.data() + 4);
    qToLittleEndian<quint16>(16384, data.data() + 6);
    for (int phase : {1, 3}) {
        data[8] = phase;
        scene->contacts(data);
        QWindowSystemInterface::sendWindowSystemEvents(QEventLoop::AllEvents);
    }
    return qAbs(marker.pressed.x() - 959.25) < 1 && qAbs(marker.pressed.y() - 213.25) < 1;
}
}

#endif // UKE_KEYBOARD_QT_LEASE_H
