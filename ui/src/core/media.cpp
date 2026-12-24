// SPDX-License-Identifier: GPL-3.0-or-later
#include "media.h"
#include "dbustypes.h"

#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusObjectPath>
#include <QDBusVariant>
#include <QDateTime>
#include <QFileInfo>
#include <QTimer>

static const QString Prefix = QStringLiteral("org.mpris.MediaPlayer2.");
static const QString Path = QStringLiteral("/org/mpris/MediaPlayer2");
static const QString Root = QStringLiteral("org.mpris.MediaPlayer2");
static const QString PlayerIface = QStringLiteral("org.mpris.MediaPlayer2.Player");
static const QString Props = QStringLiteral("org.freedesktop.DBus.Properties");
static const QString Session = QStringLiteral("org.linauto.Session");
static const QString SessionPath = QStringLiteral("/org/linauto/Session");
static const QString SessionIface = QStringLiteral("org.linauto.Media1");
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
        bus.connect(Session, SessionPath, Props, QStringLiteral("PropertiesChanged"), this, SLOT(onSessionChanged(QString, QVariantMap, QStringList)));
        bus.connect(Session, SessionPath, SessionIface, QStringLiteral("ShowMedia"), this, SIGNAL(showRequested()));
        bus.connect(Session, SessionPath, SessionIface, QStringLiteral("StartFailed"), this, SIGNAL(startFailed(QString, QString)));
        readSession();
        bus.connect(QStringLiteral("org.freedesktop.DBus"), QStringLiteral("/org/freedesktop/DBus"), QStringLiteral("org.freedesktop.DBus"),
                    QStringLiteral("NameOwnerChanged"), this, SLOT(onNameOwnerChanged(QString, QString, QString)));
        // One match for all players: their objects share the path.
        bus.connect(QString(), Path, Props, QStringLiteral("PropertiesChanged"), this, SLOT(onPropertiesChanged(QString, QVariantMap, QStringList)));
        const QStringList names = bus.interface()->registeredServiceNames().value();
        for (const QString &n : names)
            if (n.startsWith(Prefix))
                addPlayer(n, bus.interface()->serviceOwner(n).value());
    } else {
        bus.disconnect(Session, SessionPath, Props, QStringLiteral("PropertiesChanged"), this, SLOT(onSessionChanged(QString, QVariantMap, QStringList)));
        bus.disconnect(Session, SessionPath, SessionIface, QStringLiteral("ShowMedia"), this, SIGNAL(showRequested()));
        bus.disconnect(Session, SessionPath, SessionIface, QStringLiteral("StartFailed"), this, SIGNAL(startFailed(QString, QString)));
        m_session = false;
        m_sessionPlayer.clear();
        m_starting.clear();
        m_last.clear();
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

void Media::readSession()
{
    auto msg = QDBusMessage::createMethodCall(Session, SessionPath, Props, QStringLiteral("GetAll"));
    msg << SessionIface;
    msg.setAutoStartService(false);
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, 3000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        QDBusPendingReply<QVariantMap> reply = *call;
        if (reply.isValid() && m_active)
            applySession(reply.value());
    });
}

void Media::onSessionChanged(const QString &interface, const QVariantMap &changed, const QStringList &)
{
    if (interface == SessionIface)
        applySession(changed);
}

void Media::applySession(const QVariantMap &props)
{
    m_session = true;
    if (props.contains(QStringLiteral("Player")))
        m_sessionPlayer = props.value(QStringLiteral("Player")).toString();
    if (props.contains(QStringLiteral("Starting")))
        m_starting = props.value(QStringLiteral("Starting")).toString();
    if (props.contains(QStringLiteral("Last")))
        m_last = DBusTypes::plain(props.value(QStringLiteral("Last"))).toMap();
    pick();
    Q_EMIT changed();
}

