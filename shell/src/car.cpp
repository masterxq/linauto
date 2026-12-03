// SPDX-License-Identifier: GPL-3.0-or-later
#include "car.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusReply>

static const QString Service = QStringLiteral("org.linauto.Car");
static const QString Path = QStringLiteral("/org/linauto/Car");
static const QString Interface = QStringLiteral("org.linauto.Car1");

Car::Car(QObject *parent)
    : QObject(parent)
{
    QDBusConnection::sessionBus().connect(Service, Path, QStringLiteral("org.freedesktop.DBus.Properties"),
                                          QStringLiteral("PropertiesChanged"), this,
                                          SLOT(onPropertiesChanged(QString, QVariantMap, QStringList)));
}

void Car::onPropertiesChanged(const QString &interface, const QVariantMap &p, const QStringList &)
{
    if (interface != Interface)
        return;
    if (p.contains(QStringLiteral("ActiveApp")))
        m_activeApp = p.value(QStringLiteral("ActiveApp")).toString();
    if (p.contains(QStringLiteral("Apps")))
        m_apps = p.value(QStringLiteral("Apps")).toStringList();
    if (p.contains(QStringLiteral("BackAvailable")))
        m_backAvailable = p.value(QStringLiteral("BackAvailable")).toBool();
    Q_EMIT changed();
}

void Car::showHome()
{
    QDBusConnection::sessionBus().asyncCall(QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("ShowHome")));
}

void Car::back()
{
    QDBusConnection::sessionBus().asyncCall(QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("Back")));
}

bool Car::activate(const QString &appId)
{
    auto msg = QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("Activate"));
    msg << appId;
    QDBusReply<bool> reply = QDBusConnection::sessionBus().call(msg, QDBus::Block, 1000);
    return reply.isValid() && reply.value();
}
