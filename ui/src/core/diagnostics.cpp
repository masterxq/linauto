// SPDX-License-Identifier: GPL-3.0-or-later
#include "diagnostics.h"
#include "dbustypes.h"
#include "session.h"

#include <KLocalizedString>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QLocale>
#include <QSize>

#define K(s) QStringLiteral(s)

namespace
{

QVariantMap step(const QString &name, const QString &value, const QStringList &details, bool slow = false)
{
    QStringList known = details;
    known.removeAll(QString());
    return {{K("name"), name}, {K("value"), value}, {K("detail"), known.join(QStringLiteral(", "))}, {K("slow"), slow}};
}

QVariantList line(const QString &label, const QString &value, bool bad = false)
{
    return {label, value, bad};
}

QVariantMap group(const QString &name, const QString &icon, const QList<QVariantList> &lines)
{
    QVariantList l;
    for (const QVariantList &entry : lines)
        l << QVariant(entry);
    return {{K("name"), name}, {K("icon"), icon}, {K("lines"), l}};
}

/// (uu) of a D-Bus answer.
QSize pair(const QVariant &v)
{
    const QVariantList l = DBusTypes::plain(v).toList();
    return l.size() == 2 ? QSize(l.first().toInt(), l.last().toInt()) : QSize();
}

QString number(qint64 n)
{
    return QLocale().toString(n);
}

QString milliseconds(double ms)
{
    return ms > 0 ? i18nc("@info time for one step of a picture", "%1 ms", QLocale().toString(ms, 'f', 1)) : QString();
}

QString size(const QSize &s)
{
    return QStringLiteral("%1×%2").arg(s.width()).arg(s.height());
}

QString sound(const QSize &format)
{
    if (format.width() <= 0)
        return i18nc("@info a kind of sound the car does not take", "not offered");
    const QString rate = QLocale().toString(format.width() / 1000.0, 'g', 4);
    return format.height() > 1 ? i18nc("@info sound format, %1 sample rate", "%1 kHz stereo", rate) : i18nc("@info sound format, %1 sample rate", "%1 kHz mono", rate);
}

}

Diagnostics::Diagnostics(SessionState *session, QObject *parent)
    : QObject(parent)
    , m_session(session)
{
    // Not every second: after a change of the picture the compositor sends
    // at the full rate for a second, the page would keep it at that.
    m_timer.setInterval(3000);
    connect(&m_timer, &QTimer::timeout, this, &Diagnostics::ask);
}

void Diagnostics::setActive(bool active)
{
    if (active == m_timer.isActive())
        return;
    if (active) {
        m_sent = m_pictures = -1;
        m_timer.start();
        ask();
    } else {
        m_timer.stop();
    }
    Q_EMIT activeChanged();
}

void Diagnostics::ask()
{
    if (m_open > 0)
        return;
    const auto fetch = [this](const QString &service, const QString &path, const QString &interface, QVariantMap *to) {
        ++m_open;
        const auto msg = QDBusMessage::createMethodCall(service, path, interface, QStringLiteral("Diagnostics"));
        auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, 3000), this);
        connect(w, &QDBusPendingCallWatcher::finished, this, [this, to](QDBusPendingCallWatcher *call) {
            call->deleteLater();
            const QDBusPendingReply<QVariantMap> reply = *call;
            *to = reply.isValid() ? reply.value() : QVariantMap();
            if (--m_open == 0)
                answered();
        });
    };
    fetch(QStringLiteral("org.linauto.Car"), QStringLiteral("/org/linauto/Car"), QStringLiteral("org.linauto.Car1"), &m_picture);
    fetch(QStringLiteral("org.linauto.Session"), QStringLiteral("/org/linauto/Session"), QStringLiteral("org.linauto.Session1"), &m_connection);
}

void Diagnostics::answered()
{
    if (!active())
        return;
    const qint64 elapsed = m_since.isValid() ? m_since.elapsed() : 0;
    m_since.start();
    apply(m_picture, m_connection, elapsed);
}

