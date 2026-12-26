// SPDX-License-Identifier: GPL-3.0-or-later
#include "carmap.h"
#include "car.h"
#include "carapps.h"
#include "settings.h"

#include <KLocalizedString>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QDBusUnixFileDescriptor>
#include <QDateTime>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocale>
#include <QLoggingCategory>
#include <QPointer>
#include <QSocketNotifier>

#include <cmath>
#include <fcntl.h>
#include <unistd.h>

Q_LOGGING_CATEGORY(lcCarMap, "linauto.carmap", QtInfoMsg)

static const QString CarService = QStringLiteral("org.linauto.Car");
static const QString CarPath = QStringLiteral("/org/linauto/Car");
static const QString CarInterface = QStringLiteral("org.linauto.Car1");
static const QString SessionService = QStringLiteral("org.linauto.Session");

/// Time for the first picture of the map after its connection.
static const int StartMs = 15000;
static const int LongestPauseMs = 30000;
/// A map that stayed this long worked.
static const int SteadyMs = 20000;

CarMap::CarMap(Car *car, CarApps *apps, Settings *settings, QObject *parent)
    : QObject(parent)
    , m_car(car)
    , m_apps(apps)
    , m_settings(settings)
    , m_session(new QDBusServiceWatcher(SessionService, QDBusConnection::sessionBus(), QDBusServiceWatcher::WatchForOwnerChange, this))
{
    m_retry.setSingleShot(true);
    connect(&m_retry, &QTimer::timeout, this, [this] {
        m_connecting = false;
        connectMap();
    });
    m_viewTimer.setSingleShot(true);
    m_viewTimer.setInterval(30);
    connect(&m_viewTimer, &QTimer::timeout, this, &CarMap::sendView);

    connect(apps, &CarApps::countChanged, this, &CarMap::chooseApp);
    connect(apps, &CarApps::contextChanged, &m_viewTimer, qOverload<>(&QTimer::start));
    connect(settings, &Settings::changed, this, &CarMap::chooseApp);
    connect(car, &Car::mapReadyChanged, this, [this] {
        if (m_car->mapReady()) {
            if (m_connecting) {
                m_connecting = false;
                m_ours = true;
                m_since.start();
                m_retry.stop();
            }
        } else if (m_ours) {
            m_ours = false;
            // Its program ended: a new one at once, with pauses if that
            // keeps happening.
            qCInfo(lcCarMap) << "the map is gone after" << m_since.elapsed() / 1000 << "s";
            if (m_since.elapsed() > SteadyMs)
                m_tries = 0;
            later(qMin(m_tries * 1000, LongestPauseMs));
        }
        Q_EMIT changed();
    });
    connect(m_session, &QDBusServiceWatcher::serviceOwnerChanged, this, [this](const QString &, const QString &, const QString &owner) {
        unfollow();
        if (!owner.isEmpty())
            follow();
    });
    chooseApp();
    // Answered only once this process has the name of the host.
    QTimer::singleShot(0, this, &CarMap::follow);
}

CarMap::~CarMap()
{
    unfollow();
}

bool CarMap::ready() const
{
    return m_car->mapReady() && !m_app.isEmpty();
}

void CarMap::chooseApp()
{
    QStringList ids;
    for (const CarAppInfo &info : m_apps->navigation())
        ids << info.id;
    QString app = m_settings->navigationApp();
    if (!ids.contains(app))
        app = ids.value(0);
    if (app == m_app)
        return;
    m_app = app;
    m_apps->setKeptApp(app);
    m_tries = 0;
    m_connecting = false;
    m_ours = false;
    m_retry.stop();
    Q_EMIT changed();
    connectMap();
}

