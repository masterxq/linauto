// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QDBusContext>
#include <QDateTime>
#include <QList>
#include <QObject>
#include <QVariantMap>

struct Notification {
    uint id = 0;
    /// Desktop file id of the sending application, else its name.
    QString app;
    /// notifyrc name of the sending application (x-kde-appname).
    QString notifyRc;
    QString appName;
    QString appIcon;
    QString summary;
    QString body;
    /// Replacement text for locked screens (x-kde-public-summary).
    QString publicSummary;
    /// x-kde-lock-screen-visibility: "full", "sender", "application",
    /// "hidden" or "".
    QString visibility;
    QString category;
    QString conversation;
    QDateTime time;
    /// The sender offers an inline reply.
    bool replyable = false;
    /// Of low urgency, such as "navigation is running": only in the list.
    bool quiet = false;
};

/// Notifications of all applications, as Plasma's notification server
/// passes them to registered watchers (org.kde.NotificationManager). The
/// watcher is registered only while active (a car is connected) and takes
/// calls only from the server. Texts are cut to a length the car can show.
class Notifications : public QObject, protected QDBusContext
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.kde.NotificationWatcher")

public:
    explicit Notifications(QObject *parent = nullptr);
    void setActive(bool active);
    const QList<Notification> &list() const { return m_list; }
    /// The server sends inline replies to applications on request.
    bool canReply() const { return m_canReply; }
    void reply(uint id, const QString &text);
    /// Closes the notification at the server, so it leaves the phone's
    /// own list too, and drops it here.
    void dismiss(uint id);
    void clear();

public Q_SLOTS:
    Q_SCRIPTABLE void Notify(uint id, const QString &appName, uint replacesId, const QString &appIcon, const QString &summary,
                             const QString &body, const QStringList &actions, const QVariantMap &hints, int timeout);
    Q_SCRIPTABLE void CloseNotification(uint id);

Q_SIGNALS:
    void changed();
    void added(const Notification &n);

private:
    void registerWatcher(bool on);
    /// The call comes from the notification server (or not over D-Bus).
    bool fromServer() const;

    bool m_active = false;
    bool m_registered = false;
    bool m_canReply = false;
    /// Unique name of the notification server while active.
    QString m_serverOwner;
    QList<Notification> m_list;
};
