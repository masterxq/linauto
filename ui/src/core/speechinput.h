// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QObject>
#include <QStringList>
#include <QVariantMap>

class QDBusMessage;

/// Speech recognition by the service of the keyboard Keyloom
/// (io.github.masterxq.Speech1), started by D-Bus when it is used. One
/// recording at a time; ends by itself when nobody speaks any more.
class SpeechInput : public QObject
{
    Q_OBJECT

public:
    explicit SpeechInput(QObject *parent = nullptr);
    ~SpeechInput() override;

    /// Languages that can be recognised (does not start the service).
    virtual QStringList languages() const;
    /// Name of the microphone (PipeWire node); empty: the default one.
    void setSource(const QString &source) { m_source = source; }
    bool active() const { return m_active; }

    /// single: ends after one sentence. numbers: written as digits.
    virtual void start(const QString &language, bool single, bool numbers);
    /// Ends the recording; what was said is still recognised.
    virtual void stop();
    /// Ends the recording without results.
    virtual void cancel();

Q_SIGNALS:
    /// The recording ended, the results are on their way.
    void finishing();
    void level(double level);
    void partial(const QString &text);
    void final(const QString &text);
    /// After the last result; error: empty, "busy", or a reason in English.
    void finished(const QString &error);

protected:
    bool m_active = false;

private Q_SLOTS:
    void onState(uint id, const QString &state);
    void onLevel(uint id, double level);
    void onPartial(uint id, const QString &text);
    void onFinal(uint id, const QString &text);
    void onFinished(uint id, const QString &error);
    void onServiceGone();

private:
    void end(const QString &error);
    void send(const char *method);

    QString m_source;
    uint m_id = 0;
    /// Counts the calls of start(): answers to older ones are dropped.
    int m_call = 0;
    bool m_stopping = false;
};
