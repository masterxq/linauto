// SPDX-License-Identifier: GPL-3.0-or-later
#include "host.h"
#include "applist.h"
#include "media.h"
#include "phonenumber.h"
#include "privacy.h"
#include "session.h"
#include "sims.h"
#include "telephony.h"

#include <KLocalizedString>
#include <QLocale>
#include <QTimer>

static const int ConversationMessages = 50;
static const int RecentCalls = 50;

Host::Host(CarPrivacy *privacy, SessionState *session, ContactSource *contacts, SmsSource *sms, CallHistorySource *history,
           Telephony *telephony, Media *media, Notifications *notifications, AppList *apps, QObject *parent)
    : QObject(parent)
    , m_privacy(privacy)
    , m_session(session)
    , m_contacts(contacts)
    , m_sms(sms)
    , m_history(history)
    , m_telephony(telephony)
    , m_media(media)
    , m_notifications(notifications)
    , m_apps(apps)
{
    connect(m_session, &SessionState::changed, this, [this] {
        updateActive();
        // "Do not disturb" and the visibility decide what the lists show.
        rebuildAll();
        if (m_session->doNotDisturb() != m_lastDoNotDisturb) {
            m_lastDoNotDisturb = m_session->doNotDisturb();
            Q_EMIT visibilityChanged();
        }
        if (!m_session->connected()) {
            m_saidCallsOnPhone = false;
        } else if (m_session->callsOnPhone() && !m_saidCallsOnPhone) {
            m_saidCallsOnPhone = true;
            sayOfCalls(i18nc("@info", "Calls are on the phone, not in the car."));
        }
    });
    connect(m_privacy, &CarPrivacy::changed, this, [this] {
        rebuildAll();
        Q_EMIT visibilityChanged();
    });
    connect(m_contacts, &ContactSource::changed, this, [this] {
        m_contactData = m_contacts->contacts();
        rebuildContacts();
        rebuildAll();
    });
    connect(m_sms, &SmsSource::availableChanged, this, [this] {
        if (m_sms->available())
            m_sms->fetchChats();
        Q_EMIT listsChanged();
    });
    connect(m_sms, &SmsSource::chatsFetched, this, [this](const QList<SmsChat> &chats) {
        m_chats = chats;
        rebuildConversations();
        recount();
        Q_EMIT listsChanged();
    });
    connect(m_sms, &SmsSource::messagesFetched, this, [this](const QStringList &numbers, const QList<SmsMessage> &messages) {
        if (numbers != m_openNumbers)
            return;
        m_openMessages = messages;
        rebuildConversation();
    });
    connect(m_sms, &SmsSource::conversationChanged, this, [this](const QStringList &numbers, bool incoming) {
        if (incoming) {
            // News in a conversation the user had put aside shows again.
            m_smsAside.remove(numbers.join(QLatin1Char('~')));
            m_lastIncomingKey = numbers.join(QLatin1Char('~'));
            m_lastIncomingTime = QDateTime::currentDateTime();
            matchSmsNotes();
        }
        m_sms->fetchChats();
        if (numbers == m_openNumbers)
            m_sms->fetchMessages(numbers, ConversationMessages);
        if (!incoming || doNotDisturb())
            return;
        // A received message: the newest one of the conversation, shown
        // after the next fetch of the chats if it was not sent from here.
        auto once = std::make_shared<QMetaObject::Connection>();
        *once = connect(m_sms, &SmsSource::chatsFetched, this, [this, numbers, once](const QList<SmsChat> &chats) {
            disconnect(*once);
            for (const SmsChat &c : chats) {
                if (c.numbers != numbers || c.lastSentByMe)
                    continue;
                const int visibility = smsVisibility();
                if (visibility == CarPrivacy::Hidden || doNotDisturb())
                    return;
                QString title = numbers.size() == 1 ? displayName(numbers.first()) : i18nc("@title group SMS", "Group message");
                if (visibility == CarPrivacy::Application)
                    title = i18nc("@title SMS without sender", "SMS");
                Q_EMIT banner({{QStringLiteral("kind"), QStringLiteral("sms")},
                               {QStringLiteral("key"), visibility == CarPrivacy::Application ? QString() : numbers.join(QLatin1Char('~'))},
                               {QStringLiteral("title"), title},
                               {QStringLiteral("text"), visibility == CarPrivacy::Full ? c.lastText : i18nc("@info", "New message")},
                               {QStringLiteral("icon"), QStringLiteral("mail-message")}});
                return;
            }
        });
    });
    connect(m_history, &CallHistorySource::fetched, this, [this](const QList<CallRecord> &calls) {
        m_calls = calls;
        rebuildCalls();
        Q_EMIT listsChanged();
    });
    connect(m_history, &CallHistorySource::changed, m_history, &CallHistorySource::fetch);
    connect(m_telephony, &Telephony::callChanged, this, &Host::rebuildCall);
    connect(m_telephony->sims(), &Sims::changed, this, &Host::rebuildAll);
    connect(m_telephony, &Telephony::callFailed, this, [this] {
        sayOfCalls(i18nc("@info", "The call could not be started."));
    });
    connect(m_telephony, &Telephony::callEnded, this, [this] {
        // The telephony service writes the record when the call ends.
        QTimer::singleShot(1500, m_history, &CallHistorySource::fetch);
    });
    connect(m_notifications, &Notifications::changed, this, [this] {
        rebuildNotifications();
        recount();
        Q_EMIT listsChanged();
    });
    connect(m_notifications, &Notifications::added, this, [this](const Notification &n) {
        m_apps->note(n.app, n.notifyRc);
        if (builtInSms(n.app)) {
            m_smsNotes.append({n.id, n.conversation, n.time});
            while (m_smsNotes.size() > 50)
                m_smsNotes.removeFirst();
            matchSmsNotes();
        }
        if (builtInSms(n.app) || n.app == CarPrivacy::PhoneApp || n.quiet || doNotDisturb())
            return;
        const Shown shown = this->shown(n);
        if (shown.hidden)
            return;
        ++m_unseenNotifications;
        Q_EMIT banner({{QStringLiteral("kind"), QStringLiteral("notification")},
                       {QStringLiteral("id"), n.id},
                       {QStringLiteral("app"), n.app},
                       {QStringLiteral("conversation"), n.conversation},
                       {QStringLiteral("title"), shown.title},
                       {QStringLiteral("text"), shown.text},
                       {QStringLiteral("appName"), n.appName},
                       {QStringLiteral("message"), n.category.startsWith(QLatin1String("im")) || n.category.startsWith(QLatin1String("email")) || !n.conversation.isEmpty()},
                       {QStringLiteral("icon"), n.appIcon.isEmpty() ? AppList::appIcon(n.app) : n.appIcon}});
    });
    updateActive();
}

