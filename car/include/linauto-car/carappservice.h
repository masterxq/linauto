// SPDX-License-Identifier: LGPL-2.1-or-later
#pragma once

#include <QDBusConnection>
#include <QDBusContext>
#include <QDBusMessage>
#include <QDBusUnixFileDescriptor>
#include <QImage>
#include <QObject>
#include <QStringList>
#include <QVariantMap>

class QDBusServiceWatcher;

namespace Linauto
{

/// Version of org.linauto.CarApp1 this library implements.
inline constexpr uint ApiMajor = 1;
inline constexpr uint ApiMinor = 1;

/// D-Bus error names the host understands.
namespace Error
{
inline const QString NotFound = QStringLiteral("org.linauto.Error.NotFound");
inline const QString Unavailable = QStringLiteral("org.linauto.Error.Unavailable");
inline const QString InvalidArgs = QStringLiteral("org.linauto.Error.InvalidArgs");
inline const QString Denied = QStringLiteral("org.linauto.Error.Denied");
}

/// A reply sent later: returned by CarAppService::defer() inside a request
/// handler. Exactly one of the reply functions should be called; a
/// deferred reply that is never sent runs into the host's time limit.
class Deferred
{
public:
    Deferred() = default;
    bool isValid() const { return m_valid; }
    void reply(const QVariantMap &value) const;
    void reply(const QString &value) const;
    void replyItems(const QVariantList &items) const;
    void replyImage(const QImage &image) const;
    /// GetImage: image data of the given type from a file descriptor.
    void replyFd(const QString &mime, const QDBusUnixFileDescriptor &fd) const;
    void fail(const QString &errorName, const QString &message) const;

private:
    friend class CarAppService;
    Deferred(const QDBusConnection &bus, const QDBusMessage &message)
        : m_valid(true)
        , m_bus(bus)
        , m_message(message)
    {
    }
    bool m_valid = false;
    QDBusConnection m_bus{QString()};
    QDBusMessage m_message;
};

/// The application side of org.linauto.CarApp1. Subclass it, implement
/// screen() and whatever else the application offers, and call
/// registerService() with the bus name of the desktop entry
/// (X-Linauto-BusName).
///
/// Handlers run in the thread of the object and must answer quickly
/// (the host waits 1 s before it shows a loading indicator, 5 s at most).
/// A handler that needs longer calls defer() and answers through the
/// returned Deferred. A handler that cannot answer calls fail().
class CarAppService : public QObject, protected QDBusContext
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.linauto.CarApp1")
    Q_PROPERTY(uint ApiVersion READ apiVersion)
    /// Between the host's Hello and Goodbye (or the host leaving the bus).
    Q_PROPERTY(bool hostConnected READ hostConnected NOTIFY hostConnectedChanged SCRIPTABLE false)

public:
    explicit CarAppService(QObject *parent = nullptr);
    ~CarAppService() override;

    /// Exports the object /org/linauto/CarApp and requests busName.
    bool registerService(const QString &busName, const QDBusConnection &bus = QDBusConnection::sessionBus());

    /// Path of the first screen (default "/").
    void setRoot(const QString &path) { m_root = path; }
    /// Features announced in Hello: "conversations", "search".
    void setFeatures(const QStringList &features) { m_features = features; }
    /// Bus name of the application's own MPRIS player, if any.
    void setMprisName(const QString &name) { m_mpris = name; }

    /// Shows a screen now, such as the details of what was tapped on the map.
    /// The host does so at once while the application is in front.
    void open(const QString &appId, const QString &path);

    /// Tells the host that screens changed; no paths means all. Cheap: calls
    /// within 100 ms are merged, and nothing is sent without a host.
    void invalidate(const QStringList &paths = {});

    bool hostConnected() const { return !m_host.isEmpty(); }
    /// What the host sent in Hello: api, host_version, locale, templates,
    /// features, limits, display.
    QVariantMap hostInfo() const { return m_hostInfo; }

