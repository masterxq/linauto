// SPDX-License-Identifier: GPL-3.0-or-later
#include "car.h"
#include "dbustypes.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusReply>
#include <QDBusServiceWatcher>

static const QString Service = QStringLiteral("org.linauto.Car");
static const QString Path = QStringLiteral("/org/linauto/Car");
static const QString Interface = QStringLiteral("org.linauto.Car1");

Car::Car(QObject *parent)
    : QObject(parent)
    , m_watcher(new QDBusServiceWatcher(Service, QDBusConnection::sessionBus(), QDBusServiceWatcher::WatchForOwnerChange, this))
{
    auto bus = QDBusConnection::sessionBus();
    bus.connect(Service, Path, QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("PropertiesChanged"), this,
                SLOT(onPropertiesChanged(QString, QVariantMap, QStringList)));
    bus.connect(Service, Path, Interface, QStringLiteral("HomeRequested"), this, SLOT(onHomeRequested()));
    bus.connect(Service, Path, Interface, QStringLiteral("Key"), this, SLOT(onKey(uint)));
    connect(m_watcher, &QDBusServiceWatcher::serviceOwnerChanged, this, [this](const QString &, const QString &, const QString &owner) {
        if (!owner.isEmpty())
            readAll();
        else
            apply({{QStringLiteral("MapReady"), false}});
    });
    readAll();
}

void Car::readAll()
{
    auto msg = QDBusMessage::createMethodCall(Service, Path, QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("GetAll"));
    msg << Interface;
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        QDBusPendingReply<QVariantMap> reply = *call;
        if (reply.isValid())
            apply(reply.value());
    });
}

void Car::onPropertiesChanged(const QString &interface, const QVariantMap &p, const QStringList &)
{
    if (interface == Interface)
        apply(p);
}

void Car::apply(const QVariantMap &p)
{
    if (p.contains(QStringLiteral("ActiveApp")))
        m_activeApp = p.value(QStringLiteral("ActiveApp")).toString();
    if (p.contains(QStringLiteral("Apps")))
        m_apps = p.value(QStringLiteral("Apps")).toStringList();
    if (p.contains(QStringLiteral("BackAvailable")))
        m_backAvailable = p.value(QStringLiteral("BackAvailable")).toBool();
    if (p.contains(QStringLiteral("MapReady"))) {
        const bool ready = p.value(QStringLiteral("MapReady")).toBool();
        if (ready != m_mapReady) {
            m_mapReady = ready;
            Q_EMIT mapReadyChanged();
        }
    }
    if (p.contains(QStringLiteral("PictureMargins"))) {
        const QVariantList m = DBusTypes::plain(p.value(QStringLiteral("PictureMargins"))).toList();
        if (m.size() == 4) {
            // top, right, bottom, left
            const QMargins margins(m[3].toInt(), m[0].toInt(), m[1].toInt(), m[2].toInt());
            if (margins != m_margins) {
                m_margins = margins;
                Q_EMIT marginsChanged();
            }
        }
    }
    Q_EMIT changed();
}

void Car::onHomeRequested()
{
    Q_EMIT homeRequested();
}

void Car::onKey(uint code)
{
    Q_EMIT key(code);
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
