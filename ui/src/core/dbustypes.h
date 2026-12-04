// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QDBusArgument>
#include <QDBusObjectPath>
#include <QList>
#include <QMap>
#include <QString>
#include <QVariantMap>

using InterfaceMap = QMap<QString, QVariantMap>;
using ManagedObjects = QMap<QDBusObjectPath, InterfaceMap>;
using StringMap = QMap<QString, QString>;
using StringMapList = QList<StringMap>;

Q_DECLARE_METATYPE(InterfaceMap)
Q_DECLARE_METATYPE(ManagedObjects)
Q_DECLARE_METATYPE(StringMap)
Q_DECLARE_METATYPE(StringMapList)

namespace DBusTypes
{
/// Registers the container types above with Qt D-Bus; idempotent.
void registerTypes();

/// Converts a D-Bus value that may still be a QDBusArgument (nested
/// containers in a variant) into plain Qt types.
QVariant plain(const QVariant &v);
}