bool Host::doNotDisturb() const
{
    return m_session->doNotDisturb();
}

void Host::setForcedActive(bool on)
{
    m_forced = on;
    updateActive();
}

void Host::updateActive()
{
    const bool active = m_forced || m_session->connected();
    if (active == m_active)
        return;
    m_active = active;
    m_contacts->setActive(active);
    m_sms->setActive(active && !m_smsReplaced);
    m_history->setActive(active);
    m_telephony->setActive(active);
    m_media->setActive(active);
    m_notifications->setActive(active);
    if (active) {
        if (!m_smsReplaced)
            m_sms->fetchChats();
        m_history->fetch();
    } else {
        // Nothing private stays in memory without a car.
        m_contactData.clear();
        m_byNumber.clear();
        m_byId.clear();
        m_chats.clear();
        m_calls.clear();
        m_openNumbers.clear();
        m_openMessages.clear();
        m_unseenNotifications = 0;
        rebuildContacts();
        rebuildAll();
    }
    Q_EMIT activeChanged();
}

static const char *const Colours[] = {"#e74c3c", "#8e44ad", "#2980b9", "#16a085", "#d35400", "#27ae60",
                                      "#c0392b", "#2c3e50", "#7f8c8d", "#f39c12", "#1abc9c", "#9b59b6"};

