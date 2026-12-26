// SPDX-License-Identifier: GPL-3.0-or-later
#include "speechservice.h"

#include <QAudioFormat>
#include <QAudioSink>
#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDir>
#include <QMediaDevices>
#include <QStandardPaths>
#include <algorithm>
#include <cctype>
#include <cmath>
#include <numbers>
#include <utility>

static const QString Service = QStringLiteral("org.linauto.Speech");
static const QString Path = QStringLiteral("/org/linauto/Speech");
static const QString Interface = QStringLiteral("org.linauto.Speech1");
static const int QuitAfter = 90 * 1000;
/// An output that plays nothing for this long is given up (ms).
static const int StallAfter = 5000;
/// Silence before speech on an output of the phone (ms): amplifiers and
/// Bluetooth devices swallow or crackle over the first sound after a pause,
/// and music needs a moment to fade.
static const int LeadIn = 300;
/// Longest text read at once (characters).
static const int MaxText = 4000;

void Speaker::setCurrent(uint id)
{
    m_current = id;
    m_voice.cancel();
}

void Speaker::speak(uint id, const QString &text, const QString &language, double speed)
{
    // In this order: a request ended from here on finds the voice running.
    m_voice.resume();
    if (id != m_current)
        return;
    if (!m_frontend)
        m_frontend = std::make_unique<TextFrontend>(
            QStandardPaths::locate(QStandardPaths::GenericDataLocation, QStringLiteral("linauto/speech/lexicon.tsv")));
    if (m_language != language) {
        QString error;
        m_language.clear();
        if (!m_voice.load(SpeechService::voiceFile(language), &error)) {
            Q_EMIT done(id, error);
            return;
        }
        m_language = language;
    }
    QString before;
    for (const QString &s : TextFrontend::sentences(text, language)) {
        if (id != m_current)
            return;
        const QString phonemes = m_frontend->phonemes(s, language, m_voice.espeakVoice());
        const QByteArray pcm = m_voice.speak(phonemes, speed);
        if (pcm.isEmpty())
            continue;
        Q_EMIT sentence(id, before.isEmpty() ? pcm : m_voice.pause(before) + pcm, m_voice.sampleRate());
        before = phonemes;
    }
    Q_EMIT done(id, QString());
}

SpeechService::SpeechService(QObject *parent)
    : QObject(parent)
    , m_speaker(new Speaker)
{
    m_speaker->moveToThread(&m_thread);
    connect(&m_thread, &QThread::finished, m_speaker, &QObject::deleteLater);
    connect(m_speaker, &Speaker::sentence, this, [this](uint id, const QByteArray &pcm, int rate) {
        if (id == m_id && !m_caller.isEmpty())
            feed(pcm, rate);
    });
    connect(m_speaker, &Speaker::done, this, [this](uint id, const QString &error) {
        if (id != m_id || m_caller.isEmpty())
            return;
        if (!error.isEmpty() || !m_sink)
            return end(error);
        m_complete = true;
        pump();
    });
    m_thread.start();
    m_quit.setSingleShot(true);
    m_quit.setInterval(QuitAfter);
    connect(&m_quit, &QTimer::timeout, qApp, &QCoreApplication::quit);
    m_quit.start();
    m_pump.setInterval(20);
    connect(&m_pump, &QTimer::timeout, this, &SpeechService::pump);
    // Nobody waits for the end of what a caller that quit asked for.
    m_callers.setConnection(QDBusConnection::sessionBus());
    m_callers.setWatchMode(QDBusServiceWatcher::WatchForUnregistration);
    connect(&m_callers, &QDBusServiceWatcher::serviceUnregistered, this, [this](const QString &name) {
        if (name == m_caller)
            end(QStringLiteral("stopped"));
    });
}

SpeechService::~SpeechService()
{
    m_speaker->setCurrent(0);
    delete m_sink;
    m_thread.quit();
    m_thread.wait();
}

bool SpeechService::registerService()
{
    auto bus = QDBusConnection::sessionBus();
    return bus.registerObject(Path, this, QDBusConnection::ExportScriptableContents | QDBusConnection::ExportAllProperties) && bus.registerService(Service);
}

QString SpeechService::voiceFile(const QString &language)
{
    if (language.contains(QLatin1Char('/')))
        return {};
    const QString f = QStandardPaths::locate(QStandardPaths::GenericDataLocation, QStringLiteral("linauto/voices/%1/voice.onnx").arg(language));
    return f.chopped(f.isEmpty() ? 0 : 5);
}

QStringList SpeechService::languages()
{
    QStringList list;
    for (const QString &dir : QStandardPaths::locateAll(QStandardPaths::GenericDataLocation, QStringLiteral("linauto/voices"), QStandardPaths::LocateDirectory))
        for (const QString &l : QDir(dir).entryList(QDir::Dirs | QDir::NoDotAndDotDot))
            if (!list.contains(l) && !voiceFile(l).isEmpty())
                list << l;
    return list;
}

uint SpeechService::begin(const QVariantMap &options)
{
    end(QStringLiteral("stopped"));
    m_quit.stop();
    m_caller = calledFromDBus() ? message().service() : QStringLiteral("-");
    if (calledFromDBus())
        m_callers.setWatchedServices({m_caller});
    m_sinkName = options.value(QStringLiteral("sink")).toString();
    m_role = options.value(QStringLiteral("role")).toString().toLatin1();
    // It becomes part of a list of properties.
    if (m_role.isEmpty() || std::any_of(m_role.begin(), m_role.end(), [](char c) { return !std::isalnum(uchar(c)); }))
        m_role = "Assistant";
    m_leadIn = 0;
    m_complete = false;
    m_speaker->setCurrent(++m_id);
    return m_id;
}

