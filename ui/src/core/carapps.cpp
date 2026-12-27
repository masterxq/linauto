// SPDX-License-Identifier: GPL-3.0-or-later
#include "carapps.h"
#include "dbustypes.h"
#include "host.h"
#include "privacy.h"
#include "session.h"
#include "settings.h"

#include <KConfig>
#include <KConfigGroup>
#include <KDesktopFile>
#include <KLocalizedString>
#include <QBuffer>
#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusPendingCallWatcher>
#include <QDBusServiceWatcher>
#include <QDBusUnixFileDescriptor>
#include <QDir>
#include <QFile>
#include <QImageReader>
#include <QLocale>
#include <QLoggingCategory>
#include <QQmlEngine>
#include <QRegularExpression>
#include <QStandardPaths>
#include <QThreadPool>
#include <QUrl>

#include <fcntl.h>
#include <poll.h>
#include <sys/stat.h>
#include <unistd.h>

Q_LOGGING_CATEGORY(lcCarApps, "linauto.carapps", QtInfoMsg)

static const QString Interface = QStringLiteral("org.linauto.CarApp1");
static const QString ObjectPath = QStringLiteral("/org/linauto/CarApp");
const QString CarAppClient::ErrorBusy = QStringLiteral("org.linauto.Host.Error.Busy");
const QString CarAppClient::ErrorUnresponsive = QStringLiteral("org.linauto.Host.Error.Unresponsive");

/// Calls in flight per application; more fail at once.
static const int MaxInFlight = 8;
/// Invalidated signals a second before an application is not listened to
/// for MuteMs.
static const int FloodLimit = 50;
static const int MuteMs = 10000;
static const int MergeMs = 250;
static const int CachedScreens = 16;
static const qint64 MaxImageBytes = 8 * 1024 * 1024;
static const qint64 ImageCacheBytes = 32 * 1024 * 1024;
static const int ImageReadMs = 2000;

// --- CarAppInfo ------------------------------------------------------------

static bool validBusName(const QString &name)
{
    static const QRegularExpression re(QStringLiteral("^[A-Za-z_-][A-Za-z0-9_-]*(\\.[A-Za-z_-][A-Za-z0-9_-]*)+$"));
    return name.size() <= 255 && re.match(name).hasMatch();
}

static QString notifyRcOf(const QString &desktopId)
{
    // The notifyrc file that names the desktop entry: the entry of the
    // application in the notification settings.
    for (const QString &dir : QStandardPaths::locateAll(QStandardPaths::GenericDataLocation, QStringLiteral("knotifications6"), QStandardPaths::LocateDirectory)) {
        for (const QString &f : QDir(dir).entryList({QStringLiteral("*.notifyrc")}, QDir::Files)) {
            const KConfig rc(dir + QLatin1Char('/') + f, KConfig::SimpleConfig);
            QString entry = rc.group(QStringLiteral("Global")).readEntry("DesktopEntry", QString());
            if (entry.endsWith(QLatin1String(".desktop")))
                entry.chop(8);
            if (entry == desktopId)
                return f.chopped(9);
        }
    }
    return {};
}

const QStringList &CarAppInfo::knownCategories()
{
    static const QStringList names{QStringLiteral("media"),   QStringLiteral("messaging"), QStringLiteral("calling"), QStringLiteral("navigation"),
                                   QStringLiteral("poi"),     QStringLiteral("weather"),   QStringLiteral("iot"),     QStringLiteral("utility")};
    return names;
}

QString CarAppInfo::carIcon(const KDesktopFile &file)
{
    const QString icon = file.desktopGroup().readEntry("X-Linauto-Icon", QString());
    return icon.isEmpty() ? file.readIcon() : icon;
}

bool CarAppInfo::read(const QString &path, CarAppInfo &info)
{
    KDesktopFile file(path);
    const KConfigGroup g = file.desktopGroup();
    if (g.readEntry("X-Linauto-Car", QString()) != QLatin1String("template"))
        return false;
    info.busName = g.readEntry("X-Linauto-BusName", QString());
    if (!validBusName(info.busName)) {
        qCWarning(lcCarApps) << path << "has no valid X-Linauto-BusName";
        return false;
    }
    info.id = QFileInfo(path).completeBaseName();
    info.name = file.readName();
    if (info.name.isEmpty())
        info.name = info.id;
    info.icon = carIcon(file);
    info.categories.clear();
    for (const QString &name : g.readXdgListEntry("X-Linauto-Categories")) {
        if (knownCategories().contains(name))
            info.categories << name;
        else
            qCWarning(lcCarApps) << path << "names the unknown category" << name;
    }
    const QString api = g.readEntry("X-Linauto-Api", QString());
    info.compatible = api.section(QLatin1Char('.'), 0, 0).toUInt() == CarTemplate::ApiMajor;
    return true;
}

QList<CarAppInfo> CarAppInfo::scan()
{
    QList<CarAppInfo> out;
    QSet<QString> seen;
    for (const QString &dir : QStandardPaths::standardLocations(QStandardPaths::ApplicationsLocation)) {
        for (const QString &e : QDir(dir).entryList({QStringLiteral("*.desktop")}, QDir::Files)) {
            if (seen.contains(e))
                continue;
            seen.insert(e);
            const QString path = dir + QLatin1Char('/') + e;
            QFile f(path);
            // Most desktop files are not for the car: look for the key first.
            if (f.size() > 256 * 1024 || !f.open(QIODevice::ReadOnly) || !f.readAll().contains("X-Linauto-Car=template"))
                continue;
            CarAppInfo info;
            if (read(path, info)) {
                info.notifyRc = notifyRcOf(info.id);
                out << info;
            }
        }
    }
    std::sort(out.begin(), out.end(), [](const CarAppInfo &a, const CarAppInfo &b) { return a.name.localeAwareCompare(b.name) < 0; });
    return out;
}

// --- CarAppClient ----------------------------------------------------------