static QString initials(const QString &name)
{
    QString out;
    for (const QString &w : name.split(QLatin1Char(' '), Qt::SkipEmptyParts)) {
        if (w.at(0).isLetterOrNumber())
            out += w.at(0).toUpper();
        if (out.size() == 2)
            break;
    }
    return out;
}

static QString colour(const QString &name)
{
    uint h = 0;
    for (const QChar c : name)
        h = h * 31 + c.unicode();
    return QString::fromLatin1(Colours[h % (sizeof(Colours) / sizeof(*Colours))]);
}

Host::Person Host::person(const QString &number) const
{
    const auto it = m_byNumber.constFind(PhoneNumber::key(number));
    if (it == m_byNumber.cend() || PhoneNumber::key(number).isEmpty())
        return {QString(), number, false};
    const Contact &c = m_contactData.at(*it);
    return {c.id, c.name, !c.photo.isNull()};
}

QString Host::displayName(const QString &number) const
{
    return person(number).name;
}

QVariantMap Host::personFields(const QString &number) const
{
    const Person p = person(number);
    return {{QStringLiteral("title"), p.name},
            {QStringLiteral("photo"), p.hasPhoto ? QStringLiteral("image://contact/") + QString::fromLatin1(p.id.toUtf8().toPercentEncoding()) : QString()},
            {QStringLiteral("initials"), initials(p.name)},
            {QStringLiteral("colour"), colour(p.name)}};
}

QImage Host::photo(const QString &id) const
{
    const auto it = m_byId.constFind(id);
    return it == m_byId.cend() ? QImage() : m_contactData.at(*it).photo;
}

QString Host::formatTime(const QDateTime &time)
{
    if (!time.isValid())
        return {};
    const QDate today = QDate::currentDate();
    const QDate d = time.date();
    const QLocale locale;
    if (d == today)
        return locale.toString(time.time(), QLocale::ShortFormat);
    if (d == today.addDays(-1))
        return i18nc("@info time of a message or call", "yesterday");
    if (d > today.addDays(-7))
        return locale.dayName(d.dayOfWeek(), QLocale::ShortFormat);
    return locale.toString(d, QLocale::ShortFormat);
}

QVariantList Host::contactList(const QList<Contact> &data)
{
    QList<int> order;
    for (int i = 0; i < data.size(); ++i)
        if (!data.at(i).numbers.isEmpty())
            order << i;
    std::sort(order.begin(), order.end(), [&data](int a, int b) { return data.at(a).name.localeAwareCompare(data.at(b).name) < 0; });
    QVariantList list;
    for (int i : std::as_const(order)) {
        const Contact &c = data.at(i);
        QVariantList numbers;
        for (int k = 0; k < c.numbers.size(); ++k) {
            const QString label = c.labels.value(k);
            QString text;
            if (label.contains(QLatin1String("cell")))
                text = i18nc("@info phone number type", "Mobile");
            else if (label.contains(QLatin1String("work")))
                text = i18nc("@info phone number type", "Work");
            else if (label.contains(QLatin1String("home")))
                text = i18nc("@info phone number type", "Home");
            numbers << QVariantMap{{QStringLiteral("number"), c.numbers.at(k)}, {QStringLiteral("label"), text}};
        }
        QString letter = c.name.left(1).toUpper();
        if (letter.isEmpty() || !letter.at(0).isLetter())
            letter = QStringLiteral("#");
        list << QVariantMap{{QStringLiteral("id"), c.id},
                                     {QStringLiteral("title"), c.name},
                                     {QStringLiteral("letter"), letter},
                                     {QStringLiteral("photo"), c.photo.isNull() ? QString() : QStringLiteral("image://contact/") + QString::fromLatin1(c.id.toUtf8().toPercentEncoding())},
                                     {QStringLiteral("initials"), initials(c.name)},
                                     {QStringLiteral("colour"), colour(c.name)},
                                     {QStringLiteral("numbers"), numbers}};
    }
    return list;
}

