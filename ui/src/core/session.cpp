// SPDX-License-Identifier: GPL-3.0-or-later
#include "session.h"

#include <KConfigGroup>
#include <KSharedConfig>
#include <QDateTime>

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>

static const QString Service = QStringLiteral("org.linauto.Session");
static const QString Path = QStringLiteral("/org/linauto/Session");
static const QString Interface = QStringLiteral("org.linauto.Session1");

SessionState::SessionState(QObject *parent)
    : QObject(parent)
    , m_watcher(new QDBusServiceWatcher(Service, QDBusConnection::sessionBus(),
                                        QDBusServiceWatcher::WatchForOwnerChange, this))
{
    QDBusConnection::sessionBus().connect(Service, Path, QStringLiteral("org.freedesktop.DBus.Properties"),
                                          QStringLiteral("PropertiesChanged"), this,
                                          SLOT(onPropertiesChanged(QString, QVariantMap, QStringList)));
    connect(m_watcher, &QDBusServiceWatcher::serviceOwnerChanged, this,
            [this](const QString &, const QString &, const QString &newOwner) {
                m_shownCall.clear();
                if (newOwner.isEmpty()) {
                    apply({{QStringLiteral("Connected"), false}});
                } else {
                    readAll();
                }
            });
    readAll();
}

void SessionState::readAll()
{
    auto msg = QDBusMessage::createMethodCall(Service, Path, QStringLiteral("org.freedesktop.DBus.Properties"),
                                              QStringLiteral("GetAll"));
    msg << Interface;
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *call) {
        QDBusPendingReply<QVariantMap> reply = *call;
        if (reply.isValid()) {
            apply(reply.value());
        }
        call->deleteLater();
    });
}

void SessionState::onPropertiesChanged(const QString &interface, const QVariantMap &changed, const QStringList &)
{
    if (interface == Interface) {
        apply(changed);
    }
}

void SessionState::apply(const QVariantMap &p)
{
    if (p.contains(QStringLiteral("Connected")))
        m_connected = p.value(QStringLiteral("Connected")).toBool();
    if (p.contains(QStringLiteral("CarName")))
        m_carName = p.value(QStringLiteral("CarName")).toString();
    if (p.contains(QStringLiteral("CarKeys")))
        m_carKeys = p.value(QStringLiteral("CarKeys")).toStringList();
    if (p.contains(QStringLiteral("Density")))
        m_density = p.value(QStringLiteral("Density")).toInt();
    if (p.contains(QStringLiteral("NightMode")))
        m_nightMode = p.value(QStringLiteral("NightMode")).toBool();
    if (p.contains(QStringLiteral("DrivingStatus")))
        m_drivingStatus = p.value(QStringLiteral("DrivingStatus")).toInt();
    if (p.contains(QStringLiteral("Charge")))
        m_charge = p.value(QStringLiteral("Charge")).toInt();
    if (p.contains(QStringLiteral("Range")))
        m_range = p.value(QStringLiteral("Range")).toInt();
    if (p.contains(QStringLiteral("DoNotDisturb")))
        m_doNotDisturb = p.value(QStringLiteral("DoNotDisturb")).toBool();
    if (p.contains(QStringLiteral("HandsFree")))
        m_callsOnPhone = p.value(QStringLiteral("HandsFree")).toString() == QLatin1String("missing");
    Q_EMIT changed();
}

void SessionState::showCall(const QVariantMap &call)
{
    QVariantMap shown;
    if (!call.isEmpty()) {
        static const QHash<int, QString> states{{1, QStringLiteral("active")},  {2, QStringLiteral("active")}, {3, QStringLiteral("ringing")},
                                                {4, QStringLiteral("active")},  {5, QStringLiteral("held")},   {6, QStringLiteral("waiting")}};
        shown = {{QStringLiteral("state"), states.value(call.value(QStringLiteral("state")).toInt())},
                 {QStringLiteral("name"), call.value(QStringLiteral("title")).toString()},
                 {QStringLiteral("number"), call.value(QStringLiteral("number")).toString()}};
        const QDateTime since = call.value(QStringLiteral("activeSince")).toDateTime();
        if (since.isValid())
            shown.insert(QStringLiteral("since"), since.toSecsSinceEpoch());
    }
    if (m_shownCall == QVariant(shown))
        return;
    m_shownCall = shown;
    auto msg = QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("ShowCall"));
    msg.setAutoStartService(false);
    msg << shown;
    QDBusConnection::sessionBus().asyncCall(msg);
}

void SessionState::disconnectCar()
{
    auto msg = QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("Disconnect"));
    QDBusConnection::sessionBus().asyncCall(msg);
}

void SessionState::setDoNotDisturb(bool on)
{
    auto msg = QDBusMessage::createMethodCall(QStringLiteral("org.kde.plasmashell"), QStringLiteral("/Mobile"), QStringLiteral("org.kde.plasmashell"),
                                              QStringLiteral("setDoNotDisturb"));
    msg << on;
    QDBusConnection::sessionBus().asyncCall(msg, 25000);
    // The value the shell writes: one year ahead.
    auto config = KSharedConfig::openConfig(QStringLiteral("plasmanotifyrc"), KConfig::NoGlobals);
    KConfigGroup g = config->group(QStringLiteral("DoNotDisturb"));
    if (on)
        g.writeEntry("Until", QDateTime::currentDateTime().addYears(1), KConfig::Notify);
    else
        g.deleteEntry("Until", KConfig::Notify);
    config->sync();
    apply({{QStringLiteral("DoNotDisturb"), on}});
}
