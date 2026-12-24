// SPDX-License-Identifier: GPL-3.0-or-later
#include "carvoice.h"

#include "carapps.h"
#include "host.h"
#include "media.h"
#include "musicapps.h"
#include "session.h"
#include "settings.h"
#include "speechoutput.h"
#include "voice.h"

#include <KLocalizedString>
#include <QLocale>

/// Restriction of the car: no voice input.
static constexpr int NoVoiceInput = 4;
static constexpr int MaxResults = 20;
static constexpr int MaxMessages = 8;
static constexpr int MaxText = 600;

CarVoice::CarVoice(Voice *voice, SpeechOutput *output, Host *host, SessionState *session, Media *media, CarApps *carApps, MusicApps *musicApps,
                   Settings *settings, QObject *parent)
    : QObject(parent)
    , m_voice(voice)
    , m_output(output)
    , m_host(host)
    , m_session(session)
    , m_media(media)
    , m_carApps(carApps)
    , m_musicApps(musicApps)
    , m_settings(settings)
{
    connect(m_settings, &Settings::changed, this, &CarVoice::settingsChanged);
    connect(m_session, &SessionState::changed, this, &CarVoice::settingsChanged);
    connect(m_voice, &Voice::availableChanged, this, &CarVoice::settingsChanged);
    connect(m_host, &Host::contactsChanged, this, &CarVoice::feedContacts);
    connect(m_host, &Host::listsChanged, this, &CarVoice::feedCalls);
    connect(m_host, &Host::callChanged, this, &CarVoice::onCallChanged);
    connect(m_host, &Host::activeChanged, this, [this] {
        // Packages may have come since the last drive.
        settingsChanged();
        if (!m_host->active()) {
            m_paused = false;
            m_calling = false;
            m_voice->close();
            m_output->stop();
        }
    });
    connect(m_host, &Host::banner, this, [this](const QVariantMap &banner) {
        // Only messages of people; never into a conversation or a call.
        const bool message = banner.value(QStringLiteral("kind")) == QLatin1String("sms") || banner.value(QStringLiteral("message")).toBool();
        if (message && m_settings->readAloud() == Settings::SpeakAuto && m_voice->mode().isEmpty() && m_host->call().isEmpty())
            readBanner(banner);
    });
    connect(m_voice, &Voice::opened, this, &CarVoice::onOpened);
    connect(m_voice, &Voice::closed, this, &CarVoice::onClosed);
    connect(m_voice, &Voice::done, this, &CarVoice::onDone);
    m_callTimer.setSingleShot(true);
    m_callTimer.setInterval(15000);
    connect(&m_callTimer, &QTimer::timeout, this, [this] {
        // The call did not come about.
        if (m_calling && m_host->call().isEmpty()) {
            m_calling = false;
            resumeMusic();
            Q_EMIT notice(i18nc("@title", "Voice commands"), i18nc("@info", "The call could not be made."));
        }
    });
    m_searchTimer.setSingleShot(true);
    connect(&m_searchTimer, &QTimer::timeout, this, [this] { m_voice->offer(m_searchText, {}); });
    settingsChanged();
    feedContacts();
    feedCalls();
}

bool CarVoice::available() const
{
    return m_voice->available() && m_settings->voice() && (m_session->drivingStatus() & NoVoiceInput) == 0;
}

QString CarVoice::speechLanguage() const
{
    const QStringList voices = m_output->languages();
    const QString wanted = m_settings->language().isEmpty() ? QLocale::system().name().left(2) : m_settings->language();
    return voices.contains(wanted) ? wanted : voices.value(0);
}

bool CarVoice::canRead() const
{
    return m_settings->readAloud() != Settings::SpeakNever && !speechLanguage().isEmpty();
}

void CarVoice::settingsChanged()
{
    m_voice->setLanguage(m_settings->language());
    m_voice->setReadBack(m_settings->readAloud() != Settings::SpeakNever);
    if (available() == m_available && canRead() == m_canRead)
        return;
    m_available = available();
    m_canRead = canRead();
    if (!m_available)
        m_voice->close();
    Q_EMIT changed();
}

void CarVoice::feedContacts()
{
    m_voice->setContacts(m_host->contacts());
}

void CarVoice::feedCalls()
{
    // The calls the car may show: persons called often and lately.
    QHash<QString, double> weights;
    QStringList numbers;
    int i = 0;
    for (const QVariant &c : m_host->recentCalls()) {
        const QVariantMap m = c.toMap();
        weights[m.value(QStringLiteral("title")).toString()] += 1.0 / (1 + i++ / 10);
        const QString number = m.value(QStringLiteral("number")).toString();
        if (!numbers.contains(number))
            numbers << number;
    }
    m_voice->setCalls(weights, numbers);
}