void Host::rebuildContacts()
{
    m_byNumber.clear();
    m_byId.clear();
    for (int i = 0; i < m_contactData.size(); ++i) {
        const Contact &c = m_contactData.at(i);
        m_byId.insert(c.id, i);
        for (const QString &n : c.numbers) {
            const QString k = PhoneNumber::key(n);
            if (!k.isEmpty() && !m_byNumber.contains(k))
                m_byNumber.insert(k, i);
        }
    }
    m_contactList = contactList(m_contactData);
    Q_EMIT contactsChanged();
}

int Host::smsVisibility() const
{
    return m_privacy->visibility(m_sms->ownerApp(), m_sms->ownerApp() == CarPrivacy::SmsApp ? CarPrivacy::SmsNotifyRc : QString());
}

int Host::phoneVisibility() const
{
    return m_privacy->visibility(CarPrivacy::PhoneApp, CarPrivacy::PhoneNotifyRc);
}

int Host::appVisibility(const QString &desktopEntry, const QString &notifyRcName) const
{
    if (doNotDisturb())
        return CarPrivacy::Hidden;
    return m_privacy->visibility(desktopEntry, notifyRcName);
}

QVariantMap Host::resolveCaller(const QString &number) const
{
    // Callers are senders, as in the call lists.
    if (!m_active || phoneVisibility() > CarPrivacy::Sender)
        return {{QStringLiteral("name"), QString()}};
    const Person p = person(number);
    return {{QStringLiteral("name"), p.id.isEmpty() ? QString() : p.name}};
}

Host::Shown Host::shown(const Notification &n) const
{
    int visibility = m_privacy->visibility(n.app, n.notifyRc, n.visibility);
    // As on the lock screen: only messages have a sender in their summary.
    const bool message = n.category == QLatin1String("im") || n.category.startsWith(QLatin1String("im."))
        || n.category == QLatin1String("email") || n.category.startsWith(QLatin1String("email.")) || n.category == QLatin1String("call")
        || n.category.startsWith(QLatin1String("call.")) || n.category == QLatin1String("x-kde.incoming-call");
    if (visibility == CarPrivacy::Sender && n.publicSummary.isEmpty() && !message)
        visibility = CarPrivacy::Application;
    Shown s;
    switch (visibility) {
    case CarPrivacy::Full:
        s.title = n.summary.isEmpty() ? n.appName : n.summary;
        s.text = n.body;
        s.content = true;
        break;
    case CarPrivacy::Sender:
        s.title = !n.publicSummary.isEmpty() ? n.publicSummary : !n.summary.isEmpty() ? n.summary : n.appName;
        s.text = message ? i18nc("@info", "New message") : i18nc("@info", "New notification");
        break;
    case CarPrivacy::Application:
        s.title = n.appName;
        s.text = i18nc("@info", "New notification");
        break;
    default:
        s.hidden = true;
    }
    return s;
}

