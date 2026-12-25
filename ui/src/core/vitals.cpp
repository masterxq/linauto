// SPDX-License-Identifier: GPL-3.0-or-later
#include "vitals.h"
#include "session.h"
#include "sims.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>

static const QString UPower = QStringLiteral("org.freedesktop.UPower");
static const QString Display = QStringLiteral("/org/freedesktop/UPower/devices/DisplayDevice");
static const QString Device = QStringLiteral("org.freedesktop.UPower.Device");
static const QString Props = QStringLiteral("org.freedesktop.DBus.Properties");

// UpDeviceState
static constexpr uint Charging = 1;
// Phones with three or more SIMs are not supported.
static constexpr int MaxSims = 2;

Vitals::Vitals(SessionState *session, Sims *sims, QObject *parent)
    : QObject(parent)
    , m_session(session)
    , m_sims(sims)
{
    connect(session, &SessionState::changed, this, &Vitals::changed);
    connect(sims, &Sims::changed, this, &Vitals::updateSims);
    connect(sims, &Sims::receptionChanged, this, &Vitals::updateSims);
}

int Vitals::carCharge() const
{
    return m_session->charge();
}

int Vitals::carRange() const
{
    return m_session->range();
}

void Vitals::setActive(bool active)
{
    if (active == m_active)
        return;
    m_active = active;
    auto bus = QDBusConnection::systemBus();
    if (!active) {
        bus.disconnect(UPower, Display, Props, QStringLiteral("PropertiesChanged"), this, SLOT(onBattery(QString, QVariantMap, QStringList)));
        return;
    }
    bus.connect(UPower, Display, Props, QStringLiteral("PropertiesChanged"), this, SLOT(onBattery(QString, QVariantMap, QStringList)));
    auto msg = QDBusMessage::createMethodCall(UPower, Display, Props, QStringLiteral("GetAll"));
    msg << Device;
    auto *w = new QDBusPendingCallWatcher(bus.asyncCall(msg, 5000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        const QDBusPendingReply<QVariantMap> reply = *call;
        if (reply.isValid())
            applyBattery(reply.value());
    });
}

void Vitals::onBattery(const QString &interface, const QVariantMap &changed, const QStringList &)
{
    if (interface == Device)
        applyBattery(changed);
}

void Vitals::applyBattery(const QVariantMap &p)
{
    const int battery = m_battery;
    const bool charging = m_charging;
    if (p.contains(QStringLiteral("IsPresent")))
        m_present = p.value(QStringLiteral("IsPresent")).toBool();
    if (p.contains(QStringLiteral("Percentage")))
        m_battery = qBound(0, qRound(p.value(QStringLiteral("Percentage")).toDouble()), 100);
    if (!m_present)
        m_battery = -1;
    if (p.contains(QStringLiteral("State")))
        m_charging = p.value(QStringLiteral("State")).toUInt() == Charging;
    if (battery != m_battery || charging != m_charging)
        Q_EMIT changed();
}

QString Vitals::networkName(uint t)
{
    // MMModemAccessTechnology, the best one counts (5G beside LTE is 5G).
    if (t & (1u << 15))
        return QStringLiteral("5G");
    if (t & (1u << 14 | 1u << 16 | 1u << 17))
        return QStringLiteral("4G");
    if (t & (0x1fu << 5 | 0x7u << 11))
        return QStringLiteral("3G");
    if (t & (0xfu << 1 | 1u << 10))
        return QStringLiteral("2G");
    return {};
}

QVariantList Vitals::shownSims(const Sims &sims)
{
    QVariantList out;
    for (const Sim &s : sims.list()) {
        // A modem without a SIM is there for emergency calls only.
        if (!s.card)
            continue;
        out << QVariantMap{{QStringLiteral("signal"), s.registered() ? s.signal : 0},
                           {QStringLiteral("network"), s.connected() ? networkName(s.technologies) : QString()}};
        if (out.size() == MaxSims)
            break;
    }
    return out;
}

void Vitals::updateSims()
{
    const QVariantList shown = shownSims(*m_sims);
    if (shown == m_shown)
        return;
    m_shown = shown;
    Q_EMIT simsChanged();
}
