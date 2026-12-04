// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QObject>
#include <QVariantMap>

class QDBusServiceWatcher;

/// Mirror of org.linauto.Session1 (connection state and car sensors) and
/// "do not disturb" of the phone.
class SessionState : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool connected READ connected NOTIFY changed)
    Q_PROPERTY(QString carName READ carName NOTIFY changed)
    Q_PROPERTY(bool nightMode READ nightMode NOTIFY changed)
    Q_PROPERTY(int drivingStatus READ drivingStatus NOTIFY changed)
    /// True while the car restricts interaction (any driving status bit).
    Q_PROPERTY(bool restricted READ restricted NOTIFY changed)
    /// "Do not disturb" of the phone, as the session reports it.
    Q_PROPERTY(bool doNotDisturb READ doNotDisturb NOTIFY changed)

public:
    explicit SessionState(QObject *parent = nullptr);

    bool connected() const { return m_connected; }
    QString carName() const { return m_carName; }
    bool nightMode() const { return m_nightMode; }
    int drivingStatus() const { return m_drivingStatus; }
    bool restricted() const { return m_drivingStatus != 0; }
    bool doNotDisturb() const { return m_doNotDisturb; }

    Q_INVOKABLE void disconnectCar();
    /// Switches "do not disturb" of the phone: the switch of the Plasma
    /// Mobile shell, and Plasma's notification inhibition directly, which
    /// takes effect while the shell does not answer (screen off).
    Q_INVOKABLE void setDoNotDisturb(bool on);

    /// Forces the state (simulator without a session).
    void simulate(const QVariantMap &props) { apply(props); }

Q_SIGNALS:
    void changed();

private Q_SLOTS:
    void onPropertiesChanged(const QString &interface, const QVariantMap &changed, const QStringList &invalidated);

private:
    void readAll();
    void apply(const QVariantMap &props);

    QDBusServiceWatcher *m_watcher;
    bool m_connected = false;
    QString m_carName;
    bool m_nightMode = false;
    int m_drivingStatus = 0;
    bool m_doNotDisturb = false;
};