void Host::rebuildConversations()
{
    m_conversations.clear();
    const int visibility = smsVisibility();
    if (doNotDisturb() || visibility == CarPrivacy::Hidden)
        return;
    if (visibility == CarPrivacy::Application) {
        // One entry for all conversations, without senders.
        int unread = 0;
        QDateTime last;
        for (const SmsChat &c : std::as_const(m_chats)) {
            unread += c.unread;
            last = qMax(last, c.lastTime);
        }
        if (m_chats.isEmpty())
            return;
        m_conversations << QVariantMap{{QStringLiteral("key"), QString()},
                                       {QStringLiteral("title"), i18nc("@title SMS without sender", "SMS")},
                                       {QStringLiteral("photo"), QString()},
                                       {QStringLiteral("initials"), QString()},
                                       {QStringLiteral("colour"), QStringLiteral("#3498db")},
                                       {QStringLiteral("preview"), unread ? i18ncp("@info", "%1 new message", "%1 new messages", unread)
                                                                          : i18nc("@info", "Content hidden")},
                                       {QStringLiteral("hidden"), true},
                                       {QStringLiteral("time"), formatTime(last)},
                                       {QStringLiteral("unread"), unread},
                                       {QStringLiteral("pending"), unread > 0}};
        return;
    }
    const bool content = visibility == CarPrivacy::Full;
    QList<SmsChat> chats = m_chats;
    std::sort(chats.begin(), chats.end(), [](const SmsChat &a, const SmsChat &b) { return a.lastTime > b.lastTime; });
    for (const SmsChat &c : std::as_const(chats)) {
        QVariantMap m = c.numbers.size() == 1 ? personFields(c.numbers.first()) : QVariantMap{};
        if (c.numbers.size() != 1) {
            QStringList names;
            for (const QString &n : c.numbers)
                names << displayName(n);
            m = {{QStringLiteral("title"), names.join(QStringLiteral(", "))},
                 {QStringLiteral("photo"), QString()},
                 {QStringLiteral("initials"), QString::number(c.numbers.size())},
                 {QStringLiteral("colour"), colour(names.join(QString()))}};
        }
        QString preview;
        if (content)
            preview = c.lastSentByMe ? i18nc("@info own message in a preview", "You: %1", c.lastText) : c.lastText;
        else
            preview = c.unread ? i18nc("@info", "New message") : i18nc("@info", "Content hidden");
        m.insert(QStringLiteral("key"), c.numbers.join(QLatin1Char('~')));
        m.insert(QStringLiteral("preview"), preview);
        m.insert(QStringLiteral("hidden"), !content);
        m.insert(QStringLiteral("time"), formatTime(c.lastTime));
        m.insert(QStringLiteral("unread"), c.unread);
        m.insert(QStringLiteral("sim"), shownSim(c.sim));
        m.insert(QStringLiteral("pending"), c.unread > 0 && !m_smsAside.contains(c.numbers.join(QLatin1Char('~'))));
        m_conversations << m;
    }
}

void Host::rebuildNotifications()
{
    m_notificationList.clear();
    m_quiet = 0;
    if (doNotDisturb())
        return;
    for (const Notification &n : m_notifications->list()) {
        // Messages and calls appear through their built-in functions.
        if (builtInSms(n.app) || n.app == CarPrivacy::PhoneApp)
            continue;
        const Shown shown = this->shown(n);
        if (shown.hidden)
            continue;
        m_notificationList << fields(n, shown);
        m_quiet += n.quiet;
    }
}

QVariantMap Host::fields(const Notification &n, const Shown &shown)
{
    return {{QStringLiteral("id"), n.id},
            {QStringLiteral("app"), n.app},
            {QStringLiteral("appName"), n.appName},
            {QStringLiteral("appIcon"), n.appIcon.isEmpty() ? AppList::appIcon(n.app) : n.appIcon},
            {QStringLiteral("title"), shown.title},
            {QStringLiteral("text"), shown.text},
            {QStringLiteral("hidden"), !shown.content},
            {QStringLiteral("time"), formatTime(n.time)},
            {QStringLiteral("replyable"), n.replyable && shown.content},
            {QStringLiteral("conversation"), n.conversation}};
}

QVariantMap Host::openedNotification(uint id) const
{
    if (doNotDisturb())
        return {};
    for (const Notification &n : m_notifications->list()) {
        if (n.id != id || builtInSms(n.app) || n.app == CarPrivacy::PhoneApp)
            continue;
        Shown shown = this->shown(n);
        if (shown.hidden)
            return {};
        // The setting itself, before notifications without a sender fall
        // back to the application: what the user opens is shown from
        // "only the sender" on.
        if (m_privacy->visibility(n.app, n.notifyRc, n.visibility) <= CarPrivacy::Sender) {
            shown.title = n.summary.isEmpty() ? n.appName : n.summary;
            shown.text = n.body;
            shown.content = true;
        }
        return fields(n, shown);
    }
    return {};
}

