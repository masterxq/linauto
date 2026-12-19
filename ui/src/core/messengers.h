// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QObject>
#include <QVariantList>

class AppModel;
class CarApps;
class Host;
class SessionState;
class Settings;

/// The messengers the car offers: the SMS section of the car user interface
/// and every application of the category "messaging" (templates and
/// projection), in a fixed order (by name). One of them is the standard
/// messenger, which the messages place of the rail opens: the one the user
/// chose (Settings::messenger), or the only one. It never changes by
/// itself. While "do not disturb" is on there are none.
class Messengers : public QObject
{
    Q_OBJECT
    /// id, kind ("sms", "template", "projection"), name, icon, unread.
    Q_PROPERTY(QVariantList list READ list NOTIFY changed)
    /// Id of the standard messenger; empty if the user has to choose first
    /// (several messengers, none chosen or the chosen one is gone) or there
    /// is none.
    Q_PROPERTY(QString standard READ standard NOTIFY changed)
    /// Unread messages and notifications of all messengers.
    Q_PROPERTY(int unread READ unread NOTIFY changed)

public:
    /// Id of the SMS section.
    static const QString Sms;

    /// apps may be null (no projected applications).
    Messengers(Host *host, SessionState *session, CarApps *carApps, AppModel *apps, Settings *settings, QObject *parent = nullptr);

    QVariantList list() const { return m_list; }
    QString standard() const { return m_standard; }
    int unread() const { return m_unread; }

    /// Makes id the standard messenger.
    Q_INVOKABLE void choose(const QString &id);
    Q_INVOKABLE bool has(const QString &id) const;
    /// The entry of id, empty if it is not offered.
    Q_INVOKABLE QVariantMap entry(const QString &id) const;

    /// The messengers installed on the phone, for the settings: id, name,
    /// icon. Does not need a car.
    static QVariantList installed();

Q_SIGNALS:
    void changed();

private:
    void rebuild();

    Host *m_host;
    SessionState *m_session;
    CarApps *m_carApps;
    AppModel *m_apps;
    Settings *m_settings;
    QVariantList m_list;
    QString m_standard;
    int m_unread = 0;
};
