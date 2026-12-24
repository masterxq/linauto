// SPDX-License-Identifier: GPL-3.0-or-later
#include "speechoutput.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QDir>
#include <QStandardPaths>

static const QString Service = QStringLiteral("org.linauto.Speech");
static const QString Path = QStringLiteral("/org/linauto/Speech");
static const QString Interface = QStringLiteral("org.linauto.Speech1");

SpeechOutput::SpeechOutput(QObject *parent)
    : QObject(parent)
{
    QDBusConnection bus = QDBusConnection::sessionBus();
    bus.connect(Service, Path, Interface, QStringLiteral("Finished"), this, SLOT(onFinished(uint, QString)));
    auto *watcher = new QDBusServiceWatcher(Service, bus, QDBusServiceWatcher::WatchForUnregistration, this);
    connect(watcher, &QDBusServiceWatcher::serviceUnregistered, this, &SpeechOutput::onServiceGone);
}

bool SpeechOutput::installed() const
{
    return !QStandardPaths::locate(QStandardPaths::GenericDataLocation, QStringLiteral("dbus-1/services/org.linauto.Speech.service")).isEmpty();
}

QStringList SpeechOutput::languages() const
{
    if (!installed())
        return {};
    QStringList out;
    for (const QString &dir : QStandardPaths::locateAll(QStandardPaths::GenericDataLocation, QStringLiteral("linauto/voices"), QStandardPaths::LocateDirectory))
        for (const QString &language : QDir(dir).entryList(QDir::Dirs | QDir::NoDotAndDotDot))
            if (QFile::exists(dir + u'/' + language + QStringLiteral("/voice.onnx")))
                out << language;
    out.removeDuplicates();
    return out;
}

void SpeechOutput::say(const QString &text, const QString &language, Done done)
{
    add({{}, text, language, std::move(done)});
}

void SpeechOutput::chime(const QString &name, Done done)
{
    add({name, {}, {}, std::move(done)});
}

void SpeechOutput::add(const Job &job)
{
    m_queue << job;
    if (m_queue.size() > 1)
        return;
    next();
    Q_EMIT speakingChanged();
}

static void sendStop(uint id)
{
    QDBusMessage msg = QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("Stop"));
    msg << id;
    msg.setAutoStartService(false);
    QDBusConnection::sessionBus().send(msg);
}

void SpeechOutput::next()
{
    const Job &job = m_queue.first();
    m_id = 0;
    const int call = ++m_call;
    QDBusMessage msg = QDBusMessage::createMethodCall(Service, Path, Interface, job.chime.isEmpty() ? QStringLiteral("Speak") : QStringLiteral("Chime"));
    if (job.chime.isEmpty())
        msg << job.text << job.language;
    else
        msg << job.chime;
    QVariantMap options;
    if (!m_sink.isEmpty())
        options.insert(QStringLiteral("sink"), m_sink);
    msg << options;
    auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, 5000), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, call](QDBusPendingCallWatcher *w) {
        w->deleteLater();
        const QDBusPendingReply<uint> reply = *w;
        if (call != m_call) {
            // Stopped meanwhile; a newer request is not affected.
            if (!reply.isError())
                sendStop(reply.value());
            return;
        }
        if (reply.isError())
            finish();
        else
            m_id = reply.value();
    });
}

void SpeechOutput::finish()
{
    if (m_queue.isEmpty())
        return;
    ++m_call;
    m_id = 0;
    const Done done = m_queue.takeFirst().done;
    if (!m_queue.isEmpty())
        next();
    else
        Q_EMIT speakingChanged();
    if (done)
        done();
}

void SpeechOutput::stop()
{
    if (m_queue.isEmpty())
        return;
    if (m_id != 0)
        sendStop(m_id);
    m_queue.clear();
    ++m_call;
    m_id = 0;
    Q_EMIT speakingChanged();
}

void SpeechOutput::onFinished(uint id, const QString &)
{
    if (id != 0 && id == m_id)
        finish();
}

void SpeechOutput::onServiceGone()
{
    if (m_id != 0)
        finish();
}