void Host::rebuildCalls()
{
    m_recentCalls.clear();
    m_frequent.clear();
    // Callers are senders: the lists need at least the sender.
    if (doNotDisturb() || phoneVisibility() > CarPrivacy::Sender)
        return;
    QHash<QString, int> counts;
    QHash<QString, QString> numberOf;
    for (const CallRecord &r : std::as_const(m_calls)) {
        if (m_recentCalls.size() < RecentCalls) {
            QVariantMap m = personFields(r.number);
            m.insert(QStringLiteral("number"), r.number);
            m.insert(QStringLiteral("time"), formatTime(r.time));
            m.insert(QStringLiteral("missed"), r.missed);
            m.insert(QStringLiteral("simId"), r.sim);
            m.insert(QStringLiteral("sim"), shownSim(r.sim));
            m.insert(QStringLiteral("incoming"), r.incoming);
            m.insert(QStringLiteral("unanswered"), r.unanswered);
            m.insert(QStringLiteral("kind"), r.missed ? i18nc("@info call", "missed")
                                             : r.incoming ? i18nc("@info call", "incoming")
                                             : r.unanswered ? i18nc("@info outgoing call", "not reached")
                                                            : i18nc("@info call", "outgoing"));
            m.insert(QStringLiteral("kindIcon"), r.missed ? QStringLiteral("call-missed") : r.incoming ? QStringLiteral("call-incoming") : QStringLiteral("call-outgoing"));
            m_recentCalls << m;
        }
        const Person p = person(r.number);
        if (p.id.isEmpty())
            continue;
        counts[p.id] += 1;
        if (!numberOf.contains(p.id))
            numberOf.insert(p.id, r.number);
    }
    QStringList ids = counts.keys();
    std::sort(ids.begin(), ids.end(), [&](const QString &a, const QString &b) { return counts[a] > counts[b] || (counts[a] == counts[b] && a < b); });
    for (const QString &id : ids.mid(0, 12)) {
        QVariantMap m = personFields(numberOf.value(id));
        m.insert(QStringLiteral("number"), numberOf.value(id));
        m_frequent << m;
    }
}

void Host::rebuildConversation()
{
    m_conversation.clear();
    if (m_openNumbers.isEmpty()) {
        Q_EMIT conversationChanged();
        return;
    }
    const int visibility = smsVisibility();
    if (doNotDisturb() || visibility > CarPrivacy::Sender) {
        Q_EMIT conversationChanged();
        return;
    }
    // The user opened the conversation: "only the sender" hides the list
    // and the notices, not what is opened.
    QVariantMap m = m_openNumbers.size() == 1 ? personFields(m_openNumbers.first()) : QVariantMap{};
    if (m_openNumbers.size() != 1)
        for (const QVariant &c : std::as_const(m_conversations))
            if (c.toMap().value(QStringLiteral("key")).toString() == m_openNumbers.join(QLatin1Char('~')))
                m = c.toMap();
    m.insert(QStringLiteral("key"), m_openNumbers.join(QLatin1Char('~')));
    m.insert(QStringLiteral("numbers"), m_openNumbers);
    m.insert(QStringLiteral("hidden"), false);
    QVariantList messages;
    int received = 0;
    for (const SmsMessage &s : std::as_const(m_openMessages)) {
        if (!s.sentByMe)
            ++received;
        QString text = s.text;
        if (s.attachment)
            text = text.isEmpty() ? i18nc("@info MMS attachment", "[Attachment]") : text + QStringLiteral(" ") + i18nc("@info MMS attachment", "[Attachment]");
        messages << QVariantMap{{QStringLiteral("text"), text},
                                {QStringLiteral("time"), formatTime(s.time)},
                                {QStringLiteral("mine"), s.sentByMe},
                                {QStringLiteral("from"), m_openNumbers.size() > 1 && !s.sentByMe ? displayName(s.from) : QString()},
                                {QStringLiteral("sim"), shownSim(s.sim)},
                                {QStringLiteral("failed"), s.state == 4}};
    }
    m.insert(QStringLiteral("messages"), messages);
    m.insert(QStringLiteral("received"), received);
    // The SIM a reply goes through.
    QStringList sims;
    for (const Sim &s : m_telephony->sims()->list())
        sims << s.id;
    m.insert(QStringLiteral("sim"), shownSim(m_telephony->sims()->usable(replySim(m_openMessages, sims))));
    m_conversation = m;
    Q_EMIT conversationChanged();
}

