// SPDX-License-Identifier: GPL-3.0-or-later
#include "sms.h"
#include "dbustypes.h"

#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QRandomGenerator>

static const QString Service = QStringLiteral("org.kde.spacebar.Daemon");
static const QString Path = QStringLiteral("/Daemon");
static const QString Interface = QStringLiteral("org.kde.spacebar.Daemon");

QString replySim(const QList<SmsMessage> &messages, const QStringList &sims)
{
    const SmsMessage *latest = nullptr;
    for (const SmsMessage &m : messages)
        if (!m.sentByMe && !m.sim.isEmpty() && (!latest || m.time > latest->time))
            latest = &m;
    return latest && sims.contains(latest->sim) ? latest->sim : QString();
}

SpacebarSms::SpacebarSms(QObject *parent)
    : SmsSource(parent)
    , m_watcher(new QDBusServiceWatcher(Service, QDBusConnection::sessionBus(), QDBusServiceWatcher::WatchForOwnerChange, this))
{
    DBusTypes::registerTypes();
    connect(m_watcher, &QDBusServiceWatcher::serviceOwnerChanged, this, [this](const QString &, const QString &, const QString &owner) {
        if (m_active)
            setAvailable(!owner.isEmpty());
    });
}

QString SpacebarSms::ownerApp() const
{
    return QStringLiteral("org.kde.spacebar");
}

void SpacebarSms::setAvailable(bool available)
{
    if (available == m_available)
        return;
    m_available = available;
    Q_EMIT availableChanged();
}

void SpacebarSms::setActive(bool active)
{
    if (active == m_active)
        return;
    m_active = active;
    auto bus = QDBusConnection::sessionBus();
    if (active) {
        bus.connect(Service, Path, Interface, QStringLiteral("messageAdded"), this, SLOT(onMessageAdded(QString, QString)));
        bus.connect(Service, Path, Interface, QStringLiteral("messageUpdated"), this, SLOT(onMessageUpdated(QString, QString)));
        setAvailable(bus.interface()->isServiceRegistered(Service));
    } else {
        bus.disconnect(Service, Path, Interface, QStringLiteral("messageAdded"), this, SLOT(onMessageAdded(QString, QString)));
        bus.disconnect(Service, Path, Interface, QStringLiteral("messageUpdated"), this, SLOT(onMessageUpdated(QString, QString)));
        setAvailable(false);
    }
}

static QStringList splitNumbers(const QString &numbers)
{
    return numbers.split(QLatin1Char('~'), Qt::SkipEmptyParts);
}

SmsChat SpacebarSms::chatFromMap(const QMap<QString, QString> &m)
{
    SmsChat c;
    c.numbers = splitNumbers(m.value(QStringLiteral("phoneNumberList")));
    c.lastText = m.value(QStringLiteral("lastMessage"));
    c.lastTime = QDateTime::fromString(m.value(QStringLiteral("lastDateTime")));
    c.lastSentByMe = m.value(QStringLiteral("lastSentByMe")).toInt() != 0;
    c.unread = m.value(QStringLiteral("unreadMessages")).toInt();
    c.sim = m.value(QStringLiteral("sim"));
    return c;
}

SmsMessage SpacebarSms::messageFromMap(const QMap<QString, QString> &m)
{
    SmsMessage s;
    s.id = m.value(QStringLiteral("id"));
    s.text = m.value(QStringLiteral("text"));
    s.time = QDateTime::fromString(m.value(QStringLiteral("datetime")));
    s.sentByMe = m.value(QStringLiteral("sentByMe")).toInt() != 0;
    s.read = m.value(QStringLiteral("read")).toInt() != 0;
    s.from = m.value(QStringLiteral("fromNumber"));
    s.state = m.value(QStringLiteral("deliveryStatus")).toInt();
    s.sim = m.value(QStringLiteral("sim"));
    s.attachment = !m.value(QStringLiteral("attachments")).isEmpty();
    return s;
}

void SpacebarSms::fetchChats()
{
    if (!m_active)
        return;
    auto msg = QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("chats"));
    msg << QStringList();
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, 10000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        QDBusPendingReply<StringMapList> reply = *call;
        if (!reply.isValid() || !m_active)
            return;
        QList<SmsChat> chats;
        for (const auto &m : reply.value())
            chats << chatFromMap(m);
        Q_EMIT chatsFetched(chats);
    });
}

void SpacebarSms::fetchMessages(const QStringList &numbers, int limit)
{
    if (!m_active)
        return;
    auto msg = QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("messagesForNumber"));
    msg << numbers << QString() << limit;
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, 10000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, numbers](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        QDBusPendingReply<StringMapList> reply = *call;
        if (!reply.isValid() || !m_active)
            return;
        QList<SmsMessage> messages;
        for (const auto &m : reply.value())
            messages << messageFromMap(m);
        // The daemon returns the newest first.
        std::reverse(messages.begin(), messages.end());
        Q_EMIT messagesFetched(numbers, messages);
    });
}

void SpacebarSms::send(const QStringList &numbers, const QString &text, const QStringList &sims)
{
    if (sims.size() < 2) {
        sendThrough(numbers, text, QString());
        return;
    }
    auto msg = QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("messagesForNumber"));
    msg << numbers << QString() << 50;
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, 5000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, numbers, text, sims](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        QDBusPendingReply<StringMapList> reply = *call;
        QList<SmsMessage> messages;
        if (reply.isValid())
            for (const auto &m : reply.value())
                messages << messageFromMap(m);
        sendThrough(numbers, text, replySim(messages, sims));
    });
}

void SpacebarSms::sendThrough(const QStringList &numbers, const QString &text, const QString &sim)
{
    // Message ids of the daemon: ten letters or digits.
    static const QString chars = QStringLiteral("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890");
    QString id;
    for (int i = 0; i < 10; ++i)
        id += chars.at(QRandomGenerator::global()->bounded(chars.size()));
    auto msg = QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("sendMessage"));
    msg << numbers.join(QLatin1Char('~')) << id << text << QStringList() << qint64(0) << sim;
    QDBusConnection::sessionBus().asyncCall(msg, 30000);
}

void SpacebarSms::markRead(const QStringList &numbers)
{
    auto msg = QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("markChatAsRead"));
    msg << numbers;
    QDBusConnection::sessionBus().asyncCall(msg);
}

void SpacebarSms::onMessageAdded(const QString &numbers, const QString &)
{
    Q_EMIT conversationChanged(splitNumbers(numbers), true);
}

void SpacebarSms::onMessageUpdated(const QString &numbers, const QString &)
{
    Q_EMIT conversationChanged(splitNumbers(numbers), false);
}
