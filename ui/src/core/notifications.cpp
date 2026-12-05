// SPDX-License-Identifier: GPL-3.0-or-later
#include "notifications.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QRegularExpression>

static const QString Server = QStringLiteral("org.freedesktop.Notifications");
static const QString ServerPath = QStringLiteral("/org/freedesktop/Notifications");
static const QString Manager = QStringLiteral("org.kde.NotificationManager");
/// Most notifications kept while a car is connected.
static const int Keep = 50;

Notifications::Notifications(QObject *parent)
    : QObject(parent)
{
}

void Notifications::setActive(bool active)
{
    if (active == m_active)
        return;
    m_active = active;
    auto bus = QDBusConnection::sessionBus();
    if (active) {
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

static QString plainText(const QString &body)
{
    // Bodies may carry simple markup.
    QString t = body;
    t.replace(QRegularExpression(QStringLiteral("<br\\s*/?>"), QRegularExpression::CaseInsensitiveOption), QStringLiteral(" "));
    t.remove(QRegularExpression(QStringLiteral("<[^>]*>")));
    t.replace(QStringLiteral("&amp;"), QStringLiteral("&"));
    t.replace(QStringLiteral("&lt;"), QStringLiteral("<"));
    t.replace(QStringLiteral("&gt;"), QStringLiteral(">"));
    t.replace(QStringLiteral("&quot;"), QStringLiteral("\""));
    t.replace(QStringLiteral("&apos;"), QStringLiteral("'"));
    return t.simplified();
}

void Notifications::Notify(uint id, const QString &appName, uint replacesId, const QString &appIcon, const QString &summary,
                           const QString &body, const QStringList &actions, const QVariantMap &hints, int)
{
    if (!m_active)
        return;
    Notification n;
    n.id = id;
    n.appName = hints.value(QStringLiteral("x-kde-origin-name")).toString();
    if (n.appName.isEmpty())
        n.appName = appName;
    n.app = hints.value(QStringLiteral("desktop-entry")).toString();
    if (n.app.endsWith(QLatin1String(".desktop")))
        n.app.chop(8);
    if (n.app.isEmpty())
        n.app = appName;
    n.notifyRc = hints.value(QStringLiteral("x-kde-appname")).toString();
    n.appIcon = appIcon;
    n.summary = plainText(summary);
    n.body = plainText(body);
    n.publicSummary = hints.value(QStringLiteral("x-kde-public-summary")).toString();
    n.visibility = hints.value(QStringLiteral("x-kde-lock-screen-visibility")).toString();
    n.category = hints.value(QStringLiteral("category")).toString();
    n.conversation = hints.value(QStringLiteral("x-kde-conversation-id")).toString();
    n.time = QDateTime::currentDateTime();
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
    CloseNotification(id);
}

void Notifications::clear()
{
    if (m_list.isEmpty())
        return;
    m_list.clear();
    Q_EMIT changed();
}
