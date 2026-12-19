// SPDX-License-Identifier: GPL-3.0-or-later
#include "telephony.h"
#include "dbustypes.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusVariant>
#include <KConfigGroup>
#include <KSharedConfig>
#include <QTimer>

static const QString MM = QStringLiteral("org.freedesktop.ModemManager1");
static const QString MMPath = QStringLiteral("/org/freedesktop/ModemManager1");
static const QString ModemIface = QStringLiteral("org.freedesktop.ModemManager1.Modem");
static const QString SimIface = QStringLiteral("org.freedesktop.ModemManager1.Sim");
static const QString Voice = QStringLiteral("org.freedesktop.ModemManager1.Modem.Voice");
static const QString CallIface = QStringLiteral("org.freedesktop.ModemManager1.Call");
static const QString Props = QStringLiteral("org.freedesktop.DBus.Properties");
static const QString ObjectManager = QStringLiteral("org.freedesktop.DBus.ObjectManager");

Telephony::Telephony(QObject *parent)
    : QObject(parent)
{
    DBusTypes::registerTypes();
}

static QHash<QString, QString> objects_sims(const ManagedObjects &objects, const QStringList &modems)
{
    QHash<QString, QString> sims;
    for (const QString &m : modems) {
        const QString sim = objects.value(QDBusObjectPath(m)).value(ModemIface).value(QStringLiteral("Sim")).value<QDBusObjectPath>().path();
        if (sim.size() > 1)
            sims.insert(m, sim);
    }
    return sims;
}

void Telephony::setActive(bool active)
{
    if (active == m_active)
        return;
    m_active = active;
    auto bus = QDBusConnection::systemBus();
    if (active) {
        bus.connect(MM, MMPath, ObjectManager, QStringLiteral("InterfacesAdded"), this, SLOT(onInterfacesChanged()));
        bus.connect(MM, MMPath, ObjectManager, QStringLiteral("InterfacesRemoved"), this, SLOT(onInterfacesChanged()));
        findModem();
    } else {
        bus.disconnect(MM, MMPath, ObjectManager, QStringLiteral("InterfacesAdded"), this, SLOT(onInterfacesChanged()));
        bus.disconnect(MM, MMPath, ObjectManager, QStringLiteral("InterfacesRemoved"), this, SLOT(onInterfacesChanged()));
        setModems({}, QString());
    }
}

void Telephony::onInterfacesChanged()
{
    findModem();
}

void Telephony::findModem()
{
    auto msg = QDBusMessage::createMethodCall(MM, MMPath, ObjectManager, QStringLiteral("GetManagedObjects"));
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(msg, 5000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        QDBusPendingReply<ManagedObjects> reply = *call;
        if (!m_active)
            return;
        // A dual SIM modem has one object per SIM: calls of all of them are
        // followed; a new call goes out through the first one registered in
        // a network.
        QStringList modems;
        QString dial;
        if (reply.isValid()) {
            const ManagedObjects objects = reply.value();
            for (auto it = objects.cbegin(); it != objects.cend(); ++it) {
                if (it.value().contains(Voice))
                    modems << it.key().path();
            }
            modems.sort();
            for (const QString &m : std::as_const(modems)) {
                // MM_MODEM_STATE_REGISTERED and above
                if (objects.value(QDBusObjectPath(m)).value(ModemIface).value(QStringLiteral("State")).toInt() >= 8) {
                    dial = m;
                    break;
                }
            }
            if (dial.isEmpty() && !modems.isEmpty())
                dial = modems.first();
        }
        setModems(modems, dial);
        if (modems.size() > 1)
            findDefaultSim(objects_sims(reply.isValid() ? reply.value() : ManagedObjects(), modems));
    });
}

// The SIM chosen for calls on the phone (dialer and settings keep its ICCID
// in simidentitiesrc) decides which modem a new call goes out through.
void Telephony::findDefaultSim(const QHash<QString, QString> &simOfModem)
{
    const QString wanted = KConfigGroup(KSharedConfig::openConfig(QStringLiteral("simidentitiesrc"), KConfig::NoGlobals), QStringLiteral("Defaults"))
                               .readEntry("Sim", QString());
    if (wanted.isEmpty())
        return;
    for (auto it = simOfModem.cbegin(); it != simOfModem.cend(); ++it) {
        auto msg = QDBusMessage::createMethodCall(MM, it.value(), Props, QStringLiteral("Get"));
        msg << SimIface << QStringLiteral("SimIdentifier");
        auto *w = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(msg, 5000), this);
        const QString modem = it.key();
        connect(w, &QDBusPendingCallWatcher::finished, this, [this, modem, wanted](QDBusPendingCallWatcher *call) {
            call->deleteLater();
            QDBusPendingReply<QDBusVariant> reply = *call;
            if (reply.isValid() && reply.value().variant().toString() == wanted && m_modems.contains(modem))
                m_modem = modem;
        });
    }
}

