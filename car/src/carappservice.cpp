// SPDX-License-Identifier: LGPL-2.1-or-later
#include "linauto-car/carappservice.h"

#include <QBuffer>
#include <QDBusArgument>
#include <QDBusConnectionInterface>
#include <QDBusMetaType>
#include <QDBusServiceWatcher>
#include <QTimer>

#include <fcntl.h>
#include <sys/mman.h>
#include <unistd.h>

namespace Linauto
{

static const QString ObjectPath = QStringLiteral("/org/linauto/CarApp");
static const QString HostService = QStringLiteral("org.linauto.Host");

QDBusUnixFileDescriptor bytesToFd(const QByteArray &data)
{
    const int fd = memfd_create("linauto-car-image", MFD_CLOEXEC | MFD_ALLOW_SEALING);
    if (fd < 0)
        return {};
    qsizetype done = 0;
    while (done < data.size()) {
        const ssize_t n = ::write(fd, data.constData() + done, size_t(data.size() - done));
        if (n <= 0) {
            ::close(fd);
            return {};
        }
        done += n;
    }
    // The receiver reads from offset 0 and may rely on the size.
    fcntl(fd, F_ADD_SEALS, F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_WRITE | F_SEAL_SEAL);
    QDBusUnixFileDescriptor out(fd);
    ::close(fd);
    return out;
}

QDBusUnixFileDescriptor imageToFd(const QImage &image)
{
    if (image.isNull())
        return {};
    QByteArray png;
    QBuffer buffer(&png);
    buffer.open(QIODevice::WriteOnly);
    if (!image.save(&buffer, "PNG"))
        return {};
    return bytesToFd(png);
}

void Deferred::reply(const QVariantMap &value) const
{
    if (m_valid)
        m_bus.send(m_message.createReply(QVariant::fromValue(value)));
}

void Deferred::reply(const QString &value) const
{
    if (m_valid)
        m_bus.send(m_message.createReply(value));
}

void Deferred::replyItems(const QVariantList &items) const
{
    if (!m_valid)
        return;
    QList<QVariantMap> list;
    for (const QVariant &v : items)
        list << v.toMap();
    m_bus.send(m_message.createReply(QVariant::fromValue(list)));
}

void Deferred::replyImage(const QImage &image) const
{
    if (!m_valid)
        return;
    const QDBusUnixFileDescriptor fd = imageToFd(image);
    if (!fd.isValid()) {
        fail(Error::NotFound, QStringLiteral("no such image"));
        return;
    }
    m_bus.send(m_message.createReply({QStringLiteral("image/png"), QVariant::fromValue(fd)}));
}

void Deferred::replyFd(const QString &mime, const QDBusUnixFileDescriptor &fd) const
{
    if (m_valid)
        m_bus.send(m_message.createReply({mime, QVariant::fromValue(fd)}));
}

void Deferred::fail(const QString &errorName, const QString &message) const
{
    if (m_valid)
        m_bus.send(m_message.createErrorReply(errorName, message));
}

CarAppService::CarAppService(QObject *parent)
    : QObject(parent)
{
    qDBusRegisterMetaType<QList<QVariantMap>>();
}

CarAppService::~CarAppService() = default;

bool CarAppService::registerService(const QString &busName, const QDBusConnection &bus)
{
    m_bus = bus;
    if (!m_bus.registerObject(ObjectPath, this, QDBusConnection::ExportScriptableSlots | QDBusConnection::ExportScriptableSignals
                                                    | QDBusConnection::ExportScriptableProperties))
        return false;
    // Forget the host when it leaves the bus without Goodbye.
    m_watcher = new QDBusServiceWatcher(HostService, m_bus, QDBusServiceWatcher::WatchForOwnerChange, this);
    connect(m_watcher, &QDBusServiceWatcher::serviceOwnerChanged, this, [this](const QString &, const QString &, const QString &owner) {
        m_hostOwner = owner;
        if (owner != m_host)
            setHost({});
    });
    m_hostOwner = m_bus.interface()->serviceOwner(HostService).value();
    return busName.isEmpty() || m_bus.registerService(busName);
}

bool CarAppService::fromHost()
{
    if (!calledFromDBus())
        return true;
    // Only the car user interface may read the screens: they can hold
    // messages. LINAUTO_CAR_ANY_CALLER=1 lifts this for development tools.
    static const bool any = qEnvironmentVariableIntValue("LINAUTO_CAR_ANY_CALLER") == 1;
    if (any)
        return true;
    if (m_hostOwner.isEmpty())
        m_hostOwner = connection().interface()->serviceOwner(HostService).value();
    if (!m_hostOwner.isEmpty() && m_hostOwner == message().service())
        return true;
    sendErrorReply(Error::Denied, QStringLiteral("only the owner of org.linauto.Host may call this"));
    return false;
}

void CarAppService::setHost(const QString &host)
{
    if (host == m_host)
        return;
    const bool was = hostConnected();
    m_host = host;
    if (host.isEmpty()) {
        m_hostInfo.clear();
        m_pending.clear();
        m_pendingAll = false;
    }
    if (was != hostConnected())
        Q_EMIT hostConnectedChanged();
}

void CarAppService::invalidate(const QStringList &paths)
{
    if (!hostConnected())
        return;
    if (paths.isEmpty())
        m_pendingAll = true;
    for (const QString &p : paths)
        if (!m_pending.contains(p))
            m_pending << p;
    if (m_flushQueued)
        return;
    m_flushQueued = true;
    QTimer::singleShot(0, this, &CarAppService::flushInvalidated);
}

/// The first change after a quiet time goes out at once, those of the next
/// 100 ms together.
void CarAppService::flushInvalidated()
{
    if (!hostConnected() || (!m_pendingAll && m_pending.isEmpty())) {
        m_flushQueued = false;
        return;
    }
    const QStringList paths = m_pendingAll ? QStringList() : m_pending;
    m_pending.clear();
    m_pendingAll = false;
    QTimer::singleShot(100, this, &CarAppService::flushInvalidated);
    Q_EMIT Invalidated(paths);
}

void CarAppService::fail(const QString &errorName, const QString &message)
{
    if (calledFromDBus())
        sendErrorReply(errorName, message);
}

Deferred CarAppService::defer()
{
    if (!calledFromDBus())
        return {};
    setDelayedReply(true);
    return Deferred(connection(), message());
}

QVariantMap CarAppService::Hello(const QVariantMap &host)
{
    if (!fromHost())
        return {};
    m_hostInfo = host;
    setHost(calledFromDBus() ? message().service() : QStringLiteral("local"));
    return hello(host);
}

QVariantMap CarAppService::GetScreen(const QString &path, const QVariantMap &context)
{
    if (!fromHost())
        return {};
    return screen(path, context);
}

QList<QVariantMap> CarAppService::GetItems(const QString &path, const QString &list, uint offset, uint count)
{
    if (!fromHost())
        return {};
    QList<QVariantMap> out;
    for (const QVariant &v : items(path, list, offset, count))
        out << v.toMap();
    return out;
}

QVariantMap CarAppService::Activate(const QString &path, const QString &action, const QVariantMap &args)
{
    if (!fromHost())
        return {};
    return activate(path, action, args);
}

QVariantMap CarAppService::SubmitText(const QString &path, const QString &field, const QString &text)
{
    if (!fromHost())
        return {};
    return submitText(path, field, text);
}

QString CarAppService::GetImage(const QString &id, uint size_px, QDBusUnixFileDescriptor &fd)
{
    if (!fromHost())
        return {};
    const QImage img = image(id, int(qMin(size_px, 4096u)));
    if (isDelayedReply())
        return {};
    fd = imageToFd(img);
    if (!fd.isValid()) {
        fail(Error::NotFound, QStringLiteral("no such image"));
        return {};
    }
    return QStringLiteral("image/png");
}

QString CarAppService::ResolveConversation(const QString &conversation_id)
{
    if (!fromHost())
        return {};
    const QString path = resolveConversation(conversation_id);
    if (path.isEmpty() && !isDelayedReply())
        fail(Error::NotFound, QStringLiteral("no such conversation"));
    return path;
}

// Lists inside a map arrive packed.
static QVariantMap unpacked(QVariantMap view)
{
    for (QVariant &v : view)
        if (v.metaType() == QMetaType::fromType<QDBusArgument>())
            v = qdbus_cast<QVariantList>(v);
    return view;
}

void CarAppService::MapSurface(const QDBusUnixFileDescriptor &connection, const QVariantMap &view)
{
    if (fromHost())
        mapSurface(connection, unpacked(view));
}

void CarAppService::MapView(const QVariantMap &view)
{
    if (fromHost())
        mapView(unpacked(view));
}

void CarAppService::MapZoom(int steps)
{
    if (fromHost())
        mapZoom(steps);
}

void CarAppService::ScreenClosed(const QString &path)
{
    if (calledFromDBus() && message().service() != m_host)
        return;
    screenClosed(path);
}

void CarAppService::Goodbye()
{
    if (calledFromDBus() && message().service() != m_host)
        return;
    setHost({});
    goodbye();
}

QVariantMap CarAppService::hello(const QVariantMap &)
{
    QVariantMap app{{QStringLiteral("api"), ApiMinor}, {QStringLiteral("root"), m_root}, {QStringLiteral("features"), m_features}};
    if (!m_mpris.isEmpty())
        app.insert(QStringLiteral("mpris"), m_mpris);
    return app;
}

QVariantList CarAppService::items(const QString &, const QString &, uint, uint)
{
    fail(Error::NotFound, QStringLiteral("no such list"));
    return {};
}

QVariantMap CarAppService::activate(const QString &, const QString &, const QVariantMap &)
{
    fail(Error::NotFound, QStringLiteral("no such action"));
    return {};
}

QVariantMap CarAppService::submitText(const QString &, const QString &, const QString &)
{
    fail(Error::NotFound, QStringLiteral("no such field"));
    return {};
}

QImage CarAppService::image(const QString &, int)
{
    return {};
}

QString CarAppService::resolveConversation(const QString &)
{
    return {};
}

void CarAppService::screenClosed(const QString &)
{
}

void CarAppService::mapSurface(const QDBusUnixFileDescriptor &, const QVariantMap &)
{
    fail(Error::NotFound, QStringLiteral("no map"));
}

void CarAppService::mapView(const QVariantMap &)
{
}

void CarAppService::mapZoom(int)
{
}

void CarAppService::open(const QString &appId, const QString &path)
{
    if (!hostConnected())
        return;
    QDBusMessage msg = QDBusMessage::createMethodCall(HostService, QStringLiteral("/org/linauto/Host"), QStringLiteral("org.linauto.Host1"), QStringLiteral("Open"));
    msg << appId << path;
    msg.setAutoStartService(false);
    m_bus.send(msg);
}

void CarAppService::goodbye()
{
}

}
