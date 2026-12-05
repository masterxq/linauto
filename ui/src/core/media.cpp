// SPDX-License-Identifier: GPL-3.0-or-later
#include "media.h"
#include "dbustypes.h"

#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDateTime>
#include <QFileInfo>
#include <QTimer>

static const QString Prefix = QStringLiteral("org.mpris.MediaPlayer2.");
static const QString Path = QStringLiteral("/org/mpris/MediaPlayer2");
static const QString Root = QStringLiteral("org.mpris.MediaPlayer2");
static const QString PlayerIface = QStringLiteral("org.mpris.MediaPlayer2.Player");
static const QString Props = QStringLiteral("org.freedesktop.DBus.Properties");
/// Largest cover picture file.
static const qint64 MaxPicture = 32 * 1024 * 1024;

Media::Media(QObject *parent)
    : QObject(parent)
    , m_poll(new QTimer(this))
{
    m_poll->setInterval(1000);
    connect(m_poll, &QTimer::timeout, this, &Media::pollPosition);
}

void Media::setActive(bool active)
{
    if (active == m_active)
        return;
    m_active = active;
    auto bus = QDBusConnection::sessionBus();
    if (active) {
        bus.connect(QStringLiteral("org.freedesktop.DBus"), QStringLiteral("/org/freedesktop/DBus"), QStringLiteral("org.freedesktop.DBus"),
                    QStringLiteral("NameOwnerChanged"), this, SLOT(onNameOwnerChanged(QString, QString, QString)));
        // One match for all players: their objects share the path.
        bus.connect(QString(), Path, Props, QStringLiteral("PropertiesChanged"), this, SLOT(onPropertiesChanged(QString, QVariantMap, QStringList)));
        const QStringList names = bus.interface()->registeredServiceNames().value();
        for (const QString &n : names)
            if (n.startsWith(Prefix))
                addPlayer(n, bus.interface()->serviceOwner(n).value());
    } else {
        bus.disconnect(QStringLiteral("org.freedesktop.DBus"), QStringLiteral("/org/freedesktop/DBus"), QStringLiteral("org.freedesktop.DBus"),
                       QStringLiteral("NameOwnerChanged"), this, SLOT(onNameOwnerChanged(QString, QString, QString)));
        bus.disconnect(QString(), Path, Props, QStringLiteral("PropertiesChanged"), this, SLOT(onPropertiesChanged(QString, QVariantMap, QStringList)));
        m_players.clear();
        m_current.clear();
        m_chosen.clear();
        m_poll->stop();
        Q_EMIT changed();
    }
}

void Media::onNameOwnerChanged(const QString &name, const QString &, const QString &newOwner)
{
    if (!name.startsWith(Prefix))
        return;
    removePlayer(name);
    if (!newOwner.isEmpty())
        addPlayer(name, newOwner);
}

void Media::addPlayer(const QString &service, const QString &owner)
{
    Player p;
    p.owner = owner;
    m_players.insert(service, p);
    for (const QString &iface : {Root, PlayerIface}) {
        auto msg = QDBusMessage::createMethodCall(service, Path, Props, QStringLiteral("GetAll"));
        msg << iface;
        auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, 3000), this);
        connect(w, &QDBusPendingCallWatcher::finished, this, [this, service](QDBusPendingCallWatcher *call) {
            call->deleteLater();
            QDBusPendingReply<QVariantMap> reply = *call;
            if (reply.isValid())
                apply(service, reply.value());
        });
    }
}

void Media::removePlayer(const QString &service)
{
    if (!m_players.remove(service))
        return;
    if (m_chosen == service)
        m_chosen.clear();
    pick();
    Q_EMIT changed();
}

void Media::onPropertiesChanged(const QString &interface, const QVariantMap &changed, const QStringList &)
{
    if (interface != PlayerIface && interface != Root)
        return;
    const QString sender = message().service();
    for (auto it = m_players.cbegin(); it != m_players.cend(); ++it)
        if (it->owner == sender) {
            apply(it.key(), changed);
            return;
        }
}

void Media::apply(const QString &service, const QVariantMap &props)
{
    auto it = m_players.find(service);
    if (it == m_players.end())
        return;
    if (props.contains(QStringLiteral("Identity")))
        it->identity = props.value(QStringLiteral("Identity")).toString();
    if (props.contains(QStringLiteral("PlaybackStatus"))) {
        const QString s = props.value(QStringLiteral("PlaybackStatus")).toString();
        if (s == QLatin1String("Playing") && it->status != s)
            it->playingSince = QDateTime::currentMSecsSinceEpoch();
        it->status = s;
    }
    if (props.contains(QStringLiteral("Metadata")))
        it->metadata = DBusTypes::plain(props.value(QStringLiteral("Metadata"))).toMap();
    if (props.contains(QStringLiteral("CanGoNext")))
        it->canNext = props.value(QStringLiteral("CanGoNext")).toBool();
    if (props.contains(QStringLiteral("CanGoPrevious")))
        it->canPrevious = props.value(QStringLiteral("CanGoPrevious")).toBool();
    if (props.contains(QStringLiteral("Position"))) {
        it->position = props.value(QStringLiteral("Position")).toLongLong() / 1e6;
        if (service == m_current)
            Q_EMIT positionChanged();
    }
    pick();
    Q_EMIT changed();
}

