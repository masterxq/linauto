// SPDX-License-Identifier: GPL-3.0-or-later
// linauto-app-check: checks an application with org.linauto.CarApp1 as the
// car user interface would use it: Hello, every screen reachable from the
// root, pages, images; reports what the host would drop or cut, answer
// times and the Invalidated signals of a while.

#include "carapps.h"
#include "cartemplate.h"
#include "dbustypes.h"
#include "privacy.h"

#include <KConfigGroup>
#include <KDesktopFile>
#include <QBuffer>
#include <QCommandLineParser>
#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusUnixFileDescriptor>
#include <QElapsedTimer>
#include <QEventLoop>
#include <QFileInfo>
#include <QImageReader>
#include <QLocale>
#include <QMap>
#include <QRegularExpression>
#include <QSet>
#include <QStandardPaths>
#include <QTextStream>
#include <QTimer>

#include <sys/stat.h>
#include <unistd.h>

static QTextStream out(stdout);

static const QString Interface = QStringLiteral("org.linauto.CarApp1");
static const QString ObjectPath = QStringLiteral("/org/linauto/CarApp");

class Checker : public QObject
{
    Q_OBJECT

public:
    QString busName;
    int maxScreens = 60;
    int watchSeconds = 0;
    QString start;
    int problems = 0;
    int warnings = 0;
    int invalidated = 0;
    QList<qint64> times;

    QDBusMessage call(const QString &method, const QVariantList &args, int timeout, qint64 *ms = nullptr)
    {
        QDBusMessage msg = QDBusMessage::createMethodCall(busName, ObjectPath, Interface, method);
        msg.setArguments(args);
        QElapsedTimer t;
        t.start();
        QDBusMessage reply = QDBusConnection::sessionBus().call(msg, QDBus::Block, timeout);
        if (ms)
            *ms = t.elapsed();
        return reply;
    }

    /// Warnings of a screen, equal ones of different rows once with a count.
    void report(const QStringList &list)
    {
        static const QRegularExpression rowId(QStringLiteral("^row .*: "));
        QMap<QString, int> counts;
        QStringList order;
        for (QString w : list) {
            w.replace(rowId, QStringLiteral("row: "));
            if (!counts.contains(w))
                order << w;
            ++counts[w];
        }
        for (const QString &w : std::as_const(order))
            out << "  warning: " << w << (counts[w] > 1 ? QStringLiteral(" (%1 times)").arg(counts[w]) : QString()) << Qt::endl;
        warnings += int(list.size());
    }

    void problem(const QString &text)
    {
        ++problems;
        out << "  PROBLEM " << text << Qt::endl;
    }

    static QVariantMap context()
    {
        const CarTemplate::Limits limits;
        return {{QStringLiteral("night"), false},
                {QStringLiteral("moving"), false},
                {QStringLiteral("restrictions"), 0u},
                {QStringLiteral("locale"), QLocale().bcp47Name()},
                {QStringLiteral("limits"), limits.map()},
                {QStringLiteral("width_class"), QStringLiteral("wide")},
                {QStringLiteral("driver_side"), QStringLiteral("left")}};
    }

    void collect(const QVariant &rowsValue, QStringList &paths, QStringList &images, int &privateRows)
    {
        for (const QVariant &v : DBusTypes::plain(rowsValue).toList()) {
            const QVariantMap r = DBusTypes::plain(v).toMap();
            for (const char *key : {"push", "preview"}) {
                const QString p = CarTemplate::id(r.value(QString::fromLatin1(key)), 512);
                if (!p.isEmpty())
                    paths << p;
            }
            const QVariantMap img = DBusTypes::plain(r.value(QStringLiteral("image"))).toMap();
            if (img.contains(QStringLiteral("id")))
                images << img.value(QStringLiteral("id")).toString();
            if (r.contains(QStringLiteral("privacy")))
                ++privateRows;
        }
    }

