// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QDateTime>
#include <QList>
#include <QObject>

struct CallRecord {
    QString number;
    QDateTime time;
    bool incoming = false;
    bool missed = false;
    int duration = 0;
    /// SIM of the call (ICCID), empty if not known.
    QString sim;
    /// Outgoing, and nobody answered (busy, refused, no answer, failed).
    bool unanswered = false;
};

/// Source of the call history, kept by its owner (the telephony service of
/// the phone); read only while a car is connected.
class CallHistorySource : public QObject
{
    Q_OBJECT

public:
    using QObject::QObject;
    virtual void setActive(bool active) = 0;
    virtual void fetch() = 0;

Q_SIGNALS:
    void fetched(const QList<CallRecord> &calls);
    void changed();
};

/// Call history of the Plasma Mobile telephony service
/// (org.kde.telephony.CallHistoryDatabase, plasma-dialer).
class DialerCallHistory : public CallHistorySource
{
    Q_OBJECT

public:
    explicit DialerCallHistory(QObject *parent = nullptr);
    void setActive(bool active) override;
    void fetch() override;

    /// One record of fetchCalls: a structure with a dictionary, or the
    /// fields in the order of the interface description.
    static CallRecord fromDBus(const QVariant &entry);

private Q_SLOTS:
    void onChanged();

private:
    bool m_active = false;
};
