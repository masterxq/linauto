// SPDX-License-Identifier: GPL-3.0-or-later
#include "notifications.h"

#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusServiceWatcher>
#include <QFileInfo>
#include <QUrl>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QRegularExpression>

static const QString Server = QStringLiteral("org.freedesktop.Notifications");
static const QString ServerPath = QStringLiteral("/org/freedesktop/Notifications");
static const QString Manager = QStringLiteral("org.kde.NotificationManager");
/// Most notifications kept while a car is connected.
static const int Keep = 50;
/// Longest texts kept (characters): titles and names, bodies.
static const int MaxTitle = 200;
static const int MaxBody = 2000;
/// Largest icon file.
static const qint64 MaxIcon = 4 * 1024 * 1024;

Notifications::Notifications(QObject *parent)
    : QObject(parent)
{
    auto *watcher = new QDBusServiceWatcher(Server, QDBusConnection::sessionBus(), QDBusServiceWatcher::WatchForOwnerChange, this);
    connect(watcher, &QDBusServiceWatcher::serviceOwnerChanged, this, [this](const QString &, const QString &, const QString &owner) {
        if (m_active)
            m_serverOwner = owner;
    });
}

bool Notifications::fromServer() const
{
    return !calledFromDBus() || (!m_serverOwner.isEmpty() && message().service() == m_serverOwner);
}

void Notifications::setActive(bool active)
{
    if (active == m_active)
        return;
    m_active = active;
    auto bus = QDBusConnection::sessionBus();
    if (active) {
        m_serverOwner = bus.interface()->serviceOwner(Server).value();
        bus.registerObject(QStringLiteral("/NotificationWatcher"), this, QDBusConnection::ExportScriptableSlots);
        registerWatcher(true);
        // Inline replies need a server that offers InvokeReply.
        auto msg = QDBusMessage::createMethodCall(Server, ServerPath, QStringLiteral("org.freedesktop.DBus.Introspectable"),
                                                  QStringLiteral("Introspect"));
        auto *w = new QDBusPendingCallWatcher(bus.asyncCall(msg, 3000), this);
        connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *call) {
            call->deleteLater();
            QDBusPendingReply<QString> reply = *call;
            m_canReply = reply.isValid() && reply.value().contains(QLatin1String("\"InvokeReply\""));
        });
    } else {
        registerWatcher(false);
        bus.unregisterObject(QStringLiteral("/NotificationWatcher"));
        m_serverOwner.clear();
        clear();
    }
}

void Notifications::registerWatcher(bool on)
{
    if (on == m_registered)
        return;
    m_registered = on;
    // The server lives in plasmashell, which may not answer for a while:
    // never wait for it.
    auto msg = QDBusMessage::createMethodCall(Server, ServerPath, Manager, on ? QStringLiteral("RegisterWatcher") : QStringLiteral("UnRegisterWatcher"));
    QDBusConnection::sessionBus().asyncCall(msg, 25000);
}

static QString cut(const QString &text, int max)
{
    if (text.size() <= max)
        return text;
    QString t = text.left(max);
    // Not between the two halves of a surrogate pair.
    if (t.back().isHighSurrogate())
        t.chop(1);
    return t + QChar(0x2026);
}

/// An icon name, or the path of a local picture file; else empty.
static QString iconOf(const QString &icon)
{
    if (icon.size() > 4096)
        return {};
    if (!icon.contains(QLatin1Char('/')) && !icon.contains(QLatin1Char(':')))
        return icon;
    const QString path = icon.startsWith(QLatin1String("file:")) ? QUrl(icon).toLocalFile() : icon;
    if (!path.startsWith(QLatin1Char('/')))
        return {};
    // Regular files only: a FIFO or device would block the reader.
    const QFileInfo file(path);
    return file.isFile() && file.size() <= MaxIcon ? path : QString();
}