void Diagnostics::apply(const QVariantMap &p, const QVariantMap &c, qint64 elapsed)
{
    const QString hardware = i18nc("@info a step done by a hardware block", "Hardware");
    const QString software = i18nc("@info a step done by the processor", "Software");
    const QString unknown = QStringLiteral("–");
    const QSize picture = pair(c.value(K("Picture")));
    const QSize visible = pair(c.value(K("Visible")));

    // Rates since the last answer; the counters start again with every car.
    const qint64 sent = c.value(K("SentBytes")).toLongLong();
    const qint64 pictures = c.value(K("Pictures")).toLongLong();
    const bool rates = elapsed > 0 && m_sent >= 0 && sent >= m_sent && pictures >= m_pictures;
    const double megabits = rates ? (sent - m_sent) * 8.0 / 1000.0 / elapsed : 0;
    const double perSecond = rates ? (pictures - m_pictures) * 1000.0 / elapsed : 0;
    m_sent = c.isEmpty() ? -1 : sent;
    m_pictures = c.isEmpty() ? -1 : pictures;

    m_steps.clear();
    if (!p.isEmpty()) {
        const bool gpu = p.value(K("Gpu")).toBool();
        const bool direct = p.value(K("DirectNow")).toBool();
        m_steps << step(i18nc("@title step of the picture", "User interface"), QStringLiteral("linauto"), {visible.isEmpty() ? QString() : size(visible)});
        m_steps << step(i18nc("@title step of the picture: the windows are put together", "Composition"),
                        direct ? i18nc("@info the picture is passed on without composition", "direct") : gpu ? QStringLiteral("GPU") : software,
                        {direct ? i18nc("@info", "without copying") : QString(), milliseconds(p.value(K("RenderMs")).toDouble())}, !gpu);
        if (p.contains(K("Conversion"))) {
            const QString by = p.value(K("Conversion")).toString();
            m_steps << step(i18nc("@title step of the picture", "Colour conversion"), by == QLatin1String("device") ? hardware : by == QLatin1String("gpu") ? QStringLiteral("GPU") : software,
                            {milliseconds(p.value(K("ConvertMs")).toDouble())}, by == QLatin1String("cpu"));
            const bool encoder = p.value(K("HardwareEncoder")).toBool();
            m_steps << step(i18nc("@title step of the picture", "Encoder"), QStringLiteral("H.264"), {encoder ? hardware : software, milliseconds(p.value(K("EncodeMs")).toDouble())}, !encoder);
        }
    }
    if (!c.isEmpty()) {
        const QString way = c.value(K("Transport")).toString();
        const int inFlight = c.value(K("InFlight")).toInt();
        m_steps << step(i18nc("@title step of the picture", "Transfer"), way == QLatin1String("usb") ? QStringLiteral("USB") : way == QLatin1String("wifi") ? i18nc("@info", "Wi-Fi") : i18nc("@info", "Network"),
                        {rates ? i18nc("@info data rate", "%1 Mbit/s", QLocale().toString(megabits, 'f', 1)) : QString(), i18ncp("@info", "%1 picture under way", "%1 pictures under way", inFlight)});
        if (!picture.isEmpty())
            m_steps << step(i18nc("@title", "Car"), size(picture),
                            {visible == picture ? QString() : i18nc("@info the part of the picture the car shows", "visible %1", size(visible)), i18nc("@info", "up to %1 pictures/s", c.value(K("PictureRate")).toInt())});
    }

    m_groups.clear();
    const auto count = [&p, &unknown](const QString &key) { return p.contains(key) ? number(p.value(key).toLongLong()) : unknown; };
    const auto bad = [&p](const QString &key) { return p.value(key).toLongLong() > 0; };
    m_groups << group(i18nc("@title", "Picture"), K("view-statistics"),
                      {line(i18nc("@label", "Pictures sent"), c.isEmpty() ? unknown : number(pictures)),
                       line(i18nc("@label", "Pictures/s now"), rates ? QLocale().toString(perSecond, 'f', 0) : unknown),
                       line(i18nc("@label pictures passed on without composition", "Direct"), count(K("Direct"))),
                       line(i18nc("@label", "Encoder busy"), count(K("Dropped"))),
                       line(i18nc("@label", "Errors"), count(K("Errors")), bad(K("Errors"))),
                       line(i18nc("@label how often the way of the picture was set up again", "Set up again"), count(K("Restarts")), bad(K("Restarts"))),
                       line(i18nc("@label how often a slower way had to be taken", "Steps down"), count(K("StepsDown")), bad(K("StepsDown")))});

    const qint64 seconds = c.value(K("Seconds")).toLongLong();
    const uint reconnects = c.value(K("Reconnects")).toUInt();
    const QString duration = i18nc("@info hours and minutes", "%1:%2 h", seconds / 3600, QStringLiteral("%1").arg(seconds / 60 % 60, 2, 10, QLatin1Char('0')));
    const QSize microphone = pair(c.value(K("Microphone")));
    m_groups << group(i18nc("@title", "Connection"), K("network-connect"),
                      {line(i18nc("@label", "Connected for"), c.isEmpty() ? unknown : duration),
                       line(i18nc("@label during this drive", "Connected again"), c.isEmpty() ? unknown : number(reconnects), reconnects > 0),
                       line(i18nc("@label", "Music"), sound(pair(c.value(K("Media"))))),
                       line(i18nc("@label", "Announcements"), sound(pair(c.value(K("Guidance"))))),
                       line(i18nc("@label", "Microphone"), microphone.width() <= 0 ? sound({}) : c.value(K("MicrophoneOpen")).toBool() ? i18nc("@info microphone", "on") : i18nc("@info microphone", "off")),
                       line(QStringLiteral("linauto"), c.value(K("Version"), unknown).toString())});

    const QVariantList sensors = DBusTypes::plain(c.value(K("Sensors"))).toList();
    const auto offered = [&sensors](int type) {
        return sensors.contains(QVariant(type)) ? i18nc("@info a value of the car", "reported") : i18nc("@info a value of the car", "not reported");
    };
    const QString source = c.value(K("NightSource")).toString();
    const QString night = m_session->nightMode() ? i18nc("@info", "Night") : i18nc("@info", "Day");
    const int restrictions = m_session->drivingStatus();
    // Sensor types of the protocol.
    enum { Location = 1, Speed = 3, Fuel = 6 };
    m_groups << group(i18nc("@title", "Car"), K("car"),
                      {line(i18nc("@label", "Day or night"), source == QLatin1String("car") ? i18nc("@info day or night, from the car", "%1 (car)", night)
                                                             : source == QLatin1String("sun") ? i18nc("@info day or night, from the height of the sun", "%1 (sun)", night) : night),
                       line(i18nc("@label", "Restrictions"), restrictions == 0 ? i18nc("@info no restrictions", "none") : QString::number(restrictions)),
                       line(i18nc("@label", "Speed"), offered(Speed)),
                       line(i18nc("@label", "Position"), offered(Location)),
                       line(i18nc("@label", "Charge or fuel"), offered(Fuel)),
                       line(i18nc("@label pixels per inch", "Density"), QStringLiteral("%1 dpi").arg(m_session->density()))});
    Q_EMIT changed();
}