    uint apiVersion() const { return ApiMinor; }

public Q_SLOTS:
    // org.linauto.CarApp1, called over D-Bus.
    Q_SCRIPTABLE QVariantMap Hello(const QVariantMap &host);
    Q_SCRIPTABLE QVariantMap GetScreen(const QString &path, const QVariantMap &context);
    Q_SCRIPTABLE QList<QVariantMap> GetItems(const QString &path, const QString &list, uint offset, uint count);
    Q_SCRIPTABLE QVariantMap Activate(const QString &path, const QString &action, const QVariantMap &args);
    Q_SCRIPTABLE QVariantMap SubmitText(const QString &path, const QString &field, const QString &text);
    Q_SCRIPTABLE QString GetImage(const QString &id, uint size_px, QDBusUnixFileDescriptor &fd);
    Q_SCRIPTABLE QString ResolveConversation(const QString &conversation_id);
    Q_SCRIPTABLE void MapSurface(const QDBusUnixFileDescriptor &connection, const QVariantMap &view);
    Q_SCRIPTABLE void MapView(const QVariantMap &view);
    Q_SCRIPTABLE void MapZoom(int steps);
    Q_SCRIPTABLE Q_NOREPLY void ScreenClosed(const QString &path);
    Q_SCRIPTABLE Q_NOREPLY void Goodbye();

Q_SIGNALS:
    /// D-Bus signal; use invalidate() instead of emitting it.
    Q_SCRIPTABLE void Invalidated(const QStringList &paths);
    void hostConnectedChanged();

protected:
    /// Hello from the host; the default announces root, features and the
    /// MPRIS name. Extra keys may be added to the returned map.
    virtual QVariantMap hello(const QVariantMap &host);
    /// The template of a screen (see templates.h). Unknown paths: fail()
    /// with Error::NotFound.
    virtual QVariantMap screen(const QString &path, const QVariantMap &context) = 0;
    /// Rows of a paged list; the default fails with NotFound.
    virtual QVariantList items(const QString &path, const QString &list, uint offset, uint count);
    /// An action; the default fails with NotFound.
    virtual QVariantMap activate(const QString &path, const QString &action, const QVariantMap &args);
    /// Entered text; the default fails with NotFound.
    virtual QVariantMap submitText(const QString &path, const QString &field, const QString &text);
    /// An image named in a template, about sizePx on its longer side; a
    /// null image fails with NotFound. Sent as PNG.
    virtual QImage image(const QString &id, int sizePx);
    /// Path of a conversation's screen; empty fails with NotFound.
    virtual QString resolveConversation(const QString &conversationId);
    virtual void screenClosed(const QString &path);
    /// Category "navigation": draw the map in a window on this Wayland
    /// connection (start the drawing program with it as WAYLAND_SOCKET). The
    /// connection of an earlier call has ended. The default fails with
    /// NotFound.
    virtual void mapSurface(const QDBusUnixFileDescriptor &connection, const QVariantMap &view);
    /// Where the map is seen, what covers it, day or night.
    virtual void mapView(const QVariantMap &view);
    /// Closer (positive) or farther, in steps of a zoom button.
    virtual void mapZoom(int steps);
    /// The host left; the default does nothing.
    virtual void goodbye();

    /// Inside a handler: answers with a D-Bus error instead of the return
    /// value.
    void fail(const QString &errorName, const QString &message);
    /// Inside a handler: the reply follows later through the returned
    /// object; the return value of the handler is ignored.
    Deferred defer();

private:
    bool fromHost();
    void setHost(const QString &host);

    QString m_root = QStringLiteral("/");
    QStringList m_features;
    QString m_mpris;
    QString m_host;
    QString m_hostOwner;
    QVariantMap m_hostInfo;
    QStringList m_pending;
    bool m_pendingAll = false;
    bool m_flushQueued = false;
    void flushInvalidated();
    QDBusConnection m_bus{QString()};
    QDBusServiceWatcher *m_watcher = nullptr;
};

/// Encodes an image as PNG into a memfd for GetImage; invalid on failure.
QDBusUnixFileDescriptor imageToFd(const QImage &image);
/// Puts data into a memfd; invalid on failure.
QDBusUnixFileDescriptor bytesToFd(const QByteArray &data);

}
