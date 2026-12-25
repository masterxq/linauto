// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QObject>
#include <QVariantList>
#include <QVariantMap>

class SessionState;
class Sims;

/// Battery and reception of the phone and what the car tells about its own
/// charge. Followed only while a car is connected.
class Vitals : public QObject
{
    Q_OBJECT
    /// Charge of the phone in percent, -1 if not known.
    Q_PROPERTY(int battery READ battery NOTIFY changed)
    Q_PROPERTY(bool charging READ charging NOTIFY changed)
    /// Reception of each SIM in the phone in the order of the slots: signal
    /// (percent) and network ("4G", only of the SIM with the data
    /// connection). As many as there are SIMs, at most two.
    Q_PROPERTY(QVariantList sims READ sims NOTIFY simsChanged)
    /// Charge or fuel level (percent) and range (km) of the car, -1 if the
    /// car does not report them.
    Q_PROPERTY(int carCharge READ carCharge NOTIFY changed)
    Q_PROPERTY(int carRange READ carRange NOTIFY changed)

public:
    Vitals(SessionState *session, Sims *sims, QObject *parent = nullptr);

    void setActive(bool active);
    int battery() const { return m_battery; }
    bool charging() const { return m_charging; }
    QVariantList sims() const { return m_shown; }
    int carCharge() const;
    int carRange() const;

    /// Generation of the network for a mask of MMModemAccessTechnology.
    static QString networkName(uint technologies);
    static QVariantList shownSims(const Sims &sims);

Q_SIGNALS:
    void changed();
    void simsChanged();

private Q_SLOTS:
    void onBattery(const QString &interface, const QVariantMap &changed, const QStringList &invalidated);

private:
    void applyBattery(const QVariantMap &props);
    void updateSims();

    SessionState *m_session;
    Sims *m_sims;
    bool m_active = false;
    int m_battery = -1;
    bool m_charging = false;
    bool m_present = false;
    QVariantList m_shown;
};
