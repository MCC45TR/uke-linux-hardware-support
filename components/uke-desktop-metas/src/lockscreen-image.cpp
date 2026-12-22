// SPDX-License-Identifier: MIT
// Build-time only. Generate the two panel-sized variants from Fedora artwork.
#include <QColorSpace>
#include <QCoreApplication>
#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QImage>
#include <QImageReader>
#include <QImageWriter>
#include <QTextStream>
#include <array>

namespace {
constexpr int panelEdge = 3200;
constexpr int sourceEdge = 6144;
struct Input {
    const char *variant;
    const char *folder;
    const char *digest;
};
constexpr std::array<Input, 2> inputs{{
    {"day", "images", "ea863bcab45b6e3d4fb3a39046a4c0835e1b530786f76a8597860b7c2dad6d1e"},
    {"night", "images_dark", "d35c64c33614c48999736a5047adfa38cb766c41437f23249fdcb9e038bd71c8"},
}};

bool generate(const Input &input, const QDir &art, const QDir &root)
{
    const QString name = QStringLiteral("f45-01-%1.jxl").arg(QLatin1String(input.variant));
    QFile file(art.filePath(name));
    QCryptographicHash hash(QCryptographicHash::Sha256);
    if (!file.open(QIODevice::ReadOnly) || !hash.addData(&file)
        || hash.result().toHex() != input.digest || !file.seek(0)) {
        QTextStream(stderr) << "Unqualified Fedora artwork " << name << Qt::endl;
        return false;
    }
    QImageReader reader(&file, "jxl");
    if (reader.size() != QSize(sourceEdge, sourceEdge)) {
        QTextStream(stderr) << name << " size or codec " << reader.errorString() << Qt::endl;
        return false;
    }
    QImage image = reader.read();
    if (image.isNull() || image.size() != QSize(sourceEdge, sourceEdge))
        return false;
    if (image.colorSpace().isValid() && image.colorSpace() != QColorSpace::SRgb)
        image.convertToColorSpace(QColorSpace::SRgb);
    image = image.convertToFormat(QImage::Format_RGB32)
                .scaled(panelEdge, panelEdge, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    if (image.isNull() || image.size() != QSize(panelEdge, panelEdge))
        return false;
    image.setColorSpace(QColorSpace::SRgb);
    const QString subdir = QStringLiteral("contents/%1").arg(QLatin1String(input.folder));
    if (!root.mkpath(subdir))
        return false;
    const QString path = root.filePath(subdir + QStringLiteral("/3200x3200.png"));
    QImageWriter writer(path, "png");
    if (!writer.write(image)) {
        QTextStream(stderr) << writer.errorString() << Qt::endl;
        return false;
    }
    const QImage decoded(path);
    if (decoded.isNull() || decoded.size() != image.size()
        || decoded.convertToFormat(QImage::Format_RGB32) != image
        || decoded.sizeInBytes() > 40 * 1024 * 1024)
        return false;
    QTextStream(stdout) << name << " decoded bytes " << decoded.sizeInBytes() << Qt::endl;
    return true;
}
} // namespace

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    if (argc != 3)
        return 64;
    for (const auto &input : inputs) {
        if (!generate(input, QDir(QString::fromLocal8Bit(argv[1])), QDir(QString::fromLocal8Bit(argv[2]))))
            return 1;
    }
    return 0;
}
