// SPDX-License-Identifier: MIT
#include <QCoreApplication>
#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QDBusReply>
#include <QDBusUnixFileDescriptor>
#include <QDir>
#include <QEventLoop>
#include <QFile>
#include <QFileInfo>
#include <QSocketNotifier>
#include <QTemporaryFile>
#include <QTextStream>
#include <QTimer>
#include <QUuid>

#include <gst/gst.h>
#include <csignal>
#include <memory>
#include <sys/signalfd.h>
#include <unistd.h>

using namespace Qt::StringLiterals;

namespace {
const QString service = u"org.freedesktop.portal.Desktop"_s;
const QString desktop = u"/org/freedesktop/portal/desktop"_s;
const QString screenCast = u"org.freedesktop.portal.ScreenCast"_s;
const QString requestInterface = u"org.freedesktop.portal.Request"_s;

class Portal : public QObject {
    Q_OBJECT
public:
    Portal(QDBusConnection connection, int signalFd)
        : bus(std::move(connection)), stop(signalFd, QSocketNotifier::Read)
    {
        connect(&stop, &QSocketNotifier::activated, &waiting, [&] {
            cancelled = true;
            stop.setEnabled(false);
            waiting.quit();
        });
    }
    ~Portal() override
    {
        if (!session.path().isEmpty()) {
            bus.call(QDBusMessage::createMethodCall(service, session.path(),
                u"org.freedesktop.portal.Session"_s, u"Close"_s), QDBus::NoBlock);
        }
    }

    void open()
    {
        const auto unique = token();
        const auto created = request(u"CreateSession"_s, {},
                                      {{u"session_handle_token"_s, unique}});
        const auto handle = created.value(u"session_handle"_s);
        session = handle.canConvert<QDBusObjectPath>()
            ? handle.value<QDBusObjectPath>() : QDBusObjectPath(handle.toString());
        if (!session.path().startsWith(desktop + u"/session/"_s))
            throw u"The portal did not return a recording session"_s;

        // Allow a window or an output, with no persisted capture authorization.
        request(u"SelectSources"_s, {QVariant::fromValue(session)},
                {{u"types"_s, uint(3)}, {u"multiple"_s, false}, {u"persist_mode"_s, uint(0)}});
        const auto started = request(u"Start"_s, {QVariant::fromValue(session), QString{}}, {});
        const auto streams = started.value(u"streams"_s).value<QDBusArgument>();
        if (streams.currentSignature() != "a(ua{sv})"_L1)
            throw u"The portal did not return a PipeWire stream"_s;

        QVariantMap streamProperties;
        streams.beginArray();
        if (!streams.atEnd()) {
            streams.beginStructure();
            streams >> node >> streamProperties;
            streams.endStructure();
        }
        const bool oneStream = node && streams.atEnd();
        streams.endArray();
        if (!oneStream)
            throw u"Select exactly one PipeWire stream"_s;

        auto message = QDBusMessage::createMethodCall(service, desktop, screenCast,
                                                       u"OpenPipeWireRemote"_s);
        message.setArguments({QVariant::fromValue(session), QVariantMap{}});
        const QDBusReply<QDBusUnixFileDescriptor> reply = bus.call(message, QDBus::Block, 6000);
        if (!reply.isValid() || !reply.value().isValid())
            throw u"The portal did not provide the restricted PipeWire connection"_s;
        connection = reply.value();
        stop.setEnabled(false);
    }

    int fd() const { return connection.fileDescriptor(); }
    uint id() const { return node; }

private Q_SLOTS:
    void response(uint code, const QVariantMap &values)
    {
        result = values;
        responseCode = code;
        waiting.quit();
    }

private:
    static QString token()
    {
        return u"uke_"_s + QUuid::createUuid().toString(QUuid::Id128);
    }