void CarVoice::press()
{
    if (!m_host->active())
        return;
    if (!m_host->call().isEmpty()) {
        Q_EMIT notice(i18nc("@title", "Voice commands"), i18nc("@info", "Not during a call."));
        return;
    }
    settingsChanged();
    if (!available()) {
        Q_EMIT notice(i18nc("@title", "Voice commands"),
                      !m_settings->voice()      ? i18nc("@info", "Switched off in the settings on the phone.")
                      : !m_voice->available()   ? i18nc("@info", "Speech recognition is not installed on the phone.")
                                                : i18nc("@info", "The car does not allow voice input now."));
        return;
    }
    // Whatever is read aloud ends.
    if (m_voice->mode().isEmpty())
        m_output->stop();
    m_voice->press();
}

void CarVoice::onOpened()
{
    m_output->stop();
    if (m_media->playing()) {
        m_paused = true;
        m_media->pause();
    }
}

void CarVoice::onClosed()
{
    endSearch();
    if (!m_calling)
        resumeMusic();
}

void CarVoice::resumeMusic()
{
    if (!m_paused)
        return;
    m_paused = false;
    m_media->play();
}

void CarVoice::onCallChanged()
{
    const QVariantMap call = m_host->call();
    if (!call.isEmpty()) {
        m_output->stop();
        if (!m_voice->mode().isEmpty()) {
            m_calling = true;
            m_voice->close();
        }
    } else if (m_calling && !m_callTimer.isActive()) {
        m_calling = false;
        resumeMusic();
    }
    if (!call.isEmpty())
        m_callTimer.stop();
}

void CarVoice::onDone(const QString &what, const QVariantMap &details)
{
    const QString text = details.value(QStringLiteral("text")).toString();
    if (what == QLatin1String("call")) {
        m_calling = true;
        m_callTimer.start();
        m_host->dial(details.value(QStringLiteral("number")).toString());
    } else if (what == QLatin1String("message")) {
        m_host->sendSms(m_host->conversationKey(details.value(QStringLiteral("number")).toString()), text);
        Q_EMIT notice(details.value(QStringLiteral("title")).toString(), i18nc("@info", "The message is being sent."));
    } else if (what == QLatin1String("read")) {
        readWaiting();
    } else if (what == QLatin1String("play")) {
        search(text);
    } else if (what == QLatin1String("chosen")) {
        chosen(details.value(QStringLiteral("index")).toInt());
    } else if (what == QLatin1String("resume")) {
        // Music that was quiet for the microphone goes on by itself.
        if (!m_paused)
            m_media->play();
    } else if (what == QLatin1String("pause")) {
        m_paused = false;
    } else if (what == QLatin1String("next")) {
        m_media->next();
    } else if (what == QLatin1String("previous")) {
        m_media->previous();
    }
}

QStringList CarVoice::waiting() const
{
    QStringList out;
    const auto add = [&out](const QString &title, const QString &text) {
        if (out.size() < MaxMessages)
            out << title + QStringLiteral(": ") + text.left(MaxText);
    };
    for (const QVariant &c : m_host->conversations()) {
        const QVariantMap m = c.toMap();
        if (m.value(QStringLiteral("pending")).toBool())
            add(m.value(QStringLiteral("title")).toString(), m.value(QStringLiteral("preview")).toString());
    }
    for (const QVariant &n : m_host->notifications()) {
        const QVariantMap m = n.toMap();
        add(m.value(QStringLiteral("title")).toString(), m.value(QStringLiteral("text")).toString());
    }
    return out;
}

void CarVoice::say(const QString &text)
{
    m_output->say(text, speechLanguage());
}

void CarVoice::readWaiting()
{
    if (!canRead()) {
        m_voice->notice(i18nc("@info", "Nothing can be read aloud"),
                        m_settings->readAloud() == Settings::SpeakNever ? i18nc("@info", "Switched off in the settings.") : i18nc("@info", "There is no voice on the phone for it."));
        return;
    }
    const QStringList texts = waiting();
    if (texts.isEmpty()) {
        m_voice->notice(i18nc("@info", "No new messages"));
        return;
    }
    for (const QString &t : texts)
        say(t);
}

void CarVoice::readBanner(const QVariantMap &banner)
{
    if (canRead())
        say(banner.value(QStringLiteral("title")).toString() + QStringLiteral(": ") + banner.value(QStringLiteral("text")).toString().left(MaxText));
}