CarAppClient::CarAppClient(const CarAppInfo &info, CarApps *apps)
    : QObject(apps)
    , m_info(info)
    , m_apps(apps)
    , m_watcher(new QDBusServiceWatcher(info.busName, QDBusConnection::sessionBus(), QDBusServiceWatcher::WatchForOwnerChange, this))
{
    auto bus = QDBusConnection::sessionBus();
    m_owner = bus.interface()->serviceOwner(info.busName).value();
    connect(m_watcher, &QDBusServiceWatcher::serviceOwnerChanged, this, [this](const QString &, const QString &oldOwner, const QString &newOwner) {
        m_owner = newOwner;
        if (!oldOwner.isEmpty() && m_state != Inactive) {
            // The process the host talked to is gone.
            qCInfo(lcCarApps) << m_info.id << "left the bus";
            m_appInfo.clear();
            m_cache.clear();
            m_cacheOrder.clear();
            setState(Inactive);
        }
        // It is there again: worth another Hello.
        if (!newOwner.isEmpty() && m_state == Failed)
            setState(Inactive);
        Q_EMIT ownerChanged(!newOwner.isEmpty());
    });
    // The bus delivers the signal only from the current owner of the name.
    bus.connect(info.busName, ObjectPath, Interface, QStringLiteral("Invalidated"), this, SLOT(onInvalidated(QStringList)));
    m_idle.setSingleShot(true);
    m_idle.setInterval(CarApps::IdleGoodbye);
    connect(&m_idle, &QTimer::timeout, this, [this] {
        if (m_apps->frontApp() == m_info.id || m_apps->keptApp() == m_info.id) {
            m_idle.start();
            return;
        }
        goodbye();
    });
    m_invalidateTimer.setSingleShot(true);
    connect(&m_invalidateTimer, &QTimer::timeout, this, &CarAppClient::flushInvalidated);
}

CarAppClient::~CarAppClient()
{
    QDBusConnection::sessionBus().disconnect(m_info.busName, ObjectPath, Interface, QStringLiteral("Invalidated"), this, SLOT(onInvalidated(QStringList)));
}

QString CarAppClient::root() const
{
    const QString r = CarTemplate::id(m_appInfo.value(QStringLiteral("root")), m_apps->limits().id);
    return r.isEmpty() ? QStringLiteral("/") : r;
}

void CarAppClient::setState(State state)
{
    if (state == m_state)
        return;
    m_state = state;
    Q_EMIT stateChanged();
}

void CarAppClient::touch()
{
    m_idle.start();
}

void CarAppClient::send(const QString &method, const QVariantList &args, int timeoutMs, Reply done)
{
    if (m_inFlight >= MaxInFlight) {
        QTimer::singleShot(0, this, [done] {
            done(QDBusMessage::createError(ErrorBusy, QStringLiteral("too many requests")));
        });
        return;
    }
    QDBusMessage msg = QDBusMessage::createMethodCall(m_info.busName, ObjectPath, Interface, method);
    msg.setArguments(args);
    ++m_inFlight;
    touch();
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, timeoutMs), this);
    QElapsedTimer started;
    started.start();
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, done, started, timeoutMs, method](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        --m_inFlight;
        QDBusMessage reply = call->reply();
        if (reply.type() == QDBusMessage::ErrorMessage) {
            const QString name = reply.errorName();
            const bool timedOut = (name == QLatin1String("org.freedesktop.DBus.Error.NoReply") || name == QLatin1String("org.freedesktop.DBus.Error.Timeout")
                                   || name == QLatin1String("org.freedesktop.DBus.Error.TimedOut"))
                && started.elapsed() >= timeoutMs * 9 / 10;
            if (!timedOut)
                qCDebug(lcCarApps) << m_info.id << method << name << started.elapsed() << "ms";
            if (timedOut) {
                ++m_timeouts;
                qCWarning(lcCarApps) << m_info.id << method << "did not answer within" << timeoutMs << "ms";
                if (m_state == Ready)
                    setState(Unresponsive);
                reply = QDBusMessage::createError(ErrorUnresponsive, reply.errorMessage());
            }
        } else {
            m_timeouts = 0;
            if (m_state == Unresponsive)
                setState(Ready);
            qCDebug(lcCarApps) << m_info.id << method << started.elapsed() << "ms";
        }
        done(reply);
    });
}

void CarAppClient::hello()
{
    setState(Activating);
    send(QStringLiteral("Hello"), {m_apps->helloArgs()}, CarApps::HelloTimeout, [this](const QDBusMessage &reply) {
        QString error;
        if (reply.type() == QDBusMessage::ErrorMessage) {
            qCWarning(lcCarApps) << m_info.id << "Hello failed:" << reply.errorName() << reply.errorMessage().left(200);
            error = reply.errorName();
            setState(reply.errorName() == ErrorUnresponsive ? Unresponsive : Failed);
        } else {
            m_appInfo = DBusTypes::plain(reply.arguments().value(0)).toMap();
            const uint api = m_appInfo.value(QStringLiteral("api")).toUInt();
            if (api > CarTemplate::ApiMinor)
                qCInfo(lcCarApps) << m_info.id << "implements minor version" << api << "of org.linauto.CarApp1, the host" << CarTemplate::ApiMinor;
            setState(Ready);
        }
        const auto waiting = std::exchange(m_waiting, {});
        for (const auto &w : waiting)
            w(error.isEmpty(), error);
    });
}

void CarAppClient::ready(std::function<void(bool ok, const QString &error)> done)
{
    if (m_state == Ready || m_state == Unresponsive) {
        done(true, {});
        return;
    }
    m_waiting << std::move(done);
    if (m_state != Activating)
        hello();
}

void CarAppClient::call(const QString &method, const QVariantList &args, int timeoutMs, Reply done)
{
    QPointer<CarAppClient> self(this);
    ready([self, method, args, timeoutMs, done](bool ok, const QString &error) {
        if (!self)
            return;
        if (ok)
            self->send(method, args, timeoutMs, done);
        else
            done(QDBusMessage::createError(error, QStringLiteral("Hello failed")));
    });
}

void CarAppClient::screenClosed(const QString &path)
{
    if (m_state != Ready)
        return;
    QDBusMessage msg = QDBusMessage::createMethodCall(m_info.busName, ObjectPath, Interface, QStringLiteral("ScreenClosed"));
    msg << path;
    msg.setAutoStartService(false);
    QDBusConnection::sessionBus().send(msg);
}

void CarAppClient::goodbye()
{
    m_idle.stop();
    if (m_state == Ready || m_state == Unresponsive) {
        QDBusMessage msg = QDBusMessage::createMethodCall(m_info.busName, ObjectPath, Interface, QStringLiteral("Goodbye"));
        msg.setAutoStartService(false);
        QDBusConnection::sessionBus().send(msg);
    }
    m_appInfo.clear();
    m_cache.clear();
    m_cacheOrder.clear();
    m_invalidPaths.clear();
    m_invalidAll = false;
    if (m_state != Activating)
        setState(Inactive);
}

void CarAppClient::cache(const QString &path, const QVariant &raw)
{
    m_cache.insert(path, raw);
    m_cacheOrder.removeAll(path);
    m_cacheOrder << path;
    while (m_cacheOrder.size() > CachedScreens)
        m_cache.remove(m_cacheOrder.takeFirst());
}