    QVariantMap request(const QString &method, QVariantList args, QVariantMap options)
    {
        if (cancelled)
            throw u"Screen capture was interrupted"_s;
        const QString requestToken = token();
        QString sender = bus.baseService().mid(1);
        sender.replace(u'.', u'_');
        const QString path = desktop + u"/request/"_s + sender + u"/"_s + requestToken;
        if (!bus.connect(service, path, requestInterface, u"Response"_s, this,
                         SLOT(response(uint,QVariantMap))))
            throw u"Cannot register the portal response handler"_s;
        options.insert(u"handle_token"_s, requestToken);
        args.push_back(options);
        auto message = QDBusMessage::createMethodCall(service, desktop, screenCast, method);
        message.setArguments(args);
        responseCode = 3;
        result.clear();

        const QDBusReply<QDBusObjectPath> reply = bus.call(message, QDBus::Block, 6000);
        if (reply.isValid() && reply.value().path() == path && responseCode == 3) {
            QTimer deadline;
            deadline.setSingleShot(true);
            connect(&deadline, &QTimer::timeout, &waiting, &QEventLoop::quit);
            deadline.start(60000);
            waiting.exec();
        }
        bus.disconnect(service, path, requestInterface, u"Response"_s, this,
                       SLOT(response(uint,QVariantMap)));
        if (responseCode == 3) {
            const auto close = QDBusMessage::createMethodCall(service, path, requestInterface,
                                                             u"Close"_s);
            bus.call(close, QDBus::NoBlock);
        }
        if (cancelled || !reply.isValid() || reply.value().path() != path || responseCode != 0)
            throw u"Screen capture was declined, interrupted or timed out"_s;
        return result;
    }

    QDBusConnection bus;
    QDBusObjectPath session;
    QDBusUnixFileDescriptor connection;
    uint node{};
    uint responseCode{};
    QVariantMap result;
    QEventLoop waiting;
    QSocketNotifier stop;
    bool cancelled = false;
};

template<typename T> void gstRelease(T *object) { gst_object_unref(object); }
using Element = std::unique_ptr<GstElement, decltype(&gstRelease<GstElement>)>;
using Bus = std::unique_ptr<GstBus, decltype(&gstRelease<GstBus>)>;

Element element(GstElement *pipeline, const char *name)
{
    Element result(gst_bin_get_by_name(GST_BIN(pipeline), name), gstRelease<GstElement>);
    if (!result)
        throw u"The required GStreamer element is unavailable"_s;
    return result;
}

void checkEncoder(GstElement *encoder)
{
    gchar *path{};
    g_object_get(encoder, "device", &path, nullptr);
    const QString device = QString::fromUtf8(path);
    g_free(path);
    const QFileInfo info(device);
    if (info.absolutePath() != u"/dev"_s || !info.fileName().startsWith(u"video"_s))
        throw u"Cannot identify the video encoder device"_s;
    QFile driver(u"/sys/class/video4linux/"_s + info.fileName() + u"/name"_s);
    if (!driver.open(QIODevice::ReadOnly) || driver.read(64).trimmed() != "qcom-iris-encoder")
        throw u"The GStreamer encoder is not the fitted Qualcomm Iris encoder"_s;
}

QString errorText(GstMessage *message)
{
    GError *error{};
    gst_message_parse_error(message, &error, nullptr);
    const auto text = error ? QString::fromUtf8(error->message) : u"GStreamer capture failed"_s;
    g_clear_error(&error);
    return text;
}

void record(Portal &portal, QTemporaryFile &file, int signalFd)
{
    const char pipelineDescription[] =
        "pipewiresrc name=capture ! queue max-size-buffers=4 max-size-time=0 max-size-bytes=0 "
        "leaky=downstream ! videoconvert ! videoscale add-borders=true ! videorate "
        "! video/x-raw,format=NV12,width=1920,height=1080,framerate=30/1,colorimetry=bt709 "
        "! v4l2h264enc name=encoder output-io-mode=mmap capture-io-mode=mmap "
        "! video/x-h264,profile=baseline,level=(string)4 ! h264parse ! matroskamux ! fdsink name=record sync=false";
    GError *failure{};
    Element pipeline(gst_parse_launch(pipelineDescription, &failure), gstRelease<GstElement>);
    if (failure || !pipeline) {
        const auto details = failure ? QString::fromUtf8(failure->message) : u"GStreamer recording initialization failed"_s;
        g_clear_error(&failure);
        throw details;
    }

    const auto capture = element(pipeline.get(), "capture");
    const auto encoder = element(pipeline.get(), "encoder");
    const auto output = element(pipeline.get(), "record");
    checkEncoder(encoder.get());
    const auto path = QByteArray::number(portal.id());
    g_object_set(capture.get(), "fd", portal.fd(), "path", path.constData(), nullptr);
    g_object_set(output.get(), "fd", file.handle(), nullptr);

    Bus bus(gst_element_get_bus(pipeline.get()), gstRelease<GstBus>);
    GPollFD pollFd{};
    gst_bus_get_pollfd(bus.get(), &pollFd);
    QEventLoop captureLoop;
    QSocketNotifier busReady(pollFd.fd, QSocketNotifier::Read);
    QSocketNotifier interrupted(signalFd, QSocketNotifier::Read);
    QString failureText;
    bool ended = false;
    QTimer drain;
    drain.setSingleShot(true);

    QObject::connect(&busReady, &QSocketNotifier::activated, &captureLoop, [&] {
        while (auto *message = gst_bus_pop(bus.get())) {
            if (GST_MESSAGE_TYPE(message) == GST_MESSAGE_EOS) {
                ended = true;
                captureLoop.quit();
            } else if (GST_MESSAGE_TYPE(message) == GST_MESSAGE_ERROR) {
                failureText = errorText(message);
                captureLoop.quit();
            }
            gst_message_unref(message);
        }
    });
    QObject::connect(&interrupted, &QSocketNotifier::activated, &captureLoop, [&] {
        interrupted.setEnabled(false);
        if (!gst_element_send_event(pipeline.get(), gst_event_new_eos()))
            captureLoop.quit();
        else
            drain.start(8000);
    });
    QObject::connect(&drain, &QTimer::timeout, &captureLoop, &QEventLoop::quit);

    if (gst_element_set_state(pipeline.get(), GST_STATE_PLAYING) != GST_STATE_CHANGE_FAILURE)
        captureLoop.exec();
    gst_element_set_state(pipeline.get(), GST_STATE_NULL);
    if (!ended || !failureText.isEmpty())
        throw failureText.isEmpty() ? u"The recorded stream did not finish cleanly"_s : failureText;
    if (file.size() < 1024)
        throw u"The recording contains no verified video payload"_s;
}
}