void Media::pick()
{
    QString best;
    if (m_players.contains(m_chosen)) {
        best = m_chosen;
    } else {
        qint64 since = -1;
        for (auto it = m_players.cbegin(); it != m_players.cend(); ++it) {
            if (it->status == QLatin1String("Playing") && it->playingSince > since) {
                since = it->playingSince;
                best = it.key();
            }
        }
        if (best.isEmpty())
            best = m_players.contains(m_current) ? m_current : (m_players.isEmpty() ? QString() : m_players.keys().first());
    }
    m_current = best;
    if (m_tracking && !m_current.isEmpty() && playing())
        m_poll->start();
    else
        m_poll->stop();
}

void Media::setTracking(bool tracking)
{
    if (tracking == m_tracking)
        return;
    m_tracking = tracking;
    pick();
    if (tracking)
        pollPosition();
    Q_EMIT trackingChanged();
}

void Media::pollPosition()
{
    if (m_current.isEmpty())
        return;
    auto msg = QDBusMessage::createMethodCall(m_current, Path, Props, QStringLiteral("Get"));
    msg << PlayerIface << QStringLiteral("Position");
    const QString service = m_current;
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, 1000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, service](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        QDBusPendingReply<QVariant> reply = *call;
        auto it = m_players.find(service);
        if (!reply.isValid() || it == m_players.end())
            return;
        it->position = reply.value().toLongLong() / 1e6;
        if (service == m_current)
            Q_EMIT positionChanged();
    });
}

const Media::Player *Media::cur() const
{
    auto it = m_players.constFind(m_current);
    return it == m_players.cend() ? nullptr : &*it;
}

QString Media::identity() const
{
    const Player *p = cur();
    if (!p)
        return {};
    return p->identity.isEmpty() ? m_current.mid(Prefix.size()) : p->identity;
}

QString Media::title() const
{
    const Player *p = cur();
    return p ? p->metadata.value(QStringLiteral("xesam:title")).toString() : QString();
}

QString Media::artist() const
{
    const Player *p = cur();
    if (!p)
        return {};
    const QVariant a = p->metadata.value(QStringLiteral("xesam:artist"));
    return a.metaType() == QMetaType::fromType<QString>() ? a.toString() : a.toStringList().join(QStringLiteral(", "));
}

QString Media::album() const
{
    const Player *p = cur();
    return p ? p->metadata.value(QStringLiteral("xesam:album")).toString() : QString();
}

QUrl Media::artUrl() const
{
    const Player *p = cur();
    if (!p)
        return {};
    const QUrl url(p->metadata.value(QStringLiteral("mpris:artUrl")).toString());
    // Local pictures only; a FIFO or device would block the image reader.
    if (!url.isLocalFile())
        return {};
    const QFileInfo file(url.toLocalFile());
    return file.isFile() && file.size() <= MaxPicture ? url : QUrl();
}

bool Media::playing() const
{
    const Player *p = cur();
    return p && p->status == QLatin1String("Playing");
}

bool Media::canNext() const
{
    const Player *p = cur();
    return p && p->canNext;
}

bool Media::canPrevious() const
{
    const Player *p = cur();
    return p && p->canPrevious;
}

double Media::length() const
{
    const Player *p = cur();
    return p ? p->metadata.value(QStringLiteral("mpris:length")).toLongLong() / 1e6 : 0;
}

double Media::position() const
{
    const Player *p = cur();
    return p ? p->position : 0;
}

QVariantList Media::players() const
{
    QVariantList list;
    QStringList keys = m_players.keys();
    keys.sort();
    for (const QString &k : keys) {
        const Player &p = m_players[k];
        list << QVariantMap{{QStringLiteral("service"), k}, {QStringLiteral("identity"), p.identity.isEmpty() ? k.mid(Prefix.size()) : p.identity}};
    }
    return list;
}

void Media::call(const QString &method)
{
    if (!m_current.isEmpty())
        QDBusConnection::sessionBus().asyncCall(QDBusMessage::createMethodCall(m_current, Path, PlayerIface, method), 3000);
}

void Media::playPause()
{
    call(QStringLiteral("PlayPause"));
}

void Media::next()
{
    call(QStringLiteral("Next"));
}

void Media::previous()
{
    call(QStringLiteral("Previous"));
}

void Media::choose(const QString &service)
{
    m_chosen = service;
    pick();
    Q_EMIT changed();
}
