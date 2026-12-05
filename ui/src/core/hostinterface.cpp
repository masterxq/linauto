// SPDX-License-Identifier: GPL-3.0-or-later
#include "hostinterface.h"
#include "carapps.h"
#include "host.h"
#include "session.h"

#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>

static const QString Path = QStringLiteral("/org/linauto/Host");

HostInterface::HostInterface(Host *host, SessionState *session, CarApps *apps, QObject *parent)
    : QObject(parent)
    , m_host(host)
    , m_session(session)
    , m_apps(apps)
{
    m_connected = connected();
    connect(apps, &CarApps::contextChanged, this, &HostInterface::announce);
    connect(session, &SessionState::changed, this, &HostInterface::announce);
}

bool HostInterface::registerOn(const QDBusConnection &bus)
{
    QDBusConnection b(bus);
    return b.registerObject(Path, this, QDBusConnection::ExportScriptableSlots | QDBusConnection::ExportScriptableSignals | QDBusConnection::ExportScriptableProperties)
        && b.registerService(QStringLiteral("org.linauto.Host"));
}

uint HostInterface::apiVersion() const
{
    return CarTemplate::ApiMinor;
}

bool HostInterface::connected() const
{
    return m_host->active();
}

QVariantMap HostInterface::context() const
{
    return m_apps->context();
}

void HostInterface::announce()
{
    const QVariantMap ctx = context();
    QVariantMap changed{{QStringLiteral("Context"), ctx}};
    if (connected() != m_connected) {
        m_connected = connected();
        changed.insert(QStringLiteral("Connected"), m_connected);
    }
    QDBusMessage msg = QDBusMessage::createSignal(Path, QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("PropertiesChanged"));
    msg << QStringLiteral("org.linauto.Host1") << changed << QStringList();
    QDBusConnection::sessionBus().send(msg);
    Q_EMIT ContextChanged(ctx);
}

void HostInterface::Open(const QString &app_id, const QString &path)
{
    m_apps->requestOpen(app_id, path, calledFromDBus() ? message().service() : QString());
}

QVariantMap HostInterface::ResolveCaller(const QString &number)
{
    // Names of contacts only for the session, which shows calls on the
    // car's instrument cluster.
    if (calledFromDBus()) {
        const QString owner = connection().interface()->serviceOwner(QStringLiteral("org.linauto.Session")).value();
        if (owner.isEmpty() || owner != message().service()) {
            sendErrorReply(QStringLiteral("org.linauto.Error.Denied"), QStringLiteral("only for the owner of org.linauto.Session"));
            return {};
        }
    }
    return m_host->resolveCaller(number.left(64));
}

void HostInterface::ShowSection(const QString &name)
{
    Q_EMIT showSectionRequested(name);
}

bool HostInterface::Screenshot(const QString &path)
{
    return screenshot && screenshot(path);
}
