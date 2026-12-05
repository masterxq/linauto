// SPDX-License-Identifier: GPL-3.0-or-later
#include "dbustypes.h"

#include <QDBusMetaType>

void DBusTypes::registerTypes()
{
    static bool done = false;
    if (done)
        return;
    done = true;
    qDBusRegisterMetaType<InterfaceMap>();
    qDBusRegisterMetaType<ManagedObjects>();
    qDBusRegisterMetaType<StringMap>();
    qDBusRegisterMetaType<StringMapList>();
}

/// True if the next element can be read; an element of an unknown type
/// would not be consumed and loop forever.
static bool more(const QDBusArgument &arg)
{
    return !arg.atEnd() && arg.currentType() != QDBusArgument::UnknownType;
}

static QVariant demarshal(const QDBusArgument &arg)
{
    switch (arg.currentType()) {
    case QDBusArgument::BasicType:
    case QDBusArgument::VariantType:
        return DBusTypes::plain(arg.asVariant());
    case QDBusArgument::ArrayType: {
        QVariantList list;
        arg.beginArray();
        while (more(arg))
            list << demarshal(arg);
        arg.endArray();
        return list;
    }
    case QDBusArgument::MapType: {
        QVariantMap map;
        arg.beginMap();
        while (more(arg)) {
            arg.beginMapEntry();
            const QVariant key = demarshal(arg);
            const QVariant value = demarshal(arg);
            arg.endMapEntry();
            map.insert(key.toString(), value);
        }
        arg.endMap();
        return map;
    }
    case QDBusArgument::StructureType: {
        QVariantList fields;
        arg.beginStructure();
        while (more(arg))
            fields << demarshal(arg);
        arg.endStructure();
        return fields;
    }
    default:
        return {};
    }
}

QVariant DBusTypes::plain(const QVariant &v)
{
    if (v.metaType() == QMetaType::fromType<QDBusArgument>())
        return demarshal(v.value<QDBusArgument>());
    if (v.metaType() == QMetaType::fromType<QDBusVariant>())
        return plain(v.value<QDBusVariant>().variant());
    if (v.metaType() == QMetaType::fromType<QDBusObjectPath>())
        return v.value<QDBusObjectPath>().path();
    return v;
}