void Telephony::setModems(const QStringList &modems, const QString &dial)
{
    m_modem = dial;
    if (modems == m_modems)
        return;
    auto bus = QDBusConnection::systemBus();
    for (const QString &modem : std::as_const(m_modems)) {
        bus.disconnect(MM, modem, Voice, QStringLiteral("CallAdded"), this, SLOT(onCallAdded(QDBusObjectPath)));
        bus.disconnect(MM, modem, Voice, QStringLiteral("CallDeleted"), this, SLOT(onCallDeleted(QDBusObjectPath)));
    }
    for (auto it = m_calls.cbegin(); it != m_calls.cend(); ++it)
        bus.disconnect(MM, it.key(), Props, QStringLiteral("PropertiesChanged"), this, SLOT(onCallProperties(QString, QVariantMap, QStringList)));
    m_calls.clear();
    m_modems = modems;
    for (const QString &modem : std::as_const(m_modems)) {
        bus.connect(MM, modem, Voice, QStringLiteral("CallAdded"), this, SLOT(onCallAdded(QDBusObjectPath)));
        bus.connect(MM, modem, Voice, QStringLiteral("CallDeleted"), this, SLOT(onCallDeleted(QDBusObjectPath)));
        auto msg = QDBusMessage::createMethodCall(MM, modem, Voice, QStringLiteral("ListCalls"));
        auto *w = new QDBusPendingCallWatcher(bus.asyncCall(msg, 5000), this);
        connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *call) {
            call->deleteLater();
            QDBusPendingReply<QList<QDBusObjectPath>> reply = *call;
            if (reply.isValid())
                for (const auto &p : reply.value())
                    onCallAdded(p);
        });
    }
    Q_EMIT availableChanged();
    Q_EMIT callChanged();
}

void Telephony::onCallAdded(const QDBusObjectPath &p)
{
    const QString path = p.path();
    if (m_calls.contains(path))
        return;
    m_calls.insert(path, Call());
    QDBusConnection::systemBus().connect(MM, path, Props, QStringLiteral("PropertiesChanged"), this,
                                         SLOT(onCallProperties(QString, QVariantMap, QStringList)));
    readCall(path);
}

void Telephony::onCallDeleted(const QDBusObjectPath &p)
{
    const QString path = p.path();
    QDBusConnection::systemBus().disconnect(MM, path, Props, QStringLiteral("PropertiesChanged"), this,
                                            SLOT(onCallProperties(QString, QVariantMap, QStringList)));
    if (m_calls.remove(path)) {
        Q_EMIT callChanged();
        Q_EMIT callEnded();
    }
}

void Telephony::readCall(const QString &path)
{
    auto msg = QDBusMessage::createMethodCall(MM, path, Props, QStringLiteral("GetAll"));
    msg << CallIface;
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(msg, 5000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, path](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        QDBusPendingReply<QVariantMap> reply = *call;
        if (reply.isValid())
            applyCall(path, reply.value());
    });
}

void Telephony::onCallProperties(const QString &interface, const QVariantMap &changed, const QStringList &)
{
    if (interface == CallIface)
        applyCall(message().path(), changed);
}

void Telephony::applyCall(const QString &path, const QVariantMap &props)
{
    auto it = m_calls.find(path);
    if (it == m_calls.end())
        return;
    const int before = it->state;
    if (props.contains(QStringLiteral("State")))
        it->state = props.value(QStringLiteral("State")).toInt();
    if (props.contains(QStringLiteral("Direction")))
        it->incoming = props.value(QStringLiteral("Direction")).toInt() == 1;
    if (props.contains(QStringLiteral("Number")))
        it->number = props.value(QStringLiteral("Number")).toString();
    if (it->state == Active && before != Active)
        it->activeSince = QDateTime::currentDateTime();
    Q_EMIT callChanged();
    if (it->state == Terminated && before != Terminated)
        Q_EMIT callEnded();
}

QString Telephony::current() const
{
    // Ringing first, then the active call, then any other live call.
    static const int order[] = {RingingIn, Waiting, Active, Dialing, RingingOut, Held};
    for (int s : order)
        for (auto it = m_calls.cbegin(); it != m_calls.cend(); ++it)
            if (it->state == s)
                return it.key();
    return {};
}

int Telephony::callState() const
{
    const QString c = current();
    return c.isEmpty() ? None : m_calls.value(c).state;
}

QString Telephony::callNumber() const
{
    return m_calls.value(current()).number;
}

bool Telephony::callIncoming() const
{
    return m_calls.value(current()).incoming;
}

QDateTime Telephony::activeSince() const
{
    return m_calls.value(current()).activeSince;
}

void Telephony::dial(const QString &number)
{
    if (m_modem.isEmpty() || number.isEmpty())
        return;
    auto msg = QDBusMessage::createMethodCall(MM, m_modem, Voice, QStringLiteral("CreateCall"));
    msg << QVariantMap{{QStringLiteral("number"), number}};
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(msg, 10000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        QDBusPendingReply<QDBusObjectPath> reply = *call;
        if (!reply.isValid()) {
            qWarning("call not created: %s", qPrintable(reply.error().message()));
            return;
        }
        const QString path = reply.value().path();
        onCallAdded(reply.value());
        // The telephony service of Plasma Mobile starts every new outgoing
        // call; without it the call is started here.
        QTimer::singleShot(1500, this, [this, path] {
            if (m_calls.contains(path) && m_calls.value(path).state == None)
                QDBusConnection::systemBus().asyncCall(QDBusMessage::createMethodCall(MM, path, CallIface, QStringLiteral("Start")), 30000);
        });
    });
}

void Telephony::accept()
{
    for (auto it = m_calls.cbegin(); it != m_calls.cend(); ++it)
        if (it->state == RingingIn || it->state == Waiting) {
            QDBusConnection::systemBus().asyncCall(QDBusMessage::createMethodCall(MM, it.key(), CallIface, QStringLiteral("Accept")), 10000);
            return;
        }
}

void Telephony::hangUp()
{
    const QString c = current();
    if (!c.isEmpty())
        QDBusConnection::systemBus().asyncCall(QDBusMessage::createMethodCall(MM, c, CallIface, QStringLiteral("Hangup")), 10000);
}