    void checkImage(const QString &id)
    {
        qint64 ms = 0;
        const QDBusMessage reply = call(QStringLiteral("GetImage"), {id, 192u}, 5000, &ms);
        if (reply.type() == QDBusMessage::ErrorMessage) {
            problem(QStringLiteral("image %1: %2 %3").arg(id, reply.errorName(), reply.errorMessage()));
            return;
        }
        const QDBusUnixFileDescriptor fd = reply.arguments().value(1).value<QDBusUnixFileDescriptor>();
        struct stat st;
        if (!fd.isValid() || fstat(fd.fileDescriptor(), &st) != 0) {
            problem(QStringLiteral("image %1: no file descriptor").arg(id));
            return;
        }
        QByteArray data;
        if (S_ISREG(st.st_mode)) {
            data.resize(qMin<qint64>(st.st_size, 8 * 1024 * 1024 + 1));
            if (pread(fd.fileDescriptor(), data.data(), size_t(data.size()), 0) != data.size())
                data.clear();
        } else {
            out << "  note: image " << id << " comes from a pipe; a memfd is cheaper" << Qt::endl;
        }
        if (data.size() > 8 * 1024 * 1024) {
            problem(QStringLiteral("image %1: more than 8 MiB").arg(id));
            return;
        }
        QBuffer b(&data);
        b.open(QIODevice::ReadOnly);
        QImageReader reader(&b);
        const QSize size = reader.size();
        out << "  image " << id << ": " << reply.arguments().value(0).toString() << " " << size.width() << "x" << size.height() << ", " << data.size()
            << " bytes, " << ms << " ms" << Qt::endl;
        if (S_ISREG(st.st_mode) && (!size.isValid() || reader.read().isNull()))
            problem(QStringLiteral("image %1: not decodable").arg(id));
        else if (size.isValid() && qMax(size.width(), size.height()) > 2 * 192)
            out << "  note: image " << id << " is much larger than asked for (192 px)" << Qt::endl;
    }

    /// Every account a list offers must be answered with its own list.
    void checkAccounts(const QString &path, const QVariantMap &screen)
    {
        const QVariantMap accounts = DBusTypes::plain(screen.value(QStringLiteral("accounts"))).toMap();
        const QVariantList entries = DBusTypes::plain(accounts.value(QStringLiteral("entries"))).toList();
        if (entries.isEmpty())
            return;
        QSet<QString> ids;
        bool address = false;
        for (const QVariant &v : entries) {
            const QVariantMap entry = DBusTypes::plain(v).toMap();
            const QString id = entry.value(QStringLiteral("id")).toString();
            address |= entry.value(QStringLiteral("title")).toString().contains(QLatin1Char('@'));
            if (ids.contains(id))
                problem(QStringLiteral("%1: two accounts with the id \"%2\"").arg(path, id));
            ids.insert(id);
            QVariantMap ctx = context();
            ctx.insert(QStringLiteral("account"), id);
            const QDBusMessage reply = call(QStringLiteral("GetScreen"), {path, ctx}, 5000);
            if (reply.type() == QDBusMessage::ErrorMessage) {
                problem(QStringLiteral("%1, account \"%2\": %3 %4").arg(path, id, reply.errorName(), reply.errorMessage()));
                continue;
            }
            const QVariantMap answer = DBusTypes::plain(reply.arguments().value(0)).toMap();
            const QString current = DBusTypes::plain(answer.value(QStringLiteral("accounts"))).toMap().value(QStringLiteral("current")).toString();
            if (current != id)
                problem(QStringLiteral("%1: asked for the account \"%2\", got \"%3\"").arg(path, id, current));
        }
        if (!ids.contains(accounts.value(QStringLiteral("current")).toString()))
            problem(QStringLiteral("%1: the current account is not among the entries").arg(path));
        out << "  " << entries.size() << " accounts to choose from" << Qt::endl;
        if (address)
            out << "  note: an account is named by its address; others see the display too" << Qt::endl;
    }

    /// The index of a long list: ascending, inside the list.
    void checkIndex(const QString &path, const QVariantMap &paged)
    {
        const QVariantList index = DBusTypes::plain(paged.value(QStringLiteral("index"))).toList();
        if (index.isEmpty())
            return;
        const uint count = paged.value(QStringLiteral("count")).toUInt();
        qint64 last = -1;
        for (const QVariant &v : index) {
            const QVariantMap entry = DBusTypes::plain(v).toMap();
            const qint64 offset = entry.value(QStringLiteral("offset")).toUInt();
            if (offset <= last || (count && offset >= count))
                problem(QStringLiteral("%1: index entry \"%2\" at %3 is out of order or behind the end").arg(path, entry.value(QStringLiteral("title")).toString()).arg(offset));
            last = offset;
        }
        out << "  index with " << index.size() << " entries" << Qt::endl;
    }

