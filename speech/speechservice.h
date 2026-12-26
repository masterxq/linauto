// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "textfrontend.h"
#include "voicemodel.h"

#include <QAudioDevice>
#include <QDBusContext>
#include <QDBusServiceWatcher>
#include <QElapsedTimer>
#include <QIODevice>
#include <QObject>
#include <QStringList>
#include <QThread>
#include <QTimer>
#include <QVariantMap>
#include <atomic>
#include <memory>

class QAudioSink;

/// Makes speech from text on a thread of its own, sentence by sentence.
class Speaker : public QObject
{
    Q_OBJECT

public:
    /// The request to work on, 0: none. From any thread; ends the work on
    /// another one.
    void setCurrent(uint id);
    void speak(uint id, const QString &text, const QString &language, double speed);

Q_SIGNALS:
    void sentence(uint id, const QByteArray &pcm, int sampleRate);
    void done(uint id, const QString &error);

private:
    std::atomic<uint> m_current{0};
    std::unique_ptr<TextFrontend> m_frontend;
    VoiceModel m_voice;
    /// Language of the loaded voice.
    QString m_language;
};

/// org.linauto.Speech1: reads texts aloud, one at a time: a new one takes
/// the place of the one that is read. Started by D-Bus on demand, quits
/// after a while without use and gives back the memory of the voice.
class SpeechService : public QObject, protected QDBusContext
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.linauto.Speech1")
    /// Languages with an installed voice.
    Q_PROPERTY(QStringList Languages READ languages)

public:
    explicit SpeechService(QObject *parent = nullptr);
    ~SpeechService() override;
    bool registerService();

    static QStringList languages();
    /// File of the voice of a language without ".onnx", or "".
    static QString voiceFile(const QString &language);

public Q_SLOTS:
    /// Reads text aloud; returns the id of the request. Options: "sink"
    /// (s, name of the audio output, default: the default output), "speed"
    /// (d, 1: natural speed), "role" (s, media role of the stream, by which
    /// the sound server lowers music: "Navigation" for announcements of a
    /// route, default "Assistant").
    Q_SCRIPTABLE uint Speak(const QString &text, const QString &language, const QVariantMap &options);
    /// Plays a short sound: "listen", "done" or "error". Same options.
    Q_SCRIPTABLE uint Chime(const QString &name, const QVariantMap &options);
    /// Ends the request if it is still read or waits.
    Q_SCRIPTABLE void Stop(uint id);

Q_SIGNALS:
    /// Sent to the caller only: the request is read to its end, was
    /// stopped or replaced ("stopped") or failed.
    Q_SCRIPTABLE void Finished(uint id, const QString &error);

private:
    uint begin(const QVariantMap &options);
    void end(const QString &error);
    void feed(const QByteArray &pcm, int sampleRate);
    void pump();

    QThread m_thread;
    Speaker *m_speaker;
    QTimer m_quit;
    QTimer m_pump;
    uint m_id = 0;
    /// Who asked for the current request; empty without one.
    QString m_caller;
    QDBusServiceWatcher m_callers;
    QString m_sinkName;
    QByteArray m_role;
    /// The environment sets properties of streams already (checks).
    const bool m_ownProps = qEnvironmentVariableIsSet("PIPEWIRE_PROPS");
    /// Silence before the first sound (ms).
    int m_leadIn = 0;
    QAudioSink *m_sink = nullptr;
    QIODevice *m_out = nullptr;
    QByteArray m_queue;
    /// All sentences are there.
    bool m_complete = false;
    qint64 m_written = 0;
    /// Since the output took or played something.
    QElapsedTimer m_progress;
    qint64 m_played = 0;
};
