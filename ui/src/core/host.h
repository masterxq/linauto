// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "callhistory.h"
#include "contacts.h"
#include "notifications.h"
#include "sms.h"

#include <QHash>
#include <QImage>
#include <QDateTime>
#include <QObject>
#include <QSet>
#include <QVariantList>

class AppList;
class CarPrivacy;
class Media;
class SessionState;
class Telephony;

/// The data the car user interface shows, from the data sources, with the
/// visibility in the car (CarPrivacy) and "do not disturb" applied. This is
/// the only place where they are enforced: the user interface gets nothing
/// it may not show.
/// Sources are active only while a car is connected; without a car the
/// lists are empty and nothing is kept.
class Host : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool active READ active NOTIFY activeChanged)
    Q_PROPERTY(bool doNotDisturb READ doNotDisturb NOTIFY listsChanged)
    Q_PROPERTY(bool smsAvailable READ smsAvailable NOTIFY listsChanged)
    /// SMS conversations: key, title, photo, initials, colour, preview,
    /// time, unread, hidden (content not shown), pending (unread and not
    /// put aside by the user). With only the application
    /// visible one entry without key stands for all of them.
    Q_PROPERTY(QVariantList conversations READ conversations NOTIFY listsChanged)
    /// Notifications of applications: id, app, appName, appIcon, title,
    /// text, time, hidden, replyable, conversation (x-kde-conversation-id).
    Q_PROPERTY(QVariantList notifications READ notifications NOTIFY listsChanged)
    Q_PROPERTY(QVariantList recentCalls READ recentCalls NOTIFY listsChanged)
    /// Most called contacts.
    Q_PROPERTY(QVariantList frequent READ frequent NOTIFY listsChanged)
    Q_PROPERTY(QVariantList contacts READ contacts NOTIFY contactsChanged)
    Q_PROPERTY(int unread READ unread NOTIFY listsChanged)
    /// Unread SMS messages the car may show.
    Q_PROPERTY(int smsUnread READ smsUnread NOTIFY listsChanged)
    /// The application that shows the SMS in the car itself (its id), or
    /// empty: then the conversations here are the built-in SMS section.
    Q_PROPERTY(QString smsApp READ smsApp NOTIFY listsChanged)
    /// What waits for the user: SMS conversations with unread messages
    /// that were not put aside, and the notifications.
    Q_PROPERTY(int pending READ pending NOTIFY listsChanged)
    /// The open SMS conversation: key, title, photo, initials, colour,
    /// numbers, messages (text, time, mine, failed). Opened by the user, so
    /// shown with its messages from "only the sender" on.
    Q_PROPERTY(QVariantMap conversation READ conversation NOTIFY conversationChanged)
    /// With several SIMs what is shown of the default one (icon, name), the
    /// SIM of a new call; empty with one SIM. Lists, conversation and call
    /// have their SIM the same way ("sim").
    Q_PROPERTY(QVariantMap defaultSim READ defaultSim NOTIFY listsChanged)
    /// The current call as shown: state, incoming, title, subtitle, photo,
    /// initials, colour, sim; empty without a call (or one not to be shown).
    Q_PROPERTY(QVariantMap call READ call NOTIFY callChanged)
    Q_PROPERTY(bool canReplyToNotifications READ canReplyToNotifications NOTIFY listsChanged)

