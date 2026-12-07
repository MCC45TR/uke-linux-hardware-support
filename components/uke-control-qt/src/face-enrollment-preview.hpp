// SPDX-License-Identifier: MIT
#pragma once

#include <QImage>
#include <QPainter>
#include <QQuickPaintedItem>
#include <QVariant>

namespace uq {

class FaceEnrollmentPreview : public QQuickPaintedItem {
    Q_OBJECT
    Q_PROPERTY(QVariant frame READ frame WRITE setFrame NOTIFY frameChanged)

public:
    using QQuickPaintedItem::QQuickPaintedItem;
    QVariant frame() const { return QVariant::fromValue(image_); }

    void setFrame(const QVariant &frame)
    {
        image_ = frame.value<QImage>();
        update();
        Q_EMIT frameChanged();
    }

    void paint(QPainter *painter) override
    {
        if (!image_.isNull()) {
            painter->setRenderHint(QPainter::SmoothPixmapTransform);
            painter->drawImage(boundingRect(), image_);
        }
    }

Q_SIGNALS:
    void frameChanged();

private:
    QImage image_;
};

}