uint SpeechService::Speak(const QString &text, const QString &language, const QVariantMap &options)
{
    if (voiceFile(language).isEmpty()) {
        if (calledFromDBus())
            sendErrorReply(QStringLiteral("org.linauto.Speech.Error.NoVoice"), QStringLiteral("no voice installed for ") + language);
        return 0;
    }
    const uint id = begin(options);
    m_leadIn = LeadIn;
    const double speed = options.value(QStringLiteral("speed"), 1.0).toDouble();
    QMetaObject::invokeMethod(
        m_speaker, [s = m_speaker, id, text = text.left(MaxText), language, speed] { s->speak(id, text, language, speed); }, Qt::QueuedConnection);
    return id;
}

uint SpeechService::Chime(const QString &name, const QVariantMap &options)
{
    const uint id = begin(options);
    // Two short tones: up for "listen", down for "error"; one for "done".
    const int rate = 22050;
    QList<std::pair<double, double>> tones{{660, 0.07}, {880, 0.11}};
    if (name == QLatin1String("done"))
        tones = {{880, 0.09}};
    else if (name == QLatin1String("error"))
        tones = {{520, 0.09}, {390, 0.14}};
    QByteArray pcm;
    for (const auto &[hz, seconds] : tones) {
        const int n = int(rate * seconds);
        for (int i = 0; i < n; ++i) {
            const double ramp = std::min({1.0, i / (rate * 0.008), (n - i) / (rate * 0.02)});
            const auto v = qint16(9000 * ramp * std::sin(2 * std::numbers::pi * hz * i / rate));
            pcm.append(reinterpret_cast<const char *>(&v), 2);
        }
    }
    // The output may hold back the last milliseconds until it is closed;
    // they are silent, not a click into the microphone that opens then.
    // (A sentence ends with silence of its own.)
    pcm.append(QByteArray(2 * (rate * 40 / 1000), '\0'));
    // After the reply: the caller knows the id before the end.
    QMetaObject::invokeMethod(
        this,
        [this, id, pcm] {
            if (id != m_id || m_caller.isEmpty())
                return;
            feed(pcm, rate);
            if (m_caller.isEmpty())
                return;
            m_complete = true;
            pump();
        },
        Qt::QueuedConnection);
    return id;
}

void SpeechService::Stop(uint id)
{
    if (id == m_id)
        end(QStringLiteral("stopped"));
}

void SpeechService::feed(const QByteArray &pcm, int sampleRate)
{
    if (!m_sink) {
        QAudioDevice device = QMediaDevices::defaultAudioOutput();
        if (!m_sinkName.isEmpty())
            for (const QAudioDevice &d : QMediaDevices::audioOutputs())
                if (QString::fromUtf8(d.id()) == m_sinkName) {
                    device = d;
                    // A car: always ready, and it lowers its music itself.
                    m_leadIn = 0;
                }
        QAudioFormat format;
        format.setSampleRate(sampleRate);
        format.setChannelCount(1);
        format.setSampleFormat(QAudioFormat::Int16);
        if (device.isNull())
            return end(QStringLiteral("no audio output"));
        // QAudioSink has no interface for the role. PipeWire reads this when a
        // stream connects.
        if (!m_ownProps)
            qputenv("PIPEWIRE_PROPS", "{ media.role = " + m_role + " }");
        m_sink = new QAudioSink(device, format, this);
        m_sink->setBufferSize(sampleRate * 2 / 4); // 250 ms
        m_out = m_sink->start();
        if (!m_out)
            return end(QStringLiteral("cannot open the audio output"));
        m_written = 0;
        m_played = 0;
        m_progress.start();
        m_pump.start();
    }
    if (m_leadIn > 0)
        m_queue += QByteArray(2 * (sampleRate * std::exchange(m_leadIn, 0) / 1000), '\0');
    m_queue += pcm;
    pump();
}

void SpeechService::pump()
{
    if (!m_sink || !m_out)
        return;
    if (m_sink->state() == QAudio::StoppedState)
        return end(QStringLiteral("the audio output was closed"));
    if (const qint64 played = m_sink->processedUSecs(); played != m_played || (m_queue.isEmpty() && !m_complete)) {
        m_played = played;
        m_progress.restart();
    } else if (m_progress.hasExpired(StallAfter)) {
        return end(QStringLiteral("the audio output does not play"));
    }
    if (!m_queue.isEmpty()) {
        const qint64 n = m_out->write(m_queue.constData(), std::min<qint64>(m_queue.size(), m_sink->bytesFree() & ~1));
        if (n > 0) {
            m_queue.remove(0, n);
            m_written += n;
        }
        return;
    }
    // Played, by the clock of the output; the sum covers what lies in the
    // buffers behind it.
    if (m_complete) {
        const qint64 total = m_written * 1000000 / (2 * qint64(m_sink->format().sampleRate()));
        if (m_sink->processedUSecs() >= total || m_sink->state() == QAudio::IdleState || m_sink->state() == QAudio::StoppedState) {
            m_complete = false;
            QTimer::singleShot(120, this, [this, id = m_id] {
                if (id == m_id && m_queue.isEmpty())
                    end(QString());
            });
        }
    }
}

void SpeechService::end(const QString &error)
{
    m_speaker->setCurrent(0);
    m_pump.stop();
    m_queue.clear();
    if (m_sink) {
        m_sink->reset();
        m_sink->deleteLater();
        m_sink = nullptr;
        m_out = nullptr;
    }
    if (!m_caller.isEmpty()) {
        QDBusMessage msg = QDBusMessage::createTargetedSignal(m_caller, Path, Interface, QStringLiteral("Finished"));
        msg << m_id << error;
        QDBusConnection::sessionBus().send(msg);
        m_caller.clear();
    }
    m_quit.start();
}
