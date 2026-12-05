// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QDBusContext>
#include <QObject>
#include <QVariantMap>
#include <functional>

class CarApps;
class Host;
class SessionState;

/// org.linauto.Host1 (data/dbus/org.linauto.Host1.xml): the car user
/// interface on the session bus.
class HostInterface : public QObject, protected QDBusContext
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.linauto.Host1")
    Q_PROPERTY(uint ApiVersion READ apiVersion)
    Q_PROPERTY(bool Connected READ connected)
    Q_PROPERTY(QVariantMap Context READ context)

public:
    HostInterface(Host *host, SessionState *session, CarApps *apps, QObject *parent = nullptr);

    /// Exports the object and requests org.linauto.Host.
    bool registerOn(const QDBusConnection &bus);

    uint apiVersion() const;
    bool connected() const;
    QVariantMap context() const;

    /// Saves the picture of the user interface (set by the window owner).
    std::function<bool(const QString &path)> screenshot;

public Q_SLOTS:
    Q_SCRIPTABLE void Open(const QString &app_id, const QString &path);
    Q_SCRIPTABLE QVariantMap ResolveCaller(const QString &number);
    Q_SCRIPTABLE void ShowSection(const QString &name);
    Q_SCRIPTABLE bool Screenshot(const QString &path);

Q_SIGNALS:
    Q_SCRIPTABLE void ContextChanged(const QVariantMap &context);
    void showSectionRequested(const QString &name);

private:
    void announce();

    Host *m_host;
    SessionState *m_session;
    CarApps *m_apps;
    bool m_connected = false;
};