    void run()
    {
        auto bus = QDBusConnection::sessionBus();
        if (!bus.registerService(QStringLiteral("org.linauto.Host")))
            out << "note: org.linauto.Host is taken (linauto-ui runs?); the application may deny calls unless it runs with LINAUTO_CAR_ANY_CALLER=1"
                << Qt::endl;
        bus.connect(busName, ObjectPath, Interface, QStringLiteral("Invalidated"), this, SLOT(onInvalidated(QStringList)));

        CarTemplate::Limits limits;
        const QVariantMap hello{{QStringLiteral("api"), CarTemplate::ApiMinor},
                                {QStringLiteral("host_version"), QStringLiteral("app-check")},
                                {QStringLiteral("locale"), QLocale().bcp47Name()},
                                {QStringLiteral("templates"), CarTemplate::supportedTypes()},
                                {QStringLiteral("features"), QStringList{QStringLiteral("paging"), QStringLiteral("keyboard"), QStringLiteral("completions"), QStringLiteral("trip")}},
                                {QStringLiteral("limits"), limits.map()},
                                {QStringLiteral("display"),
                                 QVariantMap{{QStringLiteral("width_dp"), 1280}, {QStringLiteral("height_dp"), 480}, {QStringLiteral("density"), 240}, {QStringLiteral("wide"), true}}}};
        qint64 ms = 0;
        const QDBusMessage h = call(QStringLiteral("Hello"), {hello}, 10000, &ms);
        if (h.type() == QDBusMessage::ErrorMessage) {
            problem(QStringLiteral("Hello: %1 %2").arg(h.errorName(), h.errorMessage()));
            return;
        }
        const QVariantMap app = DBusTypes::plain(h.arguments().value(0)).toMap();
        out << "Hello: " << ms << " ms (with activation), api " << app.value(QStringLiteral("api")).toUInt() << ", root "
            << app.value(QStringLiteral("root"), QStringLiteral("/")).toString() << ", features "
            << app.value(QStringLiteral("features")).toStringList().join(QLatin1Char(',')) << Qt::endl;
        if (app.value(QStringLiteral("api")).toUInt() > CarTemplate::ApiMinor)
            out << "note: the application implements a newer minor version than this tool" << Qt::endl;

        QStringList queue{start.isEmpty() ? app.value(QStringLiteral("root"), QStringLiteral("/")).toString() : start};
        QSet<QString> seen;
        QSet<QString> imagesSeen;
        CarTemplate::Options options;
        while (!queue.isEmpty() && seen.size() < maxScreens) {
            const QString path = queue.takeFirst();
            if (seen.contains(path))
                continue;
            seen.insert(path);
            const QDBusMessage reply = call(QStringLiteral("GetScreen"), {path, context()}, 5000, &ms);
            times << ms;
            if (reply.type() == QDBusMessage::ErrorMessage) {
                problem(QStringLiteral("%1: %2 %3 (%4 ms)").arg(path, reply.errorName(), reply.errorMessage()).arg(ms));
                continue;
            }
            const QVariant raw = DBusTypes::plain(reply.arguments().value(0));
            QStringList w;
            const QVariantMap t = CarTemplate::screen(raw, options, &w);
            const QVariantMap m = raw.toMap();
            out << path << ": " << m.value(QStringLiteral("type")).toString() << ", " << ms << " ms" << (ms > 1000 ? " (the host shows a loading indicator)" : "")
                << Qt::endl;
            if (ms > 200)
                out << "  note: answers should come within 200 ms" << Qt::endl;
            report(w);

            QStringList paths, images;
            int privateRows = 0;
            collect(m.value(QStringLiteral("rows")), paths, images, privateRows);
            for (const QVariant &s : DBusTypes::plain(m.value(QStringLiteral("sections"))).toList())
                collect(DBusTypes::plain(s).toMap().value(QStringLiteral("rows")), paths, images, privateRows);
            for (const QVariant &tab : DBusTypes::plain(m.value(QStringLiteral("tabs"))).toList())
                paths << DBusTypes::plain(tab).toMap().value(QStringLiteral("path")).toString();
            if (const QVariantMap trip = DBusTypes::plain(m.value(QStringLiteral("trip"))).toMap(); !trip.isEmpty()) {
                paths << trip.value(QStringLiteral("path")).toString();
                for (const QVariant &s : DBusTypes::plain(trip.value(QStringLiteral("shortcuts"))).toList())
                    paths << DBusTypes::plain(s).toMap().value(QStringLiteral("path")).toString();
            }
            const QString type = m.value(QStringLiteral("type")).toString();
            if (privateRows)
                out << "  " << privateRows << " private rows (filtered by the visibility setting)" << Qt::endl;
            const QVariantMap img = DBusTypes::plain(m.value(QStringLiteral("image"))).toMap();
            if (img.contains(QStringLiteral("id")))
                images << img.value(QStringLiteral("id")).toString();
            for (const QString &id : std::as_const(images)) {
                if (imagesSeen.size() >= 20 || imagesSeen.contains(id))
                    continue;
                imagesSeen.insert(id);
                checkImage(id);
            }
            const QVariantMap paged = DBusTypes::plain(m.value(QStringLiteral("paged"))).toMap();
            if (!paged.isEmpty()) {
                const QDBusMessage items = call(QStringLiteral("GetItems"), {path, paged.value(QStringLiteral("list")).toString(), 0u, uint(limits.rowsPerPage)}, 5000, &ms);
                if (items.type() == QDBusMessage::ErrorMessage) {
                    problem(QStringLiteral("%1: GetItems: %2 %3").arg(path, items.errorName(), items.errorMessage()));
                } else {
                    QStringList iw;
                    int hidden = 0;
                    const QVariantList rows = CarTemplate::rows(items.arguments().value(0), options, &hidden, &iw);
                    out << "  GetItems: " << rows.size() << " rows, " << ms << " ms" << Qt::endl;
                    report(iw);
                }
                checkIndex(path, paged);
            }
            checkAccounts(path, m);
            for (const QString &p : std::as_const(paths))
                if (!seen.contains(p) && !queue.contains(p))
                    queue << p;
        }
        if (!queue.isEmpty())
            out << "note: stopped after " << maxScreens << " screens (--max)" << Qt::endl;
        if (watchSeconds > 0) {
            out << "watching Invalidated for " << watchSeconds << " s" << Qt::endl;
            QEventLoop loop;
            QTimer::singleShot(watchSeconds * 1000, &loop, &QEventLoop::quit);
            loop.exec();
            out << "Invalidated: " << invalidated << " (" << double(invalidated) / watchSeconds << " a second; the host ignores more than 50 a second)"
                << Qt::endl;
        }
        QDBusMessage bye = QDBusMessage::createMethodCall(busName, ObjectPath, Interface, QStringLiteral("Goodbye"));
        bye.setAutoStartService(false);
        bus.send(bye);
        qint64 sum = 0, max = 0;
        for (qint64 t : std::as_const(times)) {
            sum += t;
            max = qMax(max, t);
        }
        out << seen.size() << " screens, GetScreen mean " << (times.isEmpty() ? 0 : sum / times.size()) << " ms, max " << max << " ms; " << warnings
            << " warnings, " << problems << " problems" << Qt::endl;
    }

public Q_SLOTS:
    void onInvalidated(const QStringList &)
    {
        ++invalidated;
    }
};

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("linauto-app-check"));
    QCommandLineParser parser;
    parser.setApplicationDescription(QStringLiteral("Checks an application with org.linauto.CarApp1 as the car user interface uses it."));
    parser.addHelpOption();
    parser.addPositionalArgument(QStringLiteral("app"), QStringLiteral("Desktop entry id or bus name of the application"));
    QCommandLineOption pathOpt(QStringLiteral("path"), QStringLiteral("Start at this screen instead of the root"), QStringLiteral("path"));
    QCommandLineOption maxOpt(QStringLiteral("max"), QStringLiteral("Most screens to visit (default 60)"), QStringLiteral("n"), QStringLiteral("60"));
    QCommandLineOption watchOpt(QStringLiteral("watch"), QStringLiteral("Count Invalidated signals for this many seconds"), QStringLiteral("s"), QStringLiteral("0"));
    parser.addOptions({pathOpt, maxOpt, watchOpt});
    parser.process(app);
    if (parser.positionalArguments().size() != 1)
        parser.showHelp(2);

    Checker c;
    const QString arg = parser.positionalArguments().first();
    const QString desktop = QStandardPaths::locate(QStandardPaths::ApplicationsLocation, arg.endsWith(QLatin1String(".desktop")) ? arg : arg + QStringLiteral(".desktop"));
    if (!desktop.isEmpty()) {
        CarAppInfo info;
        if (!CarAppInfo::read(desktop, info)) {
            out << desktop << ": no X-Linauto-Car=template with a valid X-Linauto-BusName" << Qt::endl;
            return 1;
        }
        if (!info.compatible) {
            out << desktop << ": X-Linauto-Api names another major version than " << CarTemplate::ApiMajor << Qt::endl;
            return 1;
        }
        out << info.name << " (" << desktop << "), bus name " << info.busName << Qt::endl;
        const KDesktopFile file(desktop);
        const KConfigGroup entry = file.desktopGroup();
        for (const QString &name : entry.readXdgListEntry("X-Linauto-Categories"))
            if (!CarAppInfo::knownCategories().contains(name))
                out << "unknown category " << name << " in X-Linauto-Categories (ignored)" << Qt::endl;
        out << "categories: " << (info.categories.isEmpty() ? QStringLiteral("none") : info.categories.join(QLatin1String(", ")))
            << (info.messaging() ? QStringLiteral(" (not offered while \"do not disturb\" is on)") : QString()) << Qt::endl;
        out << "icon in the car: " << info.icon << (entry.hasKey("X-Linauto-Icon") ? QStringLiteral(" (X-Linauto-Icon)") : QStringLiteral(" (Icon)")) << Qt::endl;
        c.busName = info.busName;
    } else {
        out << "no desktop entry " << arg << "; using it as the bus name" << Qt::endl;
        c.busName = arg;
    }
    c.start = parser.value(pathOpt);
    c.maxScreens = parser.value(maxOpt).toInt();
    c.watchSeconds = parser.value(watchOpt).toInt();
    c.run();
    return c.problems ? 1 : 0;
}

#include "appcheck.moc"
