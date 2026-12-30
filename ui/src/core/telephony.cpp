// SPDX-License-Identifier: GPL-3.0-or-later
#include "telephony.h"
#include "dbustypes.h"
#include "sims.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusVariant>

#include <algorithm>
#include <memory>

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
    , m_sims(new Sims(this))
{
    DBusTypes::registerTypes();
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
        // All modems, also those that cannot make calls.
        bus.connect(MM, QString(), Props, QStringLiteral("PropertiesChanged"), {ModemIface}, QString(), this, SLOT(onModemProperties(QString, QVariantMap, QStringList)));
        findModems();
    } else {
        bus.disconnect(MM, QString(), Props, QStringLiteral("PropertiesChanged"), {ModemIface}, QString(), this, SLOT(onModemProperties(QString, QVariantMap, QStringList)));
        bus.disconnect(MM, MMPath, ObjectManager, QStringLiteral("InterfacesAdded"), this, SLOT(onInterfacesChanged()));
        bus.disconnect(MM, MMPath, ObjectManager, QStringLiteral("InterfacesRemoved"), this, SLOT(onInterfacesChanged()));
        ++m_search;
        setModems({});
        m_sims->set({});
    }
}

void Telephony::onInterfacesChanged()
{
    findModems();
}

void Telephony::onModemProperties(const QString &interface, const QVariantMap &changed, const QStringList &)
{
    if (interface != ModemIface)
        return;
    // Another SIM in the modem.
    if (changed.contains(QStringLiteral("Sim")) || changed.contains(QStringLiteral("PrimarySimSlot")))
        findModems();
    else {
        // SIMs that are still being read get it as well.
        for (Sim &s : m_reading)
            if (s.modem == message().path())
                s.readReception(changed);
        m_sims->updateReception(message().path(), changed);
    }
}

void Telephony::findModems()
{
    const int search = ++m_search;
    auto msg = QDBusMessage::createMethodCall(MM, MMPath, ObjectManager, QStringLiteral("GetManagedObjects"));
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(msg, 5000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, search](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        QDBusPendingReply<ManagedObjects> reply = *call;
        if (!m_active || search != m_search)
            return;
        // A dual SIM modem has one object per SIM: calls of all of them are
        // followed.
        QStringList modems;
        QList<Sim> sims;
        QStringList simPaths;
        if (reply.isValid()) {
            const ManagedObjects objects = reply.value();
            for (auto it = objects.cbegin(); it != objects.cend(); ++it) {
                const QString path = it.key().path();
                const bool voice = it.value().contains(Voice);
                if (voice)
                    modems << path;
                const QVariantMap modem = it.value().value(ModemIface);
                const QString simPath = modem.value(QStringLiteral("Sim")).value<QDBusObjectPath>().path();
                // Without a SIM (path "/") only for emergency calls.
                if (simPath.size() <= 1 && !voice)
                    continue;
                Sim sim;
                sim.modem = path;
                sim.slot = int(modem.value(QStringLiteral("PrimarySimSlot")).toUInt());
                sim.voice = voice;
                sim.card = simPath.size() > 1;
                sim.readReception(modem);
                sims << sim;
                simPaths << simPath;
            }
        }
        setModems(modems);
        readSims(sims, simPaths);
    });
}

void Telephony::readSims(const QList<Sim> &sims, const QStringList &paths)
{
    m_reading.clear();
    // Modems without a SIM do not count beside one with a SIM.
    const bool any = std::any_of(paths.cbegin(), paths.cend(), [](const QString &p) { return p.size() > 1; });
    QStringList read;
    for (int i = 0; i < sims.size(); ++i)
        if (!any || paths.at(i).size() > 1) {
            m_reading << sims.at(i);
            read << paths.at(i);
        }
    if (!any) {
        m_sims->set(m_reading);
        return;
    }
    auto open = std::make_shared<int>(int(read.size()));
    const int search = m_search;
    for (int i = 0; i < read.size(); ++i) {
        auto msg = QDBusMessage::createMethodCall(MM, read.at(i), Props, QStringLiteral("GetAll"));
        msg << SimIface;
        auto *w = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(msg, 5000), this);
        connect(w, &QDBusPendingCallWatcher::finished, this, [this, open, search, i](QDBusPendingCallWatcher *call) {
            call->deleteLater();
            if (!m_active || search != m_search)
                return;
            QDBusPendingReply<QVariantMap> reply = *call;
            if (reply.isValid()) {
                m_reading[i].id = reply.value().value(QStringLiteral("SimIdentifier")).toString();
                m_reading[i].operatorName = reply.value().value(QStringLiteral("OperatorName")).toString();
            }
            if (--*open == 0)
                m_sims->set(m_reading);
        });
    }
}

void Telephony::setModems(const QStringList &modems)
{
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
        connect(w, &QDBusPendingCallWatcher::finished, this, [this, modem](QDBusPendingCallWatcher *call) {
            call->deleteLater();
            QDBusPendingReply<QList<QDBusObjectPath>> reply = *call;
            if (reply.isValid())
                for (const auto &p : reply.value())
                    addCall(p.path(), modem);
        });
    }
    Q_EMIT availableChanged();
    Q_EMIT callChanged();
}

void Telephony::onCallAdded(const QDBusObjectPath &p)
{
    addCall(p.path(), message().path());
}

void Telephony::addCall(const QString &path, const QString &modem)
{
    // An answer may come after the modem is gone.
    if (m_calls.contains(path) || !m_modems.contains(modem))
        return;
    Call entry;
    entry.modem = modem;
    m_calls.insert(path, entry);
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

QString Telephony::callSim() const
{
    return m_sims->simOfModem(m_calls.value(current()).modem);
}

void Telephony::dial(const QString &number, const QString &sim)
{
    if (number.isEmpty())
        return;
    QString modem = m_sims->modemFor(sim);
    // The SIMs are not read yet.
    if (modem.isEmpty() && !m_modems.isEmpty())
        modem = m_modems.first();
    if (modem.isEmpty()) {
        Q_EMIT callFailed();
        return;
    }
    auto msg = QDBusMessage::createMethodCall(MM, modem, Voice, QStringLiteral("CreateCall"));
    msg << QVariantMap{{QStringLiteral("number"), number}};
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(msg, 10000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, modem](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        QDBusPendingReply<QDBusObjectPath> reply = *call;
        if (!reply.isValid()) {
            qWarning("call not created: %s", qPrintable(reply.error().message()));
            Q_EMIT callFailed();
            return;
        }
        const QString path = reply.value().path();
        addCall(path, modem);
        // Whoever creates a call starts it. Some telephony services start
        // calls of others as well; ModemManager refuses the second start
        // before anything is dialled, and it ends a call that fails.
        auto start = QDBusMessage::createMethodCall(MM, path, CallIface, QStringLiteral("Start"));
        auto *s = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(start, 30000), this);
        connect(s, &QDBusPendingCallWatcher::finished, this, [](QDBusPendingCallWatcher *started) {
            started->deleteLater();
            if (started->isError())
                qInfo("call not started here: %s", qPrintable(started->error().message()));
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