void CarMap::place(const QRect &seen, const QRect &free, bool small, const QVariantList &covered)
{
    if (seen == m_seen && free == m_free && small == m_small && covered == m_covered)
        return;
    m_seen = seen;
    m_free = free;
    m_small = small;
    m_covered = covered;
    if (!m_retry.isActive())
        connectMap();
    show();
    // Whatever moves settles first.
    if (!m_viewTimer.isActive())
        m_viewTimer.start();
}

/// The compositor composes the map only where it can be seen.
void CarMap::show()
{
    const bool shown = !m_seen.isEmpty() && !m_app.isEmpty();
    if (shown == m_shown)
        return;
    m_shown = shown;
    auto msg = QDBusMessage::createMethodCall(CarService, CarPath, CarInterface, QStringLiteral("ShowMap"));
    msg << shown;
    QDBusConnection::sessionBus().send(msg);
}

/// Tries to get a map after a pause, unless one is there by then.
void CarMap::later(int ms)
{
    m_retry.start(ms);
}

void CarMap::connectMap()
{
    // Only once there is a place for it.
    if (m_app.isEmpty() || m_connecting || m_seen.isEmpty() || (m_ours && m_car->mapReady()))
        return;
    CarAppClient *client = m_apps->client(m_app);
    if (!client)
        return;
    m_connecting = true;
    // Again if no picture comes.
    ++m_tries;
    later(StartMs + qMin(m_tries * 2000, LongestPauseMs));
    QPointer<CarMap> self(this);
    client->ready([self, app = m_app](bool ok, const QString &error) {
        if (!self || self->m_app != app)
            return;
        if (!ok) {
            qCWarning(lcCarMap) << app << "did not start:" << error;
            self->later(qMin(self->m_tries * 2000, LongestPauseMs));
            return;
        }
        auto msg = QDBusMessage::createMethodCall(CarService, CarPath, CarInterface, QStringLiteral("MapConnection"));
        auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg), self);
        connect(w, &QDBusPendingCallWatcher::finished, self, [self, app](QDBusPendingCallWatcher *call) {
            call->deleteLater();
            const QDBusPendingReply<QDBusUnixFileDescriptor> reply = *call;
            CarAppClient *client = self->m_apps->client(app);
            if (reply.isError() || !client || self->m_app != app) {
                qCWarning(lcCarMap) << "no connection for the map:" << reply.error().message();
                self->later(qMin(self->m_tries * 2000, LongestPauseMs));
                return;
            }
            self->m_sentView = self->view();
            client->call(QStringLiteral("MapSurface"), {QVariant::fromValue(reply.value()), self->m_sentView}, CarApps::CallTimeout, [self, app](const QDBusMessage &reply) {
                if (self && reply.type() == QDBusMessage::ErrorMessage) {
                    qCWarning(lcCarMap) << app << "draws no map:" << reply.errorName();
                    self->later(qMin(self->m_tries * 2000, LongestPauseMs));
                }
            });
        });
    });
}

QVariantMap CarMap::view() const
{
    const auto edges = [](const QRect &r) { return QVariantList{r.x(), r.y(), r.width(), r.height()}; };
    return {{QStringLiteral("shown"), !m_seen.isEmpty()},
            {QStringLiteral("seen"), edges(m_seen)},
            {QStringLiteral("free"), edges(m_free)},
            {QStringLiteral("covered"), m_covered},
            {QStringLiteral("small"), m_small},
            {QStringLiteral("night"), m_apps->context().value(QStringLiteral("night"))}};
}

void CarMap::sendView()
{
    if (m_sentView.isEmpty() || m_app.isEmpty())
        return;
    const QVariantMap v = view();
    if (v == m_sentView)
        return;
    m_sentView = v;
    if (CarAppClient *client = m_apps->client(m_app); client && client->state() == CarAppClient::Ready)
        client->call(QStringLiteral("MapView"), {v}, CarApps::CallTimeout, [](const QDBusMessage &) {});
}