void CarVoice::search(const QString &text)
{
    endSearch();
    QString app = m_musicApps->standard();
    if (app.isEmpty() && m_musicApps->has(m_media->app()))
        app = m_media->app();
    if (app.isEmpty())
        app = m_musicApps->libraries().value(0).toMap().value(QStringLiteral("id")).toString();
    CarScreen *screen = app.isEmpty() ? nullptr : m_carApps->open(app, QStringLiteral("/search"));
    if (!screen) {
        m_voice->notice(i18nc("@info", "There is no music application to search in"));
        return;
    }
    m_search = screen;
    m_searchText = text;
    m_submitted = false;
    m_searchTimer.start(15000);
    connect(screen, &CarScreen::contentChanged, this, &CarVoice::searched);
    connect(screen, &CarScreen::stateChanged, this, [this] {
        if (m_search && !m_search->error().isEmpty())
            m_voice->notice(m_search->appName(), m_search->error());
    });
    QPointer<CarScreen> guard(screen);
    screen->client()->ready([this, guard](bool ok, const QString &) {
        if (!guard || guard != m_search)
            return;
        const QVariantMap info = guard->client()->appInfo();
        if (!ok || !info.value(QStringLiteral("features")).toStringList().contains(QLatin1String("search"))) {
            m_voice->notice(guard->appName(), i18nc("@info", "Searching is not possible."));
            return;
        }
        const QString path = info.value(QStringLiteral("search_path")).toString();
        if (!path.isEmpty())
            guard->setPath(path.left(200));
        guard->setShown(true);
        guard->refresh();
    });
}

void CarVoice::searched()
{
    if (!m_search || m_search->type() != QLatin1String("search") || !m_searchTimer.isActive())
        return;
    const QVariantMap content = m_search->content();
    if (!m_submitted) {
        m_submitted = true;
        m_search->submitText(content.value(QStringLiteral("field")).toString(), m_searchText);
        return;
    }
    if (content.value(QStringLiteral("query")).toString() != m_searchText)
        return;
    m_searchTimer.stop();
    m_found.clear();
    QVariantList rows;
    for (const QVariant &s : content.value(QStringLiteral("sections")).toList()) {
        const QVariantMap section = s.toMap();
        for (const QVariant &r : section.value(QStringLiteral("rows")).toList()) {
            const QVariantMap row = r.toMap();
            if (rows.size() >= MaxResults || !row.value(QStringLiteral("enabled")).toBool()
                || (row.value(QStringLiteral("push")).toString().isEmpty() && row.value(QStringLiteral("action")).toString().isEmpty()))
                continue;
            QStringList subtitle{section.value(QStringLiteral("title")).toString(), row.value(QStringLiteral("text")).toStringList().value(0)};
            subtitle.removeAll(QString());
            m_found << row;
            rows << QVariantMap{{QStringLiteral("title"), row.value(QStringLiteral("title"))},
                                {QStringLiteral("subtitle"), subtitle.join(QStringLiteral(" · "))},
                                {QStringLiteral("icon"), row.value(QStringLiteral("icon")).toString().isEmpty() ? QStringLiteral("view-media-track") : row.value(QStringLiteral("icon")).toString()}};
        }
    }
    m_voice->offer(i18nc("@title results of a search", "Results for “%1”", m_searchText), rows);
}

void CarVoice::chosen(int index)
{
    if (!m_search || index < 0 || index >= m_found.size())
        return;
    const QVariantMap row = m_found.at(index).toMap();
    const QString app = m_search->appId();
    // Something new to hear: what was quiet stays so.
    m_paused = false;
    m_media->select(app);
    const QString push = row.value(QStringLiteral("push")).toString();
    if (!push.isEmpty()) {
        Q_EMIT openRequested(app, {push});
        return;
    }
    // The screen lives until the application has answered.
    CarScreen *screen = m_search;
    m_search = nullptr;
    screen->disconnect(this);
    QPointer<CarScreen> guard(screen);
    const auto close = [this, guard] {
        if (guard)
            m_carApps->close(guard);
    };
    connect(screen, &CarScreen::result, this, [this, app, close](const QVariantMap &result) {
        const QString toast = result.value(QStringLiteral("toast")).toString();
        const QString path = result.value(QStringLiteral("push")).toString();
        if (!toast.isEmpty())
            Q_EMIT notice(m_carApps->name(app), toast);
        if (!path.isEmpty())
            Q_EMIT openRequested(app, {path});
        // Not from within its own signal.
        QTimer::singleShot(0, this, close);
    });
    screen->activate(row.value(QStringLiteral("action")).toString(), row.value(QStringLiteral("id")).toString());
}

void CarVoice::endSearch()
{
    m_searchTimer.stop();
    if (m_search) {
        m_search->disconnect(this);
        m_carApps->close(m_search);
    }
    m_search = nullptr;
}