static QString plainText(const QString &body, int max)
{
    // Bodies may carry simple markup. Cut first: a long text costs time.
    QString t = body.left(max * 4);
    t.replace(QRegularExpression(QStringLiteral("<br\\s*/?>"), QRegularExpression::CaseInsensitiveOption), QStringLiteral(" "));
    t.remove(QRegularExpression(QStringLiteral("<[^>]*>")));
    t.replace(QStringLiteral("&amp;"), QStringLiteral("&"));
    t.replace(QStringLiteral("&lt;"), QStringLiteral("<"));
    t.replace(QStringLiteral("&gt;"), QStringLiteral(">"));
    t.replace(QStringLiteral("&quot;"), QStringLiteral("\""));
    t.replace(QStringLiteral("&apos;"), QStringLiteral("'"));
    return cut(t.simplified(), max);
}

void Notifications::Notify(uint id, const QString &appName, uint replacesId, const QString &appIcon, const QString &summary,
                           const QString &body, const QStringList &actions, const QVariantMap &hints, int)
{
    if (!m_active || !fromServer())
        return;
    // Everything here comes from any program that sends notifications.
    auto hint = [&hints](const char *key, int max) {
        return cut(hints.value(QLatin1String(key)).toString(), max);
    };
    Notification n;
    n.id = id;
    n.appName = plainText(hint("x-kde-origin-name", MaxTitle * 4), MaxTitle);
    if (n.appName.isEmpty())
        n.appName = plainText(appName, MaxTitle);
    n.app = hint("desktop-entry", 255);
    if (n.app.endsWith(QLatin1String(".desktop")))
        n.app.chop(8);
    if (n.app.isEmpty())
        n.app = cut(appName, 255);
    n.notifyRc = hint("x-kde-appname", 255);
    n.appIcon = iconOf(appIcon);
    n.summary = plainText(summary, MaxTitle);
    n.body = plainText(body, MaxBody);
    n.publicSummary = plainText(hint("x-kde-public-summary", MaxTitle * 4), MaxTitle);
    n.visibility = hint("x-kde-lock-screen-visibility", 32);
    n.category = hint("category", 64);
    n.conversation = hint("x-kde-conversation-id", 255);
    n.time = QDateTime::currentDateTime();
    const QVariant urgency = hints.value(QStringLiteral("urgency"));
    n.quiet = urgency.isValid() && urgency.toInt() == 0;
    for (int i = 0; i + 1 < actions.size(); i += 2)
        if (actions.at(i) == QLatin1String("inline-reply"))
            n.replyable = true;
    // Transient notifications (progress, volume) do not go to the car.
    if (hints.value(QStringLiteral("transient")).toBool())
        return;
    const uint replaces = replacesId ? replacesId : id;
    bool replaced = false;
    for (auto &e : m_list)
        if (e.id == replaces) {
            e = n;
            replaced = true;
        }
    if (!replaced) {
        m_list.prepend(n);
        while (m_list.size() > Keep)
            m_list.removeLast();
        Q_EMIT added(n);
    }
    Q_EMIT changed();
}

void Notifications::CloseNotification(uint id)
{
    if (!fromServer())
        return;
    const auto before = m_list.size();
    m_list.erase(std::remove_if(m_list.begin(), m_list.end(), [id](const Notification &n) { return n.id == id; }), m_list.end());
    if (m_list.size() != before)
        Q_EMIT changed();
}

void Notifications::reply(uint id, const QString &text)
{
    if (!m_canReply)
        return;
    auto msg = QDBusMessage::createMethodCall(Server, ServerPath, Manager, QStringLiteral("InvokeReply"));
    msg << id << text;
    QDBusConnection::sessionBus().asyncCall(msg, 10000);
}

void Notifications::dismiss(uint id)
{
    bool known = false;
    for (const Notification &n : std::as_const(m_list))
        known = known || n.id == id;
    if (!known)
        return;
    // The server closes it for everybody (the phone's own list as well)
    // and tells the watchers; do not wait for that.
    auto msg = QDBusMessage::createMethodCall(Server, ServerPath, Server, QStringLiteral("CloseNotification"));
    msg << id;
    QDBusConnection::sessionBus().asyncCall(msg, 10000);
    m_list.erase(std::remove_if(m_list.begin(), m_list.end(), [id](const Notification &n) { return n.id == id; }), m_list.end());
    Q_EMIT changed();
}

void Notifications::clear()
{
    if (m_list.isEmpty())
        return;
    m_list.clear();
    Q_EMIT changed();
}