void CarAppClient::onInvalidated(const QStringList &paths)
{
    if (m_state != Ready && m_state != Unresponsive)
        return;
    if (m_muted.isValid() && m_muted.elapsed() < MuteMs)
        return;
    if (!m_floodWindow.isValid() || m_floodWindow.elapsed() > 1000) {
        m_floodWindow.start();
        m_floodCount = 0;
    }
    if (++m_floodCount > FloodLimit) {
        qCWarning(lcCarApps) << m_info.id << "sends more than" << FloodLimit << "Invalidated signals a second; ignored for" << MuteMs << "ms";
        m_muted.start();
        // Whatever it changed is fetched once afterwards.
        m_invalidAll = true;
        QTimer::singleShot(MuteMs, this, &CarAppClient::flushInvalidated);
        return;
    }
    if (paths.isEmpty() || paths.size() > 64) {
        m_invalidAll = true;
    } else {
        for (const QString &p : paths) {
            const QString path = CarTemplate::id(p, m_apps->limits().id);
            if (!path.isEmpty())
                m_invalidPaths.insert(path);
        }
    }
    // The first one after a quiet time counts at once, those right after it
    // together: what was looked for is not kept waiting.
    if (!m_invalidateTimer.isActive())
        m_invalidateTimer.start(m_lastInvalidated.isValid() ? int(qBound(qint64(0), MergeMs - m_lastInvalidated.elapsed(), qint64(MergeMs))) : 0);
}

void CarAppClient::flushInvalidated()
{
    if (!m_invalidAll && m_invalidPaths.isEmpty())
        return;
    m_lastInvalidated.start();
    const QStringList paths = m_invalidAll ? QStringList() : QStringList(m_invalidPaths.cbegin(), m_invalidPaths.cend());
    m_invalidAll = false;
    m_invalidPaths.clear();
    for (const QString &p : paths)
        m_cache.remove(p);
    if (paths.isEmpty())
        m_cache.clear();
    Q_EMIT invalidated(paths);
}

// --- CarScreen -------------------------------------------------------------

CarScreen::CarScreen(CarApps *apps, CarAppClient *client, const QString &path)
    : QObject(apps)
    , m_apps(apps)
    , m_client(client)
    , m_path(path)
{
    m_slowTimer.setSingleShot(true);
    m_slowTimer.setInterval(CarApps::SlowAfter);
    connect(&m_slowTimer, &QTimer::timeout, this, [this] {
        if (m_loading) {
            m_slow = true;
            Q_EMIT stateChanged();
        }
    });
    m_busyTimer.setSingleShot(true);
    m_busyTimer.setInterval(300);
    connect(&m_busyTimer, &QTimer::timeout, this, &CarScreen::stateChanged);
    m_rateTimer.setSingleShot(true);
    connect(&m_rateTimer, &QTimer::timeout, this, &CarScreen::fetch);
    if (!client->info().compatible) {
        m_error = i18nc("@info", "%1 needs another version of linauto.", client->info().name);
        return;
    }
    const QVariant cached = path.isEmpty() ? QVariant() : client->cached(path);
    if (cached.isValid()) {
        m_raw = cached;
        recheck();
    }
    fetch();
}

CarScreen::~CarScreen() = default;

QString CarScreen::appId() const
{
    return m_client ? m_client->info().id : QString();
}

QString CarScreen::appName() const
{
    return m_client ? m_client->info().name : QString();
}

void CarScreen::setShown(bool shown)
{
    if (shown == m_shown)
        return;
    m_shown = shown;
    Q_EMIT shownChanged();
    if (shown && (m_dirty || m_stale) && !m_loading)
        fetch();
}

void CarScreen::setPath(const QString &path)
{
    if (path == m_path)
        return;
    m_path = path;
    Q_EMIT pathChanged();
}

QString CarScreen::errorText(const QDBusMessage &reply) const
{
    const QString name = reply.errorName();
    const QString app = appName();
    const QString detail = CarTemplate::line(reply.errorMessage(), 160);
    if (name == QLatin1String("org.linauto.Error.NotFound"))
        return detail.isEmpty() ? i18nc("@info", "Not available") : detail;
    if (name == QLatin1String("org.linauto.Error.Unavailable"))
        return detail.isEmpty() ? i18nc("@info", "Not available right now") : detail;
    if (name == QLatin1String("org.linauto.Error.Denied"))
        return i18nc("@info", "Not allowed");
    if (name == QLatin1String("org.linauto.Error.InvalidArgs"))
        return i18nc("@info", "%1 did not understand the request.", app);
    if (name == CarAppClient::ErrorUnresponsive)
        return i18nc("@info", "%1 does not answer.", app);
    if (name == CarAppClient::ErrorBusy)
        return i18nc("@info", "%1 is busy.", app);
    if (name == QLatin1String("org.freedesktop.DBus.Error.ServiceUnknown") || name == QLatin1String("org.freedesktop.DBus.Error.Spawn.ChildExited")
        || name.startsWith(QLatin1String("org.freedesktop.DBus.Error.Spawn")))
        return i18nc("@info", "%1 could not be started.", app);
    if (name == QLatin1String("org.freedesktop.DBus.Error.NoReply"))
        return i18nc("@info", "%1 stopped.", app);
    return i18nc("@info", "Error in %1.", app);
}

void CarScreen::setError(const QString &error)
{
    m_error = error;
    Q_EMIT stateChanged();
}

void CarScreen::refresh()
{
    m_fetches.clear();
    fetch();
}

