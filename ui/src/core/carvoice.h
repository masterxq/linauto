// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QObject>
#include <QPointer>
#include <QTimer>
#include <QVariantMap>

class CarApps;
class CarScreen;
class Host;
class Media;
class MusicApps;
class SessionState;
class Settings;
class SpeechOutput;
class Voice;

/// Connects the voice commands with the car: the contacts and calls they
/// know, the music that is quiet meanwhile, and what they do. Reads
/// messages aloud as set (Settings::readAloud): what the car display shows
/// of them and nothing else.
class CarVoice : public QObject
{
    Q_OBJECT
    /// The button for voice commands is of use now.
    Q_PROPERTY(bool available READ available NOTIFY changed)
    /// Texts can be read aloud.
    Q_PROPERTY(bool canRead READ canRead NOTIFY changed)

public:
    CarVoice(Voice *voice, SpeechOutput *output, Host *host, SessionState *session, Media *media, CarApps *carApps, MusicApps *musicApps,
             Settings *settings, QObject *parent = nullptr);

    bool available() const;
    bool canRead() const;

    /// The voice button of the car or on the display.
    Q_INVOKABLE void press();
    /// Reads a message the display shows (Host::banner).
    Q_INVOKABLE void readBanner(const QVariantMap &banner);

    /// What "read messages" reads: the messages that wait, as shown.
    QStringList waiting() const;

Q_SIGNALS:
    void changed();
    /// Something to say without the voice view: title, text.
    void notice(const QString &title, const QString &text);
    /// A screen of an application is to be shown.
    void openRequested(const QString &appId, const QStringList &paths);

private:
    void settingsChanged();
    void feedContacts();
    void feedCalls();
    void onOpened();
    void onClosed();
    void onDone(const QString &what, const QVariantMap &details);
    void onCallChanged();
    void resumeMusic();
    void readWaiting();
    void say(const QString &text);
    QString speechLanguage() const;
    void search(const QString &text);
    void searched();
    void chosen(int index);
    void endSearch();

    Voice *m_voice;
    SpeechOutput *m_output;
    Host *m_host;
    SessionState *m_session;
    Media *m_media;
    CarApps *m_carApps;
    MusicApps *m_musicApps;
    Settings *m_settings;

    /// The music was made quiet for the microphone and goes on later.
    bool m_paused = false;
    /// A call was started: the music goes on after it.
    bool m_calling = false;
    QTimer m_callTimer;
    bool m_available = false;
    bool m_canRead = false;

    /// The search screen of the music application.
    QPointer<CarScreen> m_search;
    QString m_searchText;
    bool m_submitted = false;
    QTimer m_searchTimer;
    QVariantList m_found;
};