void Media::toSession(const QString &method, const QVariantList &args)
{
    auto msg = QDBusMessage::createMethodCall(Session, SessionPath, SessionIface, method);
    msg.setArguments(args);
    msg.setAutoStartService(false);
    QDBusConnection::sessionBus().asyncCall(msg, 3000);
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
    if (props.contains(QStringLiteral("DesktopEntry"))) {
        it->app = props.value(QStringLiteral("DesktopEntry")).toString();
        if (it->app.endsWith(QLatin1String(".desktop")))
            it->app.chop(8);
    }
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
    if (props.contains(QStringLiteral("CanSeek")))
        it->canSeek = props.value(QStringLiteral("CanSeek")).toBool();
    if (props.contains(QStringLiteral("Shuffle"))) {
        it->hasShuffle = true;
        it->shuffle = props.value(QStringLiteral("Shuffle")).toBool();
    }
    if (props.contains(QStringLiteral("LoopStatus")))
        it->loop = props.value(QStringLiteral("LoopStatus")).toString();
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
    if (m_session) {
        // What is remembered is shown while no player is meant.
        if (m_players.contains(m_sessionPlayer))
            best = m_sessionPlayer;
    } else if (m_players.contains(m_chosen)) {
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
        return last("name").toString();
    return p->identity.isEmpty() ? m_current.mid(Prefix.size()) : p->identity;
}

bool Media::loading() const
{
    const Player *p = cur();
    return p && !p->app.isEmpty() && p->app == last("app").toString() && p->metadata.value(QStringLiteral("xesam:title")).toString().isEmpty();
}

QString Media::title() const
{
    const Player *p = cur();
    return p && !loading() ? p->metadata.value(QStringLiteral("xesam:title")).toString() : last("title").toString();
}

QString Media::artist() const
{
    const Player *p = cur();
    if (!p || loading())
        return last("artist").toString();
    const QVariant a = p->metadata.value(QStringLiteral("xesam:artist"));
    return a.metaType() == QMetaType::fromType<QString>() ? a.toString() : a.toStringList().join(QStringLiteral(", "));
}

QString Media::album() const
{
    const Player *p = cur();
    return p && !loading() ? p->metadata.value(QStringLiteral("xesam:album")).toString() : last("album").toString();
}

QUrl Media::artUrl() const
{
    const Player *p = cur();
    const QUrl url = p && !loading() ? QUrl(p->metadata.value(QStringLiteral("mpris:artUrl")).toString()) : QUrl::fromLocalFile(last("art").toString());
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

bool Media::canSeek() const
{
    const Player *p = cur();
    return p && p->canSeek && length() > 0;
}

bool Media::canShuffle() const
{
    const Player *p = cur();
    return p && p->hasShuffle;
}

bool Media::shuffle() const
{
    const Player *p = cur();
    return p && p->shuffle;
}

bool Media::canRepeat() const
{
    const Player *p = cur();
    return p && !p->loop.isEmpty();
}

int Media::repeat() const
{
    const Player *p = cur();
    if (!p || p->loop == QLatin1String("None") || p->loop.isEmpty())
        return 0;
    return p->loop == QLatin1String("Track") ? 2 : 1;
}

QString Media::app() const
{
    const Player *p = cur();
    return p ? p->app : last("app").toString();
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
        list << QVariantMap{{QStringLiteral("service"), k}, {QStringLiteral("app"), p.app}, {QStringLiteral("identity"), p.identity.isEmpty() ? k.mid(Prefix.size()) : p.identity}};
    }
    return list;
}

void Media::call(const QString &method)
{
    if (!m_current.isEmpty())
        QDBusConnection::sessionBus().asyncCall(QDBusMessage::createMethodCall(m_current, Path, PlayerIface, method), 3000);
}

void Media::set(const QString &property, const QVariant &value)
{
    if (m_current.isEmpty())
        return;
    auto msg = QDBusMessage::createMethodCall(m_current, Path, Props, QStringLiteral("Set"));
    msg << PlayerIface << property << QVariant::fromValue(QDBusVariant(value));
    QDBusConnection::sessionBus().asyncCall(msg, 3000);
}

void Media::playPause()
{
    if (m_session)
        toSession(QStringLiteral("PlayPause"));
    else
        call(QStringLiteral("PlayPause"));
}

void Media::play()
{
    if (m_session)
        toSession(QStringLiteral("Play"));
    else
        call(QStringLiteral("Play"));
}

void Media::pause()
{
    if (m_session)
        toSession(QStringLiteral("Pause"));
    else
        call(QStringLiteral("Pause"));
}

void Media::next()
{
    if (m_session)
        toSession(QStringLiteral("Next"));
    else
        call(QStringLiteral("Next"));
}

void Media::previous()
{
    if (m_session)
        toSession(QStringLiteral("Previous"));
    else
        call(QStringLiteral("Previous"));
}

void Media::choose(const QString &service)
{
    if (m_session) {
        toSession(QStringLiteral("Choose"), {service});
        return;
    }
    m_chosen = service;
    pick();
    Q_EMIT changed();
}

void Media::select(const QString &appId)
{
    if (m_session)
        toSession(QStringLiteral("Select"), {appId});
}

void Media::seek(double seconds)
{
    const Player *p = cur();
    if (!p || !canSeek())
        return;
    seconds = qBound(0.0, seconds, length());
    // The track the user sees; a player ignores the call for another one.
    const QVariant track = p->metadata.value(QStringLiteral("mpris:trackid"));
    const QString id = track.canConvert<QDBusObjectPath>() && track.metaType() == QMetaType::fromType<QDBusObjectPath>()
        ? track.value<QDBusObjectPath>().path()
        : track.toString();
    if (!id.startsWith(QLatin1Char('/')))
        return;
    auto msg = QDBusMessage::createMethodCall(m_current, Path, PlayerIface, QStringLiteral("SetPosition"));
    msg << QVariant::fromValue(QDBusObjectPath(id)) << qlonglong(seconds * 1e6);
    QDBusConnection::sessionBus().asyncCall(msg, 3000);
    m_players[m_current].position = seconds;
    Q_EMIT positionChanged();
}

void Media::toggleShuffle()
{
    set(QStringLiteral("Shuffle"), !shuffle());
}

void Media::nextRepeat()
{
    static const QStringList states{QStringLiteral("None"), QStringLiteral("Playlist"), QStringLiteral("Track")};
    set(QStringLiteral("LoopStatus"), states[(repeat() + 1) % 3]);
}