void CarScreen::fetch()
{
    if (!m_client || !m_client->info().compatible)
        return;
    if (m_loading) {
        m_dirty = true;
        return;
    }
    // At most 4 templates a second per screen.
    const qint64 now = QDeadlineTimer::current().deadline();
    while (!m_fetches.isEmpty() && now - m_fetches.first() >= 1000)
        m_fetches.removeFirst();
    if (m_fetches.size() >= 4) {
        if (!m_rateTimer.isActive())
            m_rateTimer.start(int(1000 - (now - m_fetches.first())));
        return;
    }
    m_dirty = false;
    m_loading = true;
    m_slow = false;
    m_slowTimer.start();
    m_fetches << now;
    const quint64 generation = ++m_generation;
    Q_EMIT stateChanged();
    QPointer<CarScreen> self(this);
    auto onReply = [self, generation](const QDBusMessage &reply) {
        if (!self || generation != self->m_generation)
            return;
        self->m_loading = false;
        self->m_slow = false;
        self->m_slowTimer.stop();
        if (reply.type() == QDBusMessage::ErrorMessage) {
            if (self->m_content.isEmpty())
                self->m_error = self->errorText(reply);
            else
                self->m_stale = true;
            Q_EMIT self->stateChanged();
        } else {
            self->apply(reply.arguments().value(0));
        }
        if (self->m_moved && generation > self->m_moved) {
            self->m_movedShown = true;
            self->finishMoves();
        }
        if (self->m_dirty && self->m_shown && self->m_client && self->m_client->acceptsRefresh())
            self->fetch();
    };
    if (m_path.isEmpty()) {
        // The root is known after Hello.
        m_client->ready([self, generation, onReply](bool ok, const QString &error) {
            if (!self || generation != self->m_generation)
                return;
            if (!ok) {
                onReply(QDBusMessage::createError(error, QString()));
                return;
            }
            self->setPath(self->m_client->root());
            self->m_client->call(QStringLiteral("GetScreen"), {self->m_path, self->m_apps->contextFor(self->appId())}, CarApps::CallTimeout, onReply);
        });
        return;
    }
    m_client->call(QStringLiteral("GetScreen"), {m_path, m_apps->contextFor(appId())}, CarApps::CallTimeout, onReply);
}

static int rawRowsOfPagedSection(const QVariant &raw)
{
    const QVariantMap m = raw.toMap();
    const QVariantList sections = m.value(QStringLiteral("sections")).toList();
    if (!sections.isEmpty())
        return int(sections.last().toMap().value(QStringLiteral("rows")).toList().size());
    return int(m.value(QStringLiteral("rows")).toList().size());
}

static QString pagedList(const QVariant &raw)
{
    return raw.toMap().value(QStringLiteral("paged")).toMap().value(QStringLiteral("list")).toString();
}

int CarScreen::rowsIn(const QList<Page> &pages)
{
    int n = 0;
    for (const Page &page : pages)
        n += int(page.raw.size());
    return n;
}

CarScreen::Page CarScreen::checked(const QVariantList &raw) const
{
    Page page{raw, {}, 0};
    page.rows = CarTemplate::rows(raw, m_apps->options(m_client->info()), &page.hidden);
    return page;
}

QVariantMap CarScreen::head() const
{
    QVariantMap content = m_content;
    content.remove(QStringLiteral("sections"));
    return content;
}

bool CarScreen::previews() const
{
    const QVariantList all = sections();
    for (const QVariant &s : all) {
        const QVariantList rows = s.toMap().value(QStringLiteral("rows")).toList();
        for (const QVariant &r : rows)
            if (!r.toMap().value(QStringLiteral("preview")).toString().isEmpty())
                return true;
    }
    return false;
}

void CarScreen::checkAll()
{
    if (!m_client)
        return;
    for (Page &page : m_pages)
        page = checked(page.raw);
    recheck();
}

void CarScreen::apply(const QVariant &raw)
{
    const QVariant before = std::exchange(m_raw, DBusTypes::plain(raw));
    const int loaded = m_pages.isEmpty() ? 0 : rawRowsOfPagedSection(before) + rowsIn(m_pages);
    ++m_template;
    m_end = false;
    m_currentPages.clear();
    m_wantedPages.clear();
    m_fetchedPage = -1;
    if (pagedList(before) != pagedList(m_raw)) {
        m_pages.clear();
        m_items.clear();
    }
    // The pages fetched before stay until the new ones are complete.
    m_loadingMore = !m_pages.isEmpty();
    m_error.clear();
    m_stale = false;
    if (m_client)
        m_client->cache(m_path, m_raw);
    recheck();
    if (!m_pages.isEmpty())
        fetchPages({}, loaded);
    Q_EMIT stateChanged();
}

void CarScreen::recheck()
{
    if (!m_client || !m_raw.isValid())
        return;
    QVariantMap content = CarTemplate::screen(m_raw, m_apps->options(m_client->info()));
    if (!m_pages.isEmpty()) {
        QVariantList sections = content.value(QStringLiteral("sections")).toList();
        if (sections.isEmpty())
            sections << QVariantMap{{QStringLiteral("title"), QString()}, {QStringLiteral("rows"), QVariantList()}};
        QVariantMap last = sections.last().toMap();
        QVariantList rows = last.value(QStringLiteral("rows")).toList();
        // A row that moved into the template while its page is still the one
        // from before is not shown twice.
        QSet<QString> ids;
        if (m_pagesOf != m_template)
            for (const QVariant &r : std::as_const(rows))
                ids.insert(r.toMap().value(QStringLiteral("id")).toString());
        int hidden = 0;
        for (const Page &page : std::as_const(m_pages)) {
            hidden += page.hidden;
            for (const QVariant &r : page.rows)
                if (!ids.contains(r.toMap().value(QStringLiteral("id")).toString()))
                    rows << r;
        }
        last.insert(QStringLiteral("rows"), rows);
        sections.last() = last;
        content.insert(QStringLiteral("sections"), sections);
        content.insert(QStringLiteral("hidden"), content.value(QStringLiteral("hidden")).toInt() + hidden);
    }
    if (content.contains(QStringLiteral("completions"))) {
        // Another answer for the same text does not move what is shown.
        const QVariantMap before = m_content.value(QStringLiteral("completions")).toMap();
        QVariantMap c = content.value(QStringLiteral("completions")).toMap();
        const bool same = before.value(QStringLiteral("for")) == c.value(QStringLiteral("for")) && before.value(QStringLiteral("field")) == c.value(QStringLiteral("field"));
        c.insert(QStringLiteral("places"), CarTemplate::places(same ? before.value(QStringLiteral("places")).toList() : QVariantList(),
                                                               c.take(QStringLiteral("entries")).toList(), m_apps->limits().completionPlaces));
        content.insert(QStringLiteral("completions"), c);
    }
    if (m_end) {
        QVariantMap paged = content.value(QStringLiteral("paged")).toMap();
        paged.insert(QStringLiteral("end"), true);
        content.insert(QStringLiteral("paged"), paged);
    }
    m_content = content;
    Q_EMIT contentChanged();
    if (!content.value(QStringLiteral("paged")).toMap().value(QStringLiteral("index")).toList().isEmpty())
        Q_EMIT itemsChanged(0, pagedTotal());
}

int CarScreen::pagedTotal() const
{
    return m_content.value(QStringLiteral("paged")).toMap().value(QStringLiteral("total")).toInt();
}

void CarScreen::chooseAccount(const QString &id)
{
    if (!m_client || m_content.value(QStringLiteral("accounts")).toMap().value(QStringLiteral("current")).toString() == id)
        return;
    m_apps->setAccount(appId(), id);
    // Templates of the other account must not show up again.
    m_client->forgetCache();
    m_pages.clear();
    m_items.clear();
    refresh();
}