public:
    Host(CarPrivacy *privacy, SessionState *session, ContactSource *contacts, SmsSource *sms, CallHistorySource *history,
         Telephony *telephony, Media *media, Notifications *notifications, AppList *apps, QObject *parent = nullptr);

    bool active() const { return m_active; }
    bool doNotDisturb() const;
    bool smsAvailable() const { return m_sms->available(); }
    QVariantList conversations() const { return m_conversations; }
    QVariantList notifications() const { return m_notificationList; }
    QVariantList recentCalls() const { return m_recentCalls; }
    QVariantList frequent() const { return m_frequent; }
    QVariantList contacts() const { return m_contactList; }
    int unread() const { return m_unread; }
    int smsUnread() const { return m_smsUnread; }
    QString smsApp() const;
    /// The SMS application is a car application of its own: the built-in
    /// SMS section steps back, its notifications count as those of any
    /// application.
    void setSmsReplaced(bool replaced);
    int pending() const { return m_smsPending + int(m_notificationList.size()) - m_quiet; }
    QVariantMap conversation() const { return m_conversation; }
    QVariantMap call() const { return m_call; }
    QVariantMap defaultSim() const;
    /// What is shown of a SIM (icon, name); empty with one SIM.
    QVariantMap shownSim(const QString &id) const;
    bool canReplyToNotifications() const { return m_notifications->canReply(); }

    /// Contacts with a number, by name, as the property "contacts": id,
    /// title, letter, photo, initials, colour, numbers (number, label).
    static QVariantList contactList(const QList<Contact> &data);

    /// Photo of a contact for the image provider.
    QImage photo(const QString &id) const;

    Q_INVOKABLE void openConversation(const QString &key);
    Q_INVOKABLE void closeConversation();
    Q_INVOKABLE void sendSms(const QString &key, const QString &text);
    Q_INVOKABLE void markRead(const QString &key);
    /// A notification the user opened, with the fields of notifications:
    /// its content from "only the sender" on. Empty if it is gone or not
    /// shown.
    Q_INVOKABLE QVariantMap openedNotification(uint id) const;
    Q_INVOKABLE void replyToNotification(uint id, const QString &text);
    /// Puts a notification aside: it leaves the car and the phone's list.
    /// The message it announced stays as it is in its application.
    Q_INVOKABLE void dismissNotification(uint id);
    /// The same for the unread messages of an SMS conversation: its entry
    /// leaves the notifications until another message arrives, and the
    /// notifications of the SMS service for it are closed. The messages
    /// stay unread.
    Q_INVOKABLE void dismissSms(const QString &key);
    Q_INVOKABLE void notificationsSeen();
    /// Conversation key of a phone number (for "send message").
    Q_INVOKABLE QString conversationKey(const QString &number) const;
    /// Calls through the SIM with the identifier, empty or not inserted:
    /// the default SIM of the phone.
    Q_INVOKABLE void dial(const QString &number, const QString &sim = QString());
    /// The same through the other SIM; does nothing with one SIM.
    Q_INVOKABLE void dialOther(const QString &number, const QString &sim = QString());
    Q_INVOKABLE void accept();
    Q_INVOKABLE void hangUp();

    /// Name for a phone number, or the number.
    QString displayName(const QString &number) const;
    /// What the car may show of a caller (org.linauto.Host1.ResolveCaller):
    /// name, empty if callers are hidden.
    QVariantMap resolveCaller(const QString &number) const;
    /// Visibility in the car of the private content of an application known
    /// by its desktop entry and notifyrc name (CarPrivacy::Visibility),
    /// Hidden while "do not disturb" is on.
    int appVisibility(const QString &desktopEntry, const QString &notifyRcName) const;
    /// Formats a time for lists: clock time today, "yesterday", weekday,
    /// date.
    static QString formatTime(const QDateTime &time);

    /// Forces the sources active without a car (simulator).
    void setForcedActive(bool on);
    /// Rebuilds all texts (language change).
    void retranslate();

Q_SIGNALS:
    void activeChanged();
    void listsChanged();
    void contactsChanged();
    void conversationChanged();
    void callChanged();
    /// The visibility settings or "do not disturb" changed.
    void visibilityChanged();
    /// A short notice for the car display: title, text, icon, kind ("sms",
    /// "notification"), key or id, message (from a person).
    void banner(const QVariantMap &banner);

private:
    /// A short word about calls on the display.
    void sayOfCalls(const QString &text);
    /// Codes such as "*100#" are not called; the user is told.
    bool refuseCode(const QString &number);
    struct Person {
        QString id;
        QString name;
        bool hasPhoto = false;
    };
    void updateActive();
    void rebuildContacts();
    void rebuildConversations();
    void rebuildNotifications();
    void rebuildCalls();
    void rebuildConversation();
    void rebuildCall();
    void rebuildAll();
    void recount();
    Person person(const QString &number) const;
    QVariantMap personFields(const QString &number) const;
    int smsVisibility() const;
    int phoneVisibility() const;
    /// What the car shows of a notification.
    struct Shown {
        QString title;
        QString text;
        bool content = false;
        bool hidden = false;
    };
    Shown shown(const Notification &n) const;
    static QVariantMap fields(const Notification &n, const Shown &shown);

    CarPrivacy *m_privacy;
    SessionState *m_session;
    ContactSource *m_contacts;
    SmsSource *m_sms;
    CallHistorySource *m_history;
    Telephony *m_telephony;
    Media *m_media;
    Notifications *m_notifications;
    AppList *m_apps;

    bool m_forced = false;
    bool m_smsReplaced = false;
    /// A notification of the SMS service that the built-in section handles.
    bool builtInSms(const QString &app) const;
    bool m_active = false;
    bool m_lastDoNotDisturb = false;
    /// Said once for each connection to a car.
    bool m_saidCallsOnPhone = false;
    QList<Contact> m_contactData;
    QHash<QString, int> m_byNumber;
    QHash<QString, int> m_byId;
    QList<SmsChat> m_chats;
    QList<CallRecord> m_calls;
    QStringList m_openNumbers;
    QList<SmsMessage> m_openMessages;
    int m_unseenNotifications = 0;

    QVariantList m_conversations;
    QVariantList m_notificationList;
    /// Of these, those of low urgency: nothing waits.
    int m_quiet = 0;
    QVariantList m_recentCalls;
    QVariantList m_frequent;
    QVariantList m_contactList;
    QVariantMap m_conversation;
    QVariantMap m_call;
    int m_unread = 0;
    int m_smsUnread = 0;
    int m_smsPending = 0;
    /// Conversations the user put aside (until the next received message).
    QSet<QString> m_smsAside;
    /// Notifications of the SMS service and the conversation they belong
    /// to (matched by the time of arrival; empty until known).
    struct SmsNote {
        uint id;
        QString key;
        QDateTime time;
    };
    QList<SmsNote> m_smsNotes;
    QString m_lastIncomingKey;
    QDateTime m_lastIncomingTime;
    void matchSmsNotes();
};