void Host::rebuildCall()
{
    m_call.clear();
    const int state = m_telephony->callState();
    if (state != Telephony::None && state != Telephony::Terminated) {
        const bool ringing = state == Telephony::RingingIn || state == Telephony::Waiting;
        // "Do not disturb": incoming calls are not shown; calls the user
        // made or answered on the phone are.
        if (!(ringing && doNotDisturb())) {
            const QString number = m_telephony->callNumber();
            const bool hide = phoneVisibility() > CarPrivacy::Sender;
            if (hide) {
                m_call = {{QStringLiteral("title"), i18nc("@title call without caller", "Call")},
                          {QStringLiteral("photo"), QString()},
                          {QStringLiteral("initials"), QString()},
                          {QStringLiteral("colour"), QStringLiteral("#7f8c8d")}};
            } else {
                m_call = personFields(number);
                if (m_call.value(QStringLiteral("title")).toString().isEmpty())
                    m_call.insert(QStringLiteral("title"), i18nc("@title caller without number", "Unknown caller"));
                if (displayName(number) != number)
                    m_call.insert(QStringLiteral("number"), number);
            }
            m_call.insert(QStringLiteral("state"), state);
            m_call.insert(QStringLiteral("incoming"), m_telephony->callIncoming());
            m_call.insert(QStringLiteral("ringing"), ringing);
            m_call.insert(QStringLiteral("activeSince"), m_telephony->activeSince());
            m_call.insert(QStringLiteral("sim"), shownSim(m_telephony->callSim()));
        }
    }
    m_session->showCall(m_call);
    Q_EMIT callChanged();
}

void Host::recount()
{
    int n = 0;
    if (!doNotDisturb() && smsVisibility() != CarPrivacy::Hidden)
        for (const SmsChat &c : std::as_const(m_chats))
            n += c.unread;
    m_smsUnread = n;
    m_smsPending = 0;
    for (const QVariant &c : std::as_const(m_conversations))
        m_smsPending += c.toMap().value(QStringLiteral("pending")).toBool();
    if (!m_notificationList.isEmpty())
        n += qMin(m_unseenNotifications, int(m_notificationList.size()));
    m_unread = n;
}

void Host::rebuildAll()
{
    rebuildConversations();
    rebuildNotifications();
    rebuildCalls();
    recount();
    Q_EMIT listsChanged();
    rebuildConversation();
    rebuildCall();
}

void Host::retranslate()
{
    rebuildContacts();
    rebuildAll();
}

bool Host::builtInSms(const QString &app) const
{
    return !m_smsReplaced && app == m_sms->ownerApp();
}

QString Host::smsApp() const
{
    return m_smsReplaced ? m_sms->ownerApp() : QString();
}

void Host::setSmsReplaced(bool replaced)
{
    if (replaced == m_smsReplaced)
        return;
    m_smsReplaced = replaced;
    m_sms->setActive(m_active && !replaced);
    m_chats.clear();
    m_smsNotes.clear();
    m_smsAside.clear();
    m_openNumbers.clear();
    m_openMessages.clear();
    if (m_active && !replaced)
        m_sms->fetchChats();
    rebuildAll();
    recount();
    Q_EMIT listsChanged();
}

void Host::openConversation(const QString &key)
{
    m_openNumbers = key.split(QLatin1Char('~'), Qt::SkipEmptyParts);
    m_openMessages.clear();
    rebuildConversation();
    if (!m_openNumbers.isEmpty())
        m_sms->fetchMessages(m_openNumbers, ConversationMessages);
    // Opened is seen: its notification is done with, and where the
    // messages are shown they are read.
    dismissSms(m_openNumbers.join(QLatin1Char('~')));
    if (!doNotDisturb() && smsVisibility() <= CarPrivacy::Sender)
        for (const SmsChat &c : std::as_const(m_chats))
            if (c.numbers == m_openNumbers && c.unread > 0) {
                markRead(key);
                break;
            }
}