void CarScreen::loadMore()
{
    if (!m_client || m_loadingMore)
        return;
    const QVariantMap paged = m_content.value(QStringLiteral("paged")).toMap();
    if (paged.isEmpty() || paged.value(QStringLiteral("end")).toBool())
        return;
    fetchPages(m_pages, rawRowsOfPagedSection(m_raw) + rowsIn(m_pages) + 1);
}

/// Fetches pages after the given ones until there are target rows, then
/// shows them all at once.
void CarScreen::fetchPages(const QList<Page> &pages, int target)
{
    const int offset = rawRowsOfPagedSection(m_raw) + rowsIn(pages);
    const int total = pagedTotal();
    const CarTemplate::Limits &limits = m_apps->limits();
    if (!m_client || m_end || offset >= target || offset >= limits.rows || (total > 0 && offset >= total)) {
        m_loadingMore = false;
        const bool old = std::exchange(m_pagesOf, m_template) != m_template;
        if (old || pages.size() != m_pages.size()) {
            m_pages = pages;
            recheck();
        }
        finishMoves();
        return;
    }
    m_loadingMore = true;
    const quint64 shown = m_template;
    const uint count = uint(limits.rowsPerPage);
    QPointer<CarScreen> self(this);
    m_client->call(QStringLiteral("GetItems"), {m_path, pagedList(m_raw), uint(offset), count}, CarApps::CallTimeout,
                   [self, shown, count, pages, target](const QDBusMessage &reply) {
                       if (!self || shown != self->m_template)
                           return;
                       if (reply.type() == QDBusMessage::ErrorMessage) {
                           self->m_loadingMore = false;
                           self->finishMoves();
                           return;
                       }
                       const QVariantList page = DBusTypes::plain(reply.arguments().value(0)).toList().mid(0, count);
                       self->m_end = uint(page.size()) < count;
                       self->fetchPages(page.isEmpty() ? pages : QList<Page>(pages) << self->checked(page), target);
                   });
}

QVariantMap CarScreen::item(int index)
{
    if (!m_client || index < 0 || index >= pagedTotal())
        return {};
    const int size = m_apps->limits().rowsPerPage;
    const int page = index / size;
    // The page the list comes to next is there before its rows are seen.
    want(index % size < size / 2 ? page - 1 : page + 1, false);
    want(page, true);
    const auto it = m_items.constFind(index);
    if (it == m_items.constEnd())
        return {};
    // One by one: a hidden row keeps its place.
    int hidden = 0;
    const QVariantList row = CarTemplate::rows(QVariant(QVariantList{*it}), m_apps->options(m_client->info()), &hidden);
    return row.isEmpty() ? QVariantMap{{QStringLiteral("id"), QString()}, {QStringLiteral("enabled"), false}} : row.first().toMap();
}

/// Puts a page of a list with an index in the queue: now, or after the
/// others.
void CarScreen::want(int page, bool now)
{
    if (page < 0 || page * m_apps->limits().rowsPerPage >= pagedTotal() || m_currentPages.contains(page) || page == m_fetchedPage)
        return;
    if (!now && m_wantedPages.contains(page))
        return;
    m_wantedPages.removeAll(page);
    m_wantedPages.insert(now ? m_wantedPages.size() : 0, page);
    // More than the display holds: passed by while scrolling.
    while (m_wantedPages.size() > 3)
        m_wantedPages.removeFirst();
    QMetaObject::invokeMethod(this, &CarScreen::fetchItems, Qt::QueuedConnection);
}

void CarScreen::fetchItems()
{
    if (!m_client || m_fetchingItems || m_wantedPages.isEmpty())
        return;
    const uint count = uint(m_apps->limits().rowsPerPage);
    const int page = m_wantedPages.takeLast();
    const uint offset = uint(page) * count;
    m_fetchingItems = true;
    m_fetchedPage = page;
    const quint64 shown = m_template;
    QPointer<CarScreen> self(this);
    m_client->call(QStringLiteral("GetItems"), {m_path, pagedList(m_raw), offset, count}, CarApps::CallTimeout, [self, shown, page, offset, count](const QDBusMessage &reply) {
        if (!self)
            return;
        self->m_fetchingItems = false;
        if (shown == self->m_template)
            self->m_fetchedPage = -1;
        if (shown == self->m_template && reply.type() != QDBusMessage::ErrorMessage) {
            const QVariantList raw = DBusTypes::plain(reply.arguments().value(0)).toList();
            for (int i = 0; i < int(count); ++i) {
                if (i < raw.size())
                    self->m_items.insert(int(offset) + i, raw.at(i));
                else
                    self->m_items.remove(int(offset) + i);
            }
            self->m_currentPages.insert(page);
            Q_EMIT self->itemsChanged(int(offset), int(count));
        }
        self->fetchItems();
    });
}

void CarScreen::activate(const QString &action, const QString &row, const QVariant &value)
{
    if (!m_client || !m_busyAction.isEmpty() || m_path.isEmpty())
        return;
    QVariantMap args;
    if (!row.isEmpty())
        args.insert(QStringLiteral("row"), row);
    if (value.isValid())
        args.insert(QStringLiteral("value"), value);
    m_busyAction = action;
    m_busyTimer.start();
    QPointer<CarScreen> self(this);
    m_client->call(QStringLiteral("Activate"), {m_path, action, args}, CarApps::CallTimeout, [self](const QDBusMessage &reply) {
        if (!self)
            return;
        self->m_busyAction.clear();
        self->m_busyTimer.stop();
        Q_EMIT self->stateChanged();
        if (reply.type() == QDBusMessage::ErrorMessage) {
            Q_EMIT self->result({{QStringLiteral("toast"), self->errorText(reply)}});
            return;
        }
        self->handleResult(reply.arguments().value(0));
    });
}

void CarScreen::move(const QString &action, const QString &row, const QString &before)
{
    if (!m_client || m_path.isEmpty()) {
        Q_EMIT moveDone();
        return;
    }
    // The next one may come before the answer: only after the last is the
    // application's order the one that is shown.
    ++m_moves;
    m_moved = 0;
    m_movedShown = false;
    QPointer<CarScreen> self(this);
    m_client->call(QStringLiteral("Activate"), {m_path, action, QVariantMap{{QStringLiteral("row"), row}, {QStringLiteral("before"), before}}}, CarApps::CallTimeout, [self](const QDBusMessage &reply) {
        if (!self)
            return;
        const bool failed = reply.type() == QDBusMessage::ErrorMessage;
        --self->m_moves;
        self->m_accepted |= !failed;
        const bool last = self->m_moves == 0;
        const bool accepted = self->m_accepted;
        if (last) {
            self->m_accepted = false;
            // Done with a template asked for from now on: one that is on its
            // way may still have the old order.
            if (accepted)
                self->m_moved = self->m_generation;
            else
                Q_EMIT self->moveDone();
        }
        if (!self)
            return;
        if (failed)
            Q_EMIT self->result({{QStringLiteral("toast"), self->errorText(reply)}});
        else
            self->handleResult(reply.arguments().value(0));
        if (self && last && accepted)
            self->refresh();
    });
}