int main(int argc, char **argv)
{
    sigset_t mask;
    sigemptyset(&mask);
    sigaddset(&mask, SIGINT);
    sigaddset(&mask, SIGTERM);
    if (sigprocmask(SIG_BLOCK, &mask, nullptr) != 0)
        return 1;

    QFile signalsFile;
    const int signalFd = signalfd(-1, &mask, SFD_NONBLOCK | SFD_CLOEXEC);
    if (signalFd < 0 || !signalsFile.open(signalFd, QIODevice::ReadOnly, QFileDevice::AutoCloseHandle)) {
        if (signalFd >= 0)
            close(signalFd);
        return 1;
    }

    QCoreApplication app(argc, argv);
    if (app.arguments().size() != 2 || getuid() == 0) {
        QTextStream(stderr) << "Usage: ukectl video iris-record NEW_FILE.mkv" << Qt::endl;
        return 64;
    }

    const QFileInfo destination(app.arguments()[1]);
    if (destination.suffix() != u"mkv"_s || destination.exists() || destination.isSymLink()) {
        QTextStream(stderr) << "Choose a new .mkv output file" << Qt::endl;
        return 1;
    }
    QTemporaryFile recording(destination.absolutePath() + u"/.uke-iris.XXXXXX"_s);
    if (!recording.open()) {
        QTextStream(stderr) << "Could not create the recording in the selected directory" << Qt::endl;
        return 1;
    }

    gst_init(nullptr, nullptr);
    try {
        Portal portal(QDBusConnection::sessionBus(), signalFd);
        portal.open();
        record(portal, recording, signalFd);
        if (!recording.flush()
            || link(QFile::encodeName(recording.fileName()).constData(),
                    QFile::encodeName(destination.absoluteFilePath()).constData()) != 0)
            throw u"Cannot publish the recording without replacing an existing file"_s;
        QTextStream(stdout) << destination.absoluteFilePath() << Qt::endl;
    } catch (const QString &error) {
        QTextStream(stderr) << error << Qt::endl;
        return 1;
    }
    return 0;
}

#include "main.moc"
