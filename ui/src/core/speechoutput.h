// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QList>
#include <QObject>
#include <QStringList>
#include <functional>

/// Speech output by linauto-speech (org.linauto.Speech1), started by D-Bus
/// when it is used. Texts are read one after the other.
class SpeechOutput : public QObject
{
    Q_OBJECT
    /// A text is being read.
    Q_PROPERTY(bool speaking READ speaking NOTIFY speakingChanged)

public:
    using Done = std::function<void()>;
    explicit SpeechOutput(QObject *parent = nullptr);

    /// Languages with a voice (does not start the service).
    virtual QStringList languages() const;
    /// Sounds are there even without a voice.
    virtual bool installed() const;
    /// Name of the output (PipeWire node); empty: the default one.
    void setSink(const QString &sink) { m_sink = sink; }
    bool speaking() const { return !m_queue.isEmpty(); }

    /// done runs when the text was read, or could not be; not after stop().
    virtual void say(const QString &text, const QString &language, Done done = {});
    /// A short sound: "listen", "done", "error".
    virtual void chime(const QString &name, Done done = {});
    /// Ends the current text and drops the waiting ones.
    virtual void stop();

Q_SIGNALS:
    void speakingChanged();

private Q_SLOTS:
    void onFinished(uint id, const QString &error);
    void onServiceGone();

private:
    struct Job {
        QString chime;
        QString text;
        QString language;
        Done done;
    };
    void add(const Job &job);
    void next();
    void finish();

    QString m_sink;
    QList<Job> m_queue;
    uint m_id = 0;
    int m_call = 0;
};
