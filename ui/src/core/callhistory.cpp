// SPDX-License-Identifier: GPL-3.0-or-later
#include "callhistory.h"
#include "dbustypes.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>

static const QString Service = QStringLiteral("org.kde.telephony.CallHistoryDatabase");
static const QString Path = QStringLiteral("/org/kde/telephony/CallHistoryDatabase/tel/mm");
static const QString Interface = QStringLiteral("org.kde.telephony.CallHistoryDatabase");

DialerCallHistory::DialerCallHistory(QObject *parent)
    : CallHistorySource(parent)
{
}

void DialerCallHistory::setActive(bool active)
{
    if (active == m_active)
        return;
    m_active = active;
    auto bus = QDBusConnection::sessionBus();
    if (active)
        bus.connect(Service, Path, Interface, QStringLiteral("callsChanged"), this, SLOT(onChanged()));
    else
        bus.disconnect(Service, Path, Interface, QStringLiteral("callsChanged"), this, SLOT(onChanged()));
}

void DialerCallHistory::onChanged()
{
    Q_EMIT changed();
}

// Call directions and states of the telephony service.
enum { DirectionIncoming = 1 };

CallRecord DialerCallHistory::fromDBus(const QVariant &entry)
{
    CallRecord r;
    QVariantList fields = DBusTypes::plain(entry).toList();
    if (fields.size() == 1 && fields.first().metaType() == QMetaType::fromType<QVariantMap>()) {
        const QVariantMap m = fields.first().toMap();
        r.number = m.value(QStringLiteral("communicationWith")).toString();
        r.incoming = m.value(QStringLiteral("direction")).toInt() == DirectionIncoming;
        r.time = QDateTime::fromSecsSinceEpoch(m.value(QStringLiteral("startedAt")).toLongLong());
        r.duration = m.value(QStringLiteral("duration")).toInt();
        r.sim = m.value(QStringLiteral("account")).toString();
    } else if (fields.size() >= 11) {
        // (id, protocol, provider, account, communicationWith, (direction),
        //  (state), (stateReason), callAttemptDuration, startedAt, duration)
        auto inner = [](const QVariant &v) {
            const QVariantList l = v.toList();
            return l.isEmpty() ? v.toInt() : l.first().toInt();
        };
        r.number = fields.at(4).toString();
        r.incoming = inner(fields.at(5)) == DirectionIncoming;
        r.time = QDateTime::fromSecsSinceEpoch(fields.at(9).toLongLong());
        r.duration = fields.at(10).toInt();
        r.sim = fields.at(3).toString();
    }
    r.missed = r.incoming && r.duration <= 0;
    r.unanswered = !r.incoming && r.duration <= 0;
    return r;
}

void DialerCallHistory::fetch()
{
    if (!m_active)
        return;
    auto msg = QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("fetchCalls"));
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, 10000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        const QDBusMessage reply = call->reply();
        if (reply.type() != QDBusMessage::ReplyMessage || reply.arguments().isEmpty() || !m_active)
            return;
        QList<CallRecord> calls;
        for (const QVariant &e : DBusTypes::plain(reply.arguments().first()).toList()) {
            const CallRecord r = fromDBus(e);
            if (!r.number.isEmpty())
                calls << r;
        }
        std::sort(calls.begin(), calls.end(), [](const CallRecord &a, const CallRecord &b) { return a.time > b.time; });
        Q_EMIT fetched(calls);
    });
}
