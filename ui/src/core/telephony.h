// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QDBusContext>
#include <QDBusObjectPath>
#include <QDateTime>
#include <QHash>
#include <QObject>

/// Voice calls through ModemManager (system bus): the current call,
/// dialling, answering and hanging up. Call audio is routed by the phone
/// (its telephony service), not by the car session.
class Telephony : public QObject, protected QDBusContext
{
    Q_OBJECT
    Q_PROPERTY(bool available READ available NOTIFY availableChanged)
    /// State of the current call (ModemManager MMCallState): 0 none or
    /// unknown, 1 dialing, 2 ringing out, 3 ringing in, 4 active, 5 held,
    /// 6 waiting, 7 terminated.
    Q_PROPERTY(int callState READ callState NOTIFY callChanged)
    Q_PROPERTY(QString callNumber READ callNumber NOTIFY callChanged)
    Q_PROPERTY(bool callIncoming READ callIncoming NOTIFY callChanged)
    /// Since when the current call is active (invalid before).
    Q_PROPERTY(QDateTime activeSince READ activeSince NOTIFY callChanged)

public:
    enum State { None = 0, Dialing = 1, RingingOut = 2, RingingIn = 3, Active = 4, Held = 5, Waiting = 6, Terminated = 7 };
    Q_ENUM(State)

    explicit Telephony(QObject *parent = nullptr);

    void setActive(bool active);
    bool available() const { return !m_modems.isEmpty(); }
    int callState() const;
    QString callNumber() const;
    bool callIncoming() const;
    QDateTime activeSince() const;

    Q_INVOKABLE void dial(const QString &number);
    Q_INVOKABLE void accept();
    Q_INVOKABLE void hangUp();

Q_SIGNALS:
    void availableChanged();
    void callChanged();
    /// A call ended (for the call history).
    void callEnded();

private Q_SLOTS:
    void onInterfacesChanged();
    void onCallAdded(const QDBusObjectPath &path);
    void onCallDeleted(const QDBusObjectPath &path);
    void onCallProperties(const QString &interface, const QVariantMap &changed, const QStringList &invalidated);

private:
    struct Call {
        int state = 0;
        bool incoming = false;
        QString number;
        QDateTime activeSince;
    };
    void findModem();
    void setModems(const QStringList &modems, const QString &dial);
    void findDefaultSim(const QHash<QString, QString> &simOfModem);
    void readCall(const QString &path);
    void applyCall(const QString &path, const QVariantMap &props);
    QString current() const;

    bool m_active = false;
    QStringList m_modems;
    // the modem a new call goes out through
    QString m_modem;
    QHash<QString, Call> m_calls;
};