void Host::closeConversation()
{
    m_openNumbers.clear();
    m_openMessages.clear();
    rebuildConversation();
}

void Host::sendSms(const QString &key, const QString &text)
{
    const QStringList numbers = key.split(QLatin1Char('~'), Qt::SkipEmptyParts);
    if (numbers.isEmpty() || text.trimmed().isEmpty())
        return;
    QStringList sims;
    for (const Sim &s : m_telephony->sims()->list())
        sims << s.id;
    m_sms->send(numbers, text, sims);
}

void Host::markRead(const QString &key)
{
    const QStringList numbers = key.split(QLatin1Char('~'), Qt::SkipEmptyParts);
    m_sms->markRead(numbers);
    for (SmsChat &c : m_chats)
        if (c.numbers == numbers)
            c.unread = 0;
    rebuildConversations();
    recount();
    Q_EMIT listsChanged();
}

void Host::replyToNotification(uint id, const QString &text)
{
    m_notifications->reply(id, text);
}

void Host::dismissNotification(uint id)
{
    m_notifications->dismiss(id);
}

void Host::matchSmsNotes()
{
    // The SMS service announces a message on the bus and sends its
    // notification within moments; the notification does not name the
    // conversation.
    if (m_lastIncomingKey.isEmpty())
        return;
    for (SmsNote &note : m_smsNotes)
        if (note.key.isEmpty() && qAbs(note.time.secsTo(m_lastIncomingTime)) <= 15)
            note.key = m_lastIncomingKey;
}

void Host::dismissSms(const QString &key)
{
    if (key.isEmpty())
        return;
    for (auto it = m_smsNotes.begin(); it != m_smsNotes.end();) {
        if (it->key == key) {
            m_notifications->dismiss(it->id);
            it = m_smsNotes.erase(it);
        } else {
            ++it;
        }
    }
    if (m_smsAside.contains(key))
        return;
    m_smsAside.insert(key);
    rebuildConversations();
    recount();
    Q_EMIT listsChanged();
}

void Host::notificationsSeen()
{
    if (m_unseenNotifications == 0)
        return;
    m_unseenNotifications = 0;
    recount();
    Q_EMIT listsChanged();
}

QString Host::conversationKey(const QString &number) const
{
    const QString k = PhoneNumber::key(number);
    for (const SmsChat &c : m_chats)
        if (c.numbers.size() == 1 && PhoneNumber::key(c.numbers.first()) == k)
            return c.numbers.first();
    return PhoneNumber::normalized(number);
}

QVariantMap Host::shownSim(const QString &id) const
{
    return m_telephony->sims()->shown(id);
}

QVariantMap Host::defaultSim() const
{
    return shownSim(m_telephony->sims()->defaultSim());
}

void Host::sayOfCalls(const QString &text)
{
    Q_EMIT banner({{QStringLiteral("kind"), QStringLiteral("info")},
                   {QStringLiteral("title"), i18nc("@title", "Phone")},
                   {QStringLiteral("text"), text},
                   {QStringLiteral("icon"), QStringLiteral("call-stop")}});
}

bool Host::refuseCode(const QString &number)
{
    if (!PhoneNumber::isCode(number))
        return false;
    // Its digits alone would call somebody else.
    sayOfCalls(i18nc("@info", "Enter codes with * or # on the phone."));
    return true;
}

void Host::dial(const QString &number, const QString &sim)
{
    if (refuseCode(number))
        return;
    m_telephony->dial(PhoneNumber::normalized(number), sim);
}

void Host::dialOther(const QString &number, const QString &sim)
{
    if (refuseCode(number))
        return;
    if (m_telephony->sims()->several())
        m_telephony->dial(PhoneNumber::normalized(number), m_telephony->sims()->other(sim));
}

void Host::accept()
{
    m_telephony->accept();
}

void Host::hangUp()
{
    m_telephony->hangUp();
}
