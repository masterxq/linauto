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
    /// Keys to store settings of the connected car under, the most
    /// specific first.
    Q_PROPERTY(QStringList carKeys READ carKeys NOTIFY changed)
    /// Pixels per inch the car states for its display; 0 if unknown.
    Q_PROPERTY(int density READ density NOTIFY changed)
    Q_PROPERTY(bool nightMode READ nightMode NOTIFY changed)
    Q_PROPERTY(int drivingStatus READ drivingStatus NOTIFY changed)
    /// True while the car restricts interaction (any driving status bit).
    Q_PROPERTY(bool restricted READ restricted NOTIFY changed)
    /// Charge or fuel level (percent) and range (km) the car reports, -1
    /// if it does not.
    Q_PROPERTY(int charge READ charge NOTIFY changed)
    Q_PROPERTY(int range READ range NOTIFY changed)
    /// "Do not disturb" of the phone, as the session reports it.
    Q_PROPERTY(bool doNotDisturb READ doNotDisturb NOTIFY changed)
    /// Calls do not reach the car over Bluetooth and stay on the phone.
    Q_PROPERTY(bool callsOnPhone READ callsOnPhone NOTIFY changed)

public:
    explicit SessionState(QObject *parent = nullptr);

    bool connected() const { return m_connected; }
    QString carName() const { return m_carName; }
    QStringList carKeys() const { return m_carKeys; }
    int density() const { return m_density; }
    bool nightMode() const { return m_nightMode; }
    int drivingStatus() const { return m_drivingStatus; }
    bool restricted() const { return m_drivingStatus != 0; }
    int charge() const { return m_charge; }
    int range() const { return m_range; }
    bool doNotDisturb() const { return m_doNotDisturb; }
    bool callsOnPhone() const { return m_callsOnPhone; }

    Q_INVOKABLE void disconnectCar();
    /// Switches "do not disturb" of the phone: the switch of the Plasma
    /// Mobile shell, and Plasma's notification inhibition directly, which
    /// takes effect while the shell does not answer (screen off).
    Q_INVOKABLE void setDoNotDisturb(bool on);

    /// The call as the car user interface shows it (Host::call), for the
    /// displays of the car itself; empty: none.
    void showCall(const QVariantMap &call);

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
    QStringList m_carKeys;
    int m_density = 0;
    bool m_nightMode = false;
    int m_drivingStatus = 0;
    int m_charge = -1;
    int m_range = -1;
    bool m_doNotDisturb = false;
    bool m_callsOnPhone = false;
    /// What the session was told last; invalid: nothing yet.
    QVariant m_shownCall;
};
