// SPDX-License-Identifier: MIT
#ifndef UKE_KEYBOARD_QT_CLIPBOARD_H
#define UKE_KEYBOARD_QT_CLIPBOARD_H

#include <QtCore/QScopeGuard>
#include <QtCore/QStringList>
#include <QtCore/QVariant>
#include <QtSql/QSqlDatabase>
#include <QtSql/QSqlQuery>

namespace uke
{
// Qt SQL is not exposed by cxx-qt-lib. This binding is used only by
// the serial panel request worker. Never open Klipper's own connection.
inline QStringList clipboardImageIds(const QString &path, const QString &statement)
{
    const auto name = QStringLiteral("uke-readonly-clipboard-images");
    const auto cleanup = qScopeGuard([&] { QSqlDatabase::removeDatabase(name); });
    auto db = QSqlDatabase::addDatabase(QStringLiteral("QSQLITE"), name);
    db.setDatabaseName(path);
    db.setConnectOptions(QStringLiteral("QSQLITE_OPEN_READONLY;QSQLITE_BUSY_TIMEOUT=30"));
    if (!db.open())
        return {};
    QSqlQuery query(db);
    query.setForwardOnly(true);
    if (!query.exec(QStringLiteral("PRAGMA trusted_schema=OFF")) || !query.exec(statement))
        return {};
    QStringList rows;
    while (query.next())
        rows.append(query.value(0).toString());
    return rows;
}
}
#endif
