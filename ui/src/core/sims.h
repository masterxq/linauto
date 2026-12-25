// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QList>
#include <QObject>
#include <QString>
#include <QVariantMap>

/// A SIM in the phone. A dual SIM modem has one ModemManager modem for each.
struct Sim {
    /// ICCID, as in the call history and the messages; empty if not known.
    QString id;
    QString modem;
    /// SIM slot from 1, 0 if not known.
    int slot = 0;
    QString operatorName;
    /// The modem can make calls now.
    bool voice = false;
    /// False for a modem without a SIM (emergency calls only).
    bool card = false;
    /// Reception as ModemManager reports it: MMModemState, percent and the
    /// mask of MMModemAccessTechnology.
    int state = 0;
    int signal = 0;
    uint technologies = 0;

    bool registered() const { return state >= 8; }
    /// The data connection goes through this SIM.
    bool connected() const { return state == 11; }
    /// Takes the reception from properties of the modem; true if it changed.
    bool readReception(const QVariantMap &modem);
};

/// The SIMs in the phone and which of them a call or message goes through.
/// Icons and the default SIM are those of the phone (SimIdentities). With
/// one SIM there is nothing to tell apart: shown() is empty.
class Sims : public QObject
{
    Q_OBJECT

public:
    explicit Sims(QObject *parent = nullptr);

    void set(QList<Sim> sims);
    void updateReception(const QString &modem, const QVariantMap &properties);
    const QList<Sim> &list() const { return m_sims; }
    bool several() const { return m_sims.size() > 1; }
    bool inserted(const QString &id) const;

    /// The SIM of the phone for calls and messages: the chosen one if it is
    /// inserted, else the one in the first slot (as the dialer has it).
    QString defaultSim() const;
    /// The wanted SIM if it is inserted, else the default one.
    QString usable(const QString &wanted) const;
    /// Another SIM than the one usable() gives.
    QString other(const QString &wanted) const;
    /// Modem to call through: that of the usable SIM; if it cannot make
    /// calls, any that can.
    QString modemFor(const QString &wanted) const;
    QString simOfModem(const QString &modem) const;

    /// What is shown of a SIM: icon and name (empty for one that is not
    /// inserted). Empty with one SIM or without identifier.
    QVariantMap shown(const QString &id) const;

Q_SIGNALS:
    /// The SIMs, their icons or the default SIM changed.
    void changed();
    void receptionChanged();

private:
    const Sim *defaultEntry() const;
    const Sim *find(const QString &id) const;

    QList<Sim> m_sims;
};