void CarMap::zoom(int steps)
{
    if (CarAppClient *client = m_apps->client(m_app); client && client->state() == CarAppClient::Ready)
        client->call(QStringLiteral("MapZoom"), {steps}, CarApps::CallTimeout, [](const QDBusMessage &) {});
}

// --- what the guiding application says --------------------------------------

void CarMap::follow()
{
    auto msg = QDBusMessage::createMethodCall(SessionService, QStringLiteral("/org/linauto/Session"), QStringLiteral("org.linauto.Navigation1"),
                                              QStringLiteral("Follow"));
    msg.setAutoStartService(false);
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *call) {
        call->deleteLater();
        const QDBusPendingReply<QDBusUnixFileDescriptor> reply = *call;
        if (reply.isError()) {
            qCDebug(lcCarMap) << "no guidance:" << reply.error().name();
            return;
        }
        unfollow();
        m_socket = fcntl(reply.value().fileDescriptor(), F_DUPFD_CLOEXEC, 3);
        fcntl(m_socket, F_SETFL, fcntl(m_socket, F_GETFL) | O_NONBLOCK);
        m_notifier = new QSocketNotifier(m_socket, QSocketNotifier::Read, this);
        connect(m_notifier, &QSocketNotifier::activated, this, &CarMap::read);
    });
}

void CarMap::unfollow()
{
    delete std::exchange(m_notifier, nullptr);
    if (m_socket >= 0)
        ::close(std::exchange(m_socket, -1));
    m_buffer.clear();
    if (!m_guide.isEmpty()) {
        m_guide.clear();
        m_guidance.clear();
        Q_EMIT guidanceChanged();
    }
}

void CarMap::read()
{
    char buf[16384];
    ssize_t n;
    while ((n = ::read(m_socket, buf, sizeof buf)) > 0)
        m_buffer.append(buf, n);
    const bool ended = n == 0;
    // Only the last line counts.
    const qsizetype end = m_buffer.lastIndexOf('\n');
    if (end >= 0) {
        const qsizetype begin = m_buffer.lastIndexOf('\n', end - 1) + 1;
        const QJsonObject o = QJsonDocument::fromJson(m_buffer.mid(begin, end - begin)).object();
        m_buffer.remove(0, end + 1);
        m_guide = o.value(QLatin1String("app")).toString();
        m_guidance = o.value(QLatin1String("guidance")).toObject().toVariantMap();
        Q_EMIT guidanceChanged();
    }
    if (ended)
        unfollow();
}

QString CarMap::distanceText(double meters, bool imperial)
{
    const QLocale locale;
    if (!(meters >= 0))
        return {};
    if (imperial) {
        const double miles = meters / 1609.344;
        if (miles < 0.1)
            return i18nc("@info distance in feet", "%1 ft", locale.toString(qRound(meters / 0.3048 / 50) * 50));
        return i18nc("@info distance in miles", "%1 mi", locale.toString(miles, 'f', miles < 9.95 ? 1 : 0));
    }
    if (meters < 975)
        return i18nc("@info distance in metres", "%1 m", locale.toString(meters < 300 ? qRound(meters / 10) * 10 : qRound(meters / 50) * 50));
    return i18nc("@info distance in kilometres", "%1 km", locale.toString(meters / 1000, 'f', meters < 9950 ? 1 : 0));
}

QString CarMap::durationText(double seconds)
{
    if (!(seconds >= 0))
        return {};
    const int minutes = qMax(1, qRound(seconds / 60));
    if (minutes < 60)
        return i18nc("@info duration in minutes", "%1 min", minutes);
    return i18nc("@info duration in hours and minutes", "%1:%2 h", minutes / 60, QStringLiteral("%1").arg(minutes % 60, 2, 10, QLatin1Char('0')));
}

QString CarMap::arrivalText(double seconds)
{
    if (!(seconds >= 0))
        return {};
    return QLocale().toString(QDateTime::currentDateTime().addSecs(qint64(seconds)).time(), QLocale::ShortFormat);
}
