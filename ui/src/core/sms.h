// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QDateTime>
#include <QList>
#include <QObject>
#include <QStringList>

class QDBusServiceWatcher;

struct SmsChat {
    QStringList numbers;
    QString lastText;
    QDateTime lastTime;
    bool lastSentByMe = false;
    int unread = 0;
    /// SIM of the last message (ICCID), empty if not known.
    QString sim;
};

struct SmsMessage {
    QString id;
    QString text;
    QDateTime time;
    bool sentByMe = false;
    bool read = true;
    /// Sender within a group conversation.
    QString from;
    /// Delivery: 0 unknown, 1 pending, 2 sent, 3 delivered, 4 failed.
    int state = 0;
    bool attachment = false;
    /// SIM it came or went through (ICCID), empty if not known.
    QString sim;
};

/// SIM a reply goes through: that of the latest received message if it is
/// one of `sims`, else empty (the default SIM).
QString replySim(const QList<SmsMessage> &messages, const QStringList &sims);

/// Source of SMS conversations. The messages belong to one owner (the SMS
/// service of the phone), which stores, sends and receives them; a source
/// reads and asks the owner to send, and is active only while a car is
/// connected.
class SmsSource : public QObject
{
    Q_OBJECT

public:
    using QObject::QObject;
    /// Desktop file id of the owner (privacy rule, duplicate notifications).
    virtual QString ownerApp() const = 0;
    virtual bool available() const = 0;
    virtual void setActive(bool active) = 0;
    virtual void fetchChats() = 0;
    virtual void fetchMessages(const QStringList &numbers, int limit) = 0;
    /// Sends through the SIM of the latest received message of the
    /// conversation if it is one of `sims`, else through the default SIM.
    virtual void send(const QStringList &numbers, const QString &text, const QStringList &sims) = 0;
    virtual void markRead(const QStringList &numbers) = 0;

Q_SIGNALS:
    void availableChanged();
    void chatsFetched(const QList<SmsChat> &chats);
    void messagesFetched(const QStringList &numbers, const QList<SmsMessage> &messages);
    /// A message was added or changed in a conversation; `incoming` for
    /// a newly received message.
    void conversationChanged(const QStringList &numbers, bool incoming);
};

/// The SMS service of Spacebar (org.kde.spacebar.Daemon): it takes the
/// messages from ModemManager into its database and sends them.
class SpacebarSms : public SmsSource
{
    Q_OBJECT

public:
    explicit SpacebarSms(QObject *parent = nullptr);
    QString ownerApp() const override;
    bool available() const override { return m_available; }
    void setActive(bool active) override;
    void fetchChats() override;
    void fetchMessages(const QStringList &numbers, int limit) override;
    void send(const QStringList &numbers, const QString &text, const QStringList &sims) override;
    void markRead(const QStringList &numbers) override;

    /// Message maps of the daemon (all values are strings).
    static SmsChat chatFromMap(const QMap<QString, QString> &m);
    static SmsMessage messageFromMap(const QMap<QString, QString> &m);

private Q_SLOTS:
    void onMessageAdded(const QString &numbers, const QString &id);
    void onMessageUpdated(const QString &numbers, const QString &id);

private:
    void setAvailable(bool available);
    void sendThrough(const QStringList &numbers, const QString &text, const QString &sim);

    bool m_active = false;
    bool m_available = false;
    QDBusServiceWatcher *m_watcher;
};
