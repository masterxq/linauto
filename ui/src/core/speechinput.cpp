// SPDX-License-Identifier: GPL-3.0-or-later
#include "speechinput.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QDir>
#include <QStandardPaths>

static const QString Service = QStringLiteral("io.github.masterxq.Speech");
static const QString Path = QStringLiteral("/io/github/masterxq/Speech");
static const QString Interface = QStringLiteral("io.github.masterxq.Speech1");

SpeechInput::SpeechInput(QObject *parent)
    : QObject(parent)
{
    QDBusConnection bus = QDBusConnection::sessionBus();
    const auto connectSignal = [&](const char *name, const char *slot) { bus.connect(Service, Path, Interface, QString::fromLatin1(name), this, slot); };
    connectSignal("StateChanged", SLOT(onState(uint, QString)));
    connectSignal("Level", SLOT(onLevel(uint, double)));
    connectSignal("Partial", SLOT(onPartial(uint, QString)));
    connectSignal("Final", SLOT(onFinal(uint, QString)));
    connectSignal("Finished", SLOT(onFinished(uint, QString)));
    auto *watcher = new QDBusServiceWatcher(Service, bus, QDBusServiceWatcher::WatchForUnregistration, this);
    connect(watcher, &QDBusServiceWatcher::serviceUnregistered, this, &SpeechInput::onServiceGone);
}

SpeechInput::~SpeechInput()
{
    if (m_active && m_id != 0)
        send("Cancel");
}

QStringList SpeechInput::languages() const
{
    // The service has to be there as well as its models.
    if (QStandardPaths::locate(QStandardPaths::GenericDataLocation, QStringLiteral("dbus-1/services/io.github.masterxq.Speech.service")).isEmpty())
        return {};
    QStringList out;
    for (const QString &dir : QStandardPaths::locateAll(QStandardPaths::GenericDataLocation, QStringLiteral("keyloom/speech"), QStandardPaths::LocateDirectory))
        out << QDir(dir).entryList(QDir::Dirs | QDir::NoDotAndDotDot);
    out.removeDuplicates();
    return out;
}

void SpeechInput::send(const char *method)
{
    QDBusMessage msg = QDBusMessage::createMethodCall(Service, Path, Interface, QString::fromLatin1(method));
    msg << m_id;
    msg.setAutoStartService(false);
    QDBusConnection::sessionBus().send(msg);
}

void SpeechInput::start(const QString &language, bool single, bool numbers)
{
    cancel();
    m_active = true;
    m_stopping = false;
    m_id = 0;
    const int call = ++m_call;
    QDBusMessage msg = QDBusMessage::createMethodCall(Service, Path, Interface, QStringLiteral("Start"));
    msg << QVariantMap{{QStringLiteral("language"), language}, {QStringLiteral("source"), m_source}, {QStringLiteral("single"), single}, {QStringLiteral("numbers"), numbers}};
    auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, 10000), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, call](QDBusPendingCallWatcher *w) {
        w->deleteLater();
        const QDBusPendingReply<uint> reply = *w;
        if (call != m_call || !m_active) {
            // Cancelled meanwhile.
            if (!reply.isError() && !m_active) {
                m_id = reply.value();
                send("Cancel");
            }
            return;
        }
        if (reply.isError()) {
            end(reply.error().name().endsWith(QLatin1String(".Busy")) ? QStringLiteral("busy") : reply.error().message());
            return;
        }
        m_id = reply.value();
        if (m_stopping)
            send("Stop");
    });
}

void SpeechInput::stop()
{
    if (!m_active || m_stopping)
        return;
    m_stopping = true;
    if (m_id != 0)
        send("Stop");
}

void SpeechInput::cancel()
{
    if (!m_active)
        return;
    m_active = false;
    if (m_id != 0)
        send("Cancel");
}

void SpeechInput::end(const QString &error)
{
    if (!m_active)
        return;
    m_active = false;
    Q_EMIT finished(error);
}

void SpeechInput::onState(uint id, const QString &state)
{
    if (m_active && id == m_id && state == QLatin1String("finishing"))
        Q_EMIT finishing();
}

void SpeechInput::onLevel(uint id, double value)
{
    if (m_active && id == m_id)
        Q_EMIT level(value);
}

void SpeechInput::onPartial(uint id, const QString &text)
{
    if (m_active && id == m_id)
        Q_EMIT partial(text);
}

void SpeechInput::onFinal(uint id, const QString &text)
{
    if (m_active && id == m_id)
        Q_EMIT final(text);
}

void SpeechInput::onFinished(uint id, const QString &error)
{
    if (m_active && id == m_id)
        end(error);
}

void SpeechInput::onServiceGone()
{
    if (m_active && m_id != 0)
        end(QStringLiteral("the speech service ended"));
}