/// The order is the application's once the template and the pages after it
/// are there.
void CarScreen::finishMoves()
{
    if (!m_movedShown || m_loadingMore || m_moves > 0)
        return;
    m_moved = 0;
    m_movedShown = false;
    Q_EMIT moveDone();
}

void CarScreen::handleResult(const QVariant &raw)
{
    const QVariantMap r = CarTemplate::result(raw, m_apps->options(m_client->info()));
    if (r.contains(QStringLiteral("invalidate")))
        m_apps->invalidateScreens(m_client, r.value(QStringLiteral("invalidate")).toStringList());
    Q_EMIT result(r);
}

void CarScreen::submitText(const QString &field, const QString &text)
{
    if (!m_client || m_path.isEmpty())
        return;
    QPointer<CarScreen> self(this);
    m_busyAction = field;
    m_busyTimer.start();
    m_client->call(QStringLiteral("SubmitText"), {m_path, field, text.left(2000)}, CarApps::CallTimeout, [self](const QDBusMessage &reply) {
        if (!self)
            return;
        self->m_busyAction.clear();
        self->m_busyTimer.stop();
        Q_EMIT self->stateChanged();
        if (reply.type() == QDBusMessage::ErrorMessage) {
            Q_EMIT self->result({{QStringLiteral("toast"), self->errorText(reply)}});
            return;
        }
        self->handleResult(reply.arguments().value(0));
    });
}

void CarScreen::typed(const QString &field, const QString &text)
{
    if (!m_client || m_path.isEmpty())
        return;
    // Nobody waits for it, and the next letter makes up for a failure.
    QPointer<CarScreen> self(this);
    m_client->call(QStringLiteral("SubmitText"), {m_path, field, text.left(2000)}, CarApps::CallTimeout, [self](const QDBusMessage &reply) {
        if (self && reply.type() != QDBusMessage::ErrorMessage)
            self->handleResult(reply.arguments().value(0));
    });
}

void CarScreen::invalidate()
{
    if (!m_shown || !m_client || !m_client->acceptsRefresh()) {
        m_dirty = true;
        return;
    }
    fetch();
}

// --- CarImages -------------------------------------------------------------

static QByteArray readFd(int fd)
{
    QByteArray data;
    struct stat st;
    if (fstat(fd, &st) != 0)
        return {};
    if (S_ISREG(st.st_mode)) {
        // memfd or file: from the start, whatever the offset.
        if (st.st_size <= 0 || st.st_size > MaxImageBytes)
            return {};
        data.resize(st.st_size);
        qint64 done = 0;
        while (done < st.st_size) {
            const ssize_t n = pread(fd, data.data() + done, size_t(st.st_size - done), done);
            if (n <= 0)
                return {};
            done += n;
        }
        return data;
    }
    // Pipe or socket: until its end, within a time limit.
    fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK);
    QElapsedTimer t;
    t.start();
    char buf[65536];
    while (t.elapsed() < ImageReadMs) {
        struct pollfd p {
            fd, POLLIN, 0
        };
        if (poll(&p, 1, int(ImageReadMs - t.elapsed())) <= 0)
            return {};
        const ssize_t n = ::read(fd, buf, sizeof buf);
        if (n == 0)
            return data;
        if (n < 0) {
            if (errno == EAGAIN || errno == EINTR)
                continue;
            return {};
        }
        if (data.size() + n > MaxImageBytes)
            return {};
        data.append(buf, n);
    }
    return {};
}

static QImage decode(const QByteArray &data, int sizePx)
{
    if (data.isEmpty())
        return {};
    QBuffer buffer;
    buffer.setData(data);
    buffer.open(QIODevice::ReadOnly);
    QImageReader reader(&buffer);
    reader.setAllocationLimit(72);
    const QSize size = reader.size();
    if (size.isValid()) {
        if (size.width() > 4096 || size.height() > 4096)
            return {};
        if (qMax(size.width(), size.height()) > sizePx || reader.format() == "svg")
            reader.setScaledSize(size.scaled(sizePx, sizePx, Qt::KeepAspectRatio));
    }
    QImage img = reader.read();
    if (!img.isNull() && qMax(img.width(), img.height()) > sizePx)
        img = img.scaled(sizePx, sizePx, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    return img;
}

CarImages::CarImages(CarApps *apps)
    : QObject(apps)
    , m_apps(apps)
{
}

void CarImages::fetch(const QString &source, const QSize &size, Done done)
{
    const QStringList parts = source.split(QLatin1Char('/'));
    int sizePx = qMax(size.width(), size.height());
    if (sizePx <= 0)
        sizePx = 256;
    sizePx = qBound(32, (sizePx + 31) / 32 * 32, 1024);
    if (parts.size() != 3 || !m_apps->active()) {
        done({});
        return;
    }
    const QString key = source + QLatin1Char('@') + QString::number(sizePx);
    const auto hit = m_cache.constFind(key);
    if (hit != m_cache.cend()) {
        m_order.removeOne(key);
        m_order << key;
        done(*hit);
        return;
    }
    auto &waiting = m_waiting[key];
    waiting << done;
    if (waiting.size() > 1)
        return;
    if (m_queue.size() >= 64) {
        finish(key, {});
        return;
    }
    Job job{key, parts.at(0), {}, {}, sizePx};
    const QString decoded = QUrl::fromPercentEncoding(parts.at(2).toUtf8());
    if (parts.at(1) == QLatin1String("file"))
        job.file = decoded;
    else
        job.id = decoded;
    m_queue << job;
    start();
}

void CarImages::start()
{
    while (m_running < 4 && !m_queue.isEmpty()) {
        const Job job = m_queue.takeFirst();
        ++m_running;
        QPointer<CarImages> self(this);
        auto decodeOff = [self, job](QByteArray data) {
            QThreadPool::globalInstance()->start([self, job, data] {
                const QImage img = decode(data, job.sizePx);
                QMetaObject::invokeMethod(QCoreApplication::instance(), [self, job, img] {
                    if (!self)
                        return;
                    --self->m_running;
                    self->finish(job.key, img);
                    self->start();
                });
            });
        };
        if (!job.file.isEmpty()) {
            QThreadPool::globalInstance()->start([self, job, decodeOff] {
                QFile f(job.file);
                QByteArray data;
                const QFileInfo fi(job.file);
                if (fi.isFile() && fi.size() <= MaxImageBytes && f.open(QIODevice::ReadOnly))
                    data = f.read(MaxImageBytes);
                decodeOff(data);
            });
            continue;
        }
        CarAppClient *client = m_apps->client(job.appId);
        if (!client) {
            --m_running;
            finish(job.key, {});
            continue;
        }
        client->call(QStringLiteral("GetImage"), {job.id, uint(job.sizePx)}, CarApps::CallTimeout, [decodeOff](const QDBusMessage &reply) {
            if (reply.type() == QDBusMessage::ErrorMessage || reply.arguments().size() < 2) {
                decodeOff({});
                return;
            }
            const QDBusUnixFileDescriptor fd = reply.arguments().at(1).value<QDBusUnixFileDescriptor>();
            if (!fd.isValid()) {
                decodeOff({});
                return;
            }
            // The descriptor stays open while the reading job holds its copy.
            QThreadPool::globalInstance()->start([fd, decodeOff] { decodeOff(readFd(fd.fileDescriptor())); });
        });
    }
}

void CarImages::finish(const QString &key, const QImage &image)
{
    if (!image.isNull()) {
        m_cache.insert(key, image);
        m_order.removeOne(key);
        m_order << key;
        m_bytes += image.sizeInBytes();
        while (m_bytes > ImageCacheBytes && !m_order.isEmpty())
            m_bytes -= m_cache.take(m_order.takeFirst()).sizeInBytes();
    }
    const auto waiting = m_waiting.take(key);
    for (const Done &d : waiting)
        d(image);
}

void CarImages::clear()
{
    m_cache.clear();
    m_order.clear();
    m_bytes = 0;
    m_queue.clear();
    const auto waiting = std::exchange(m_waiting, {});
    for (const auto &list : waiting)
        for (const Done &d : list)
            d({});
}

// --- CarApps ---------------------------------------------------------------

CarApps::CarApps(Host *host, SessionState *session, Settings *settings, QObject *parent)
    : QAbstractListModel(parent)
    , m_host(host)
    , m_session(session)
    , m_settings(settings)
    , m_images(new CarImages(this))
{
    connect(host, &Host::visibilityChanged, this, [this] {
        for (const auto &s : std::as_const(m_screens))
            if (s)
                s->checkAll();
        Q_EMIT visibilityChanged();
    });
    connect(host, &Host::activeChanged, this, [this] {
        setActive(m_host->active());
    });
    connect(session, &SessionState::changed, this, &CarApps::contextChanged);
    connect(session, &SessionState::changed, this, &CarApps::updateShown);
    if (settings)
        connect(settings, &Settings::changed, this, &CarApps::contextChanged);
    setActive(host->active());
}

CarApps::~CarApps() = default;

void CarApps::setActive(bool active)
{
    if (active == m_active)
        return;
    m_active = active;
    if (active) {
        load();
        return;
    }
    Q_EMIT reset();
    for (const auto &s : std::as_const(m_screens))
        if (s)
            s->deleteLater();
    m_screens.clear();
    beginResetModel();
    for (CarAppClient *c : std::as_const(m_clients)) {
        c->goodbye();
        c->deleteLater();
    }
    m_clients.clear();
    m_shown.clear();
    endResetModel();
    m_images->clear();
    setFrontApp({});
    Q_EMIT countChanged();
}

void CarApps::load()
{
    beginResetModel();
    for (const CarAppInfo &info : CarAppInfo::scan()) {
        auto *c = new CarAppClient(info, this);
        connect(c, &CarAppClient::stateChanged, this, [this, c] {
            emitStateChanged(c);
        });
        connect(c, &CarAppClient::invalidated, this, [this, c](const QStringList &paths) {
            invalidateScreens(c, paths);
        });
        connect(c, &CarAppClient::ownerChanged, this, [this, c](bool) {
            for (const auto &s : std::as_const(m_screens))
                if (s && s->client() == c)
                    s->invalidate();
        });
        m_clients << c;
        if (offered(c))
            m_shown << c;
    }
    endResetModel();
    Q_EMIT countChanged();
    qCInfo(lcCarApps) << m_clients.size() << "template applications," << m_shown.size() << "offered";
}

bool CarApps::offered(const CarAppClient *client) const
{
    return !(client->info().messaging() && m_session->doNotDisturb());
}

void CarApps::updateShown()
{
    QList<CarAppClient *> shown;
    for (CarAppClient *c : std::as_const(m_clients))
        if (offered(c))
            shown << c;
    if (shown == m_shown)
        return;
    // Screens of an application that is no longer offered close; the car
    // shows one application at a time, so the page starts afresh.
    bool closed = false;
    for (const auto &s : std::as_const(m_screens))
        closed = closed || (s && !shown.contains(s->client()));
    if (closed) {
        Q_EMIT reset();
        for (const auto &s : std::as_const(m_screens))
            if (s)
                s->deleteLater();
        m_screens.clear();
        setFrontApp({});
    }
    beginResetModel();
    for (CarAppClient *c : std::as_const(m_shown))
        if (!shown.contains(c))
            c->goodbye();
    m_shown = shown;
    endResetModel();
    Q_EMIT countChanged();
}

void CarApps::emitStateChanged(CarAppClient *client)
{
    const int row = int(m_shown.indexOf(client));
    if (row >= 0)
        Q_EMIT dataChanged(index(row), index(row), {StateRole});
}

int CarApps::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_shown.size());
}

QVariant CarApps::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_shown.size())
        return {};
    const CarAppClient *c = m_shown.at(index.row());
    switch (role) {
    case AppIdRole:
        return c->info().id;
    case NameRole:
        return c->info().name;
    case IconRole:
        return c->info().icon;
    case StateRole:
        return int(c->state());
    case CompatibleRole:
        return c->info().compatible;
    }
    return {};
}

QHash<int, QByteArray> CarApps::roleNames() const
{
    return {{AppIdRole, "appId"}, {NameRole, "name"}, {IconRole, "iconName"}, {StateRole, "state"}, {CompatibleRole, "compatible"}};
}

void CarApps::invalidateScreens(CarAppClient *client, const QStringList &paths)
{
    for (const auto &s : std::as_const(m_screens))
        if (s && s->client() == client && (paths.isEmpty() || paths.contains(s->path())))
            s->invalidate();
}

CarAppClient *CarApps::client(const QString &appId) const
{
    for (CarAppClient *c : m_shown)
        if (c->info().id == appId)
            return c;
    return nullptr;
}

bool CarApps::has(const QString &appId) const
{
    return client(appId) != nullptr;
}

QString CarApps::name(const QString &appId) const
{
    const CarAppClient *c = client(appId);
    return c ? c->info().name : QString();
}

bool CarApps::installed(const QString &appId) const
{
    for (const CarAppClient *c : m_clients)
        if (c->info().id == appId && c->info().compatible)
            return true;
    return false;
}

QList<CarAppInfo> CarApps::messaging() const
{
    QList<CarAppInfo> out;
    for (const CarAppClient *c : m_shown)
        if (c->info().messaging() && c->info().compatible)
            out << c->info();
    return out;
}

QList<CarAppInfo> CarApps::media() const
{
    QList<CarAppInfo> out;
    for (const CarAppClient *c : m_shown)
        if (c->info().media() && c->info().compatible)
            out << c->info();
    return out;
}

QList<CarAppInfo> CarApps::navigation() const
{
    QList<CarAppInfo> out;
    for (const CarAppClient *c : m_shown)
        if (c->info().navigation() && c->info().compatible)
            out << c->info();
    return out;
}

void CarApps::release(const QString &appId)
{
    CarAppClient *c = client(appId);
    if (!c)
        return;
    for (const auto &s : std::as_const(m_screens))
        if (s && s->client() == c)
            return;
    c->goodbye();
}

void CarApps::setFrontApp(const QString &appId)
{
    if (appId == m_frontApp)
        return;
    m_frontApp = appId;
    Q_EMIT frontAppChanged();
}

void CarApps::setDisplay(int width, int height, qreal density, bool wide)
{
    if (width == m_width && height == m_height && density == m_density && wide == m_wide)
        return;
    m_width = width;
    m_height = height;
    m_density = density;
    m_wide = wide;
    Q_EMIT contextChanged();
}

QVariantMap CarApps::context() const
{
    const int restrictions = m_session->drivingStatus();
    bool night = m_session->nightMode();
    if (m_settings && m_settings->theme() != Settings::ThemeAuto)
        night = m_settings->theme() == Settings::ThemeNight;
    return {{QStringLiteral("night"), night},
            // Without vehicle data, any restriction of the car means moving.
            {QStringLiteral("moving"), restrictions != 0},
            {QStringLiteral("restrictions"), uint(restrictions)},
            {QStringLiteral("locale"), QLocale().bcp47Name()},
            {QStringLiteral("limits"), m_limits.map()},
            {QStringLiteral("width_class"), m_wide ? QStringLiteral("wide") : QStringLiteral("narrow")},
            {QStringLiteral("driver_side"), QStringLiteral("left")}};
}

QVariantMap CarApps::contextFor(const QString &appId) const
{
    QVariantMap c = context();
    if (const QString account = m_settings ? m_settings->account(appId) : QString(); !account.isEmpty())
        c.insert(QStringLiteral("account"), account);
    return c;
}

void CarApps::setAccount(const QString &appId, const QString &account)
{
    if (m_settings)
        m_settings->setAccount(appId, account);
}

QVariantMap CarApps::helloArgs() const
{
    return {{QStringLiteral("api"), CarTemplate::ApiMinor},
            {QStringLiteral("host_version"), QCoreApplication::applicationVersion()},
            {QStringLiteral("locale"), QLocale().bcp47Name()},
            {QStringLiteral("templates"), CarTemplate::supportedTypes()},
            {QStringLiteral("features"), QStringList{QStringLiteral("paging"), QStringLiteral("keyboard"), QStringLiteral("completions"), QStringLiteral("trip")}},
            {QStringLiteral("limits"), m_limits.map()},
            {QStringLiteral("display"),
             QVariantMap{{QStringLiteral("width_dp"), m_width}, {QStringLiteral("height_dp"), m_height}, {QStringLiteral("density"), m_density}, {QStringLiteral("wide"), m_wide}}}};
}

CarTemplate::Options CarApps::options(const CarAppInfo &info) const
{
    CarTemplate::Options o;
    o.visibility = m_host->appVisibility(info.id, info.notifyRc);
    o.imageBase = info.id + QLatin1Char('/');
    o.sim = [host = m_host](const QString &id) { return host->shownSim(id); };
    o.limits = m_limits;
    return o;
}

CarScreen *CarApps::open(const QString &appId, const QString &path)
{
    CarAppClient *c = client(appId);
    if (!c || !m_active)
        return nullptr;
    const QString p = path.isEmpty() ? QString() : CarTemplate::id(path, m_limits.id);
    if (!path.isEmpty() && p.isEmpty())
        return nullptr;
    auto *screen = new CarScreen(this, c, p);
    QQmlEngine::setObjectOwnership(screen, QQmlEngine::CppOwnership);
    m_screens << screen;
    return screen;
}

void CarApps::close(CarScreen *screen)
{
    if (!screen)
        return;
    if (screen->client() && !screen->path().isEmpty())
        screen->client()->screenClosed(screen->path());
    m_screens.removeAll(screen);
    screen->deleteLater();
}

void CarApps::resolveConversation(const QString &appId, const QString &conversationId)
{
    CarAppClient *c = client(appId);
    if (!c || !c->info().compatible || conversationId.isEmpty()) {
        Q_EMIT conversationFailed(appId, conversationId);
        return;
    }
    QPointer<CarApps> self(this);
    c->call(QStringLiteral("ResolveConversation"), {conversationId.left(m_limits.id)}, CallTimeout, [self, appId, conversationId](const QDBusMessage &reply) {
        if (!self)
            return;
        const QString path = reply.type() == QDBusMessage::ErrorMessage ? QString() : CarTemplate::id(reply.arguments().value(0), self->m_limits.id);
        if (path.isEmpty())
            Q_EMIT self->conversationFailed(appId, conversationId);
        else
            Q_EMIT self->conversationResolved(appId, path);
    });
}

void CarApps::requestOpen(const QString &appId, const QString &path, const QString &caller)
{
    CarAppClient *c = client(appId);
    const QString p = CarTemplate::id(path, m_limits.id);
    if (!m_active || !c || !c->info().compatible || p.isEmpty())
        return;
    const QString owner = QDBusConnection::sessionBus().interface()->serviceOwner(c->info().busName).value();
    if (!caller.isEmpty() && caller == owner && m_frontApp == appId)
        Q_EMIT openRequested(appId, p);
    else
        Q_EMIT openAsked(appId, p, c->info().name);
}
