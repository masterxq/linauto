// SPDX-License-Identifier: GPL-3.0-or-later
// The card of the trip on the map: it opens and closes, makes room for the
// turn, shows the screens of the application below its shortcuts, and the
// stops of the way change places by their handles, with a finger and with
// the knob. The application is made up here, with the templates of
// liblinauto-car and the checks of the host between.
// MAPTEST_SHOTS=<directory>: pictures of every state.
#include "cartemplate.h"
#include "knob.h"
#include "templaterows.h"

#include <linauto-car/linauto-car.h>

#include <KLocalizedQmlContext>
#include <KLocalizedString>

#include <QIcon>
#include <QQmlComponent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickView>
#include <QRandomGenerator>
#include <QRegularExpression>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>

using namespace Linauto;
using namespace Qt::StringLiterals;

namespace
{

struct Stop {
    QString id;
    QString name;
    QString icon;
};

class Apps;

/// As much of CarScreen as the pages use.
class Screen : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QString path MEMBER path CONSTANT)
    Q_PROPERTY(QString appId MEMBER appId CONSTANT)
    Q_PROPERTY(QString appName MEMBER appId CONSTANT)
    Q_PROPERTY(QVariantMap content READ head NOTIFY contentChanged)
    Q_PROPERTY(QVariantList sections READ sections NOTIFY contentChanged)
    Q_PROPERTY(bool previews MEMBER previews NOTIFY contentChanged)
    Q_PROPERTY(QString type READ type NOTIFY contentChanged)
    Q_PROPERTY(QString busyAction MEMBER none CONSTANT)
    Q_PROPERTY(QString error MEMBER none CONSTANT)
    Q_PROPERTY(bool loading MEMBER no CONSTANT)
    Q_PROPERTY(bool slow MEMBER no CONSTANT)
    Q_PROPERTY(bool stale MEMBER no CONSTANT)
    Q_PROPERTY(bool shown MEMBER shown)

public:
    Apps *apps = nullptr;
    QString path;
    QString appId = u"nav"_s;
    QString none;
    bool no = false;
    bool shown = false;
    bool previews = false;
    QVariantMap content;

    QVariantMap head() const
    {
        QVariantMap c = content;
        c.remove(u"sections"_s);
        return c;
    }
    QVariantList sections() const { return content.value(u"sections"_s).toList(); }
    QString type() const { return content.value(u"type"_s).toString(); }
    void load();
    Q_INVOKABLE void activate(const QString &action, const QString &row = {}, const QVariant &value = {});
    Q_INVOKABLE void move(const QString &action, const QString &row, const QString &before);
    Q_INVOKABLE void loadMore() {}
    Q_INVOKABLE void refresh() {}

Q_SIGNALS:
    void contentChanged();
    void moveDone();
    void result(const QVariantMap &result);
    void itemsChanged(int first, int count);
};

/// The host's applications, and the navigation behind them.
class Apps : public QObject
{
    Q_OBJECT

public:
    QList<Stop> stops;
    QList<Screen *> open_;
    QStringList moves;
    QStringList notices;
    QStringList actions;
    int inputs = 0;
    bool failing = false;
    int moving = 0;
    bool withTrip = true;

    QVariantMap raw(const QString &path) const
    {
        if (path == u"/") {
            MapTemplate t;
            t.search(Action(u"search"_s, u"Search"_s).icon(u"search"_s)).stop(Action(u"stop"_s, u"End"_s).icon(u"window-close"_s));
            t.addButton(Action(u"up"_s, u"North"_s).icon(u"go-up"_s)).addButton(Action(u"mute"_s, u"Sound"_s).icon(u"audio-volume-high"_s));
            t.addButton(Action(u"all"_s, u"Whole way"_s).icon(u"zoom-fit-best"_s)).addButton(Action(u"set"_s, u"Settings"_s).icon(u"configure"_s));
            if (withTrip)
                t.trip(u"/way"_s, {{u"charge"_s, u"Charging"_s, u"battery-charging"_s, u"/near/charge"_s},
                                   {u"food"_s, u"Food"_s, u"food"_s, u"/near/food"_s},
                                   {u"parking"_s, u"Parking"_s, u"mark-location"_s, u"/near/parking"_s},
                                   {u"wc"_s, u"Toilet"_s, u"user"_s, u"/near/wc"_s},
                                   {u"search"_s, u"Search"_s, u"search"_s, u"/search"_s}});
            return t;
        }
        if (path == u"/way") {
            RouteTemplate t(u"Way"_s);
            t.move(u"move"_s);
            t.add(Row(u"here"_s, u"Your position"_s).text(u"16:10"_s).icon(u"compass"_s).role(u"start"_s));
            const auto gone = [&](qsizetype i) {
                if (!removed.isEmpty() && removedAt == i)
                    t.add(Row(u"gone"_s, {}).text(removed + u" removed"_s).icon(u"mark-location"_s).addAction(Action(u"undo"_s, u"Undo"_s)));
            };
            for (qsizetype i = 0; i < stops.size(); ++i) {
                gone(i);
                const bool end = i == stops.size() - 1;
                Row row(stops[i].id, stops[i].name);
                row.text(u"16:%1 · %2 km"_s.arg(20 + 5 * i).arg(13 * (i + 1))).icon(stops[i].icon).role(end ? u"end"_s : u"stop"_s).movable();
                if (stops.size() > 1)
                    row.addAction(Action(u"remove"_s, u"Remove"_s).icon(u"window-close"_s));
                t.add(row);
            }
            gone(stops.size());
            return t;
        }
        if (path.startsWith(u"/near/") || path == u"/search") {
            SearchTemplate t(u"Food"_s);
            t.hint(path == u"/search" ? u"Place or address"_s : u"Filter food"_s);
            if (path != u"/search")
                t.addAction(Action(u"detour"_s, u"15 min"_s));
            for (int i = 0; i < 12; ++i) {
                Row row(u"p%1"_s.arg(i), u"Restaurant %1"_s.arg(i));
                row.text(u"in %1 min · open · Industrial Street %2"_s.arg(6 + 4 * i).arg(i)).push(u"/place/%1"_s.arg(i));
                t.add(row.set(u"trailing"_s, QVariantMap{{u"value"_s, u"+%1 min"_s.arg(i % 7 + 1)}}));
            }
            return t;
        }
        if (path.startsWith(u"/place/"))
            return PaneTemplate(u"Restaurant "_s + path.mid(7))
                .add(u"Address"_s, u"Industrial Street 5"_s)
                .add(u"Open"_s, u"when you arrive"_s)
                .add(u"There in"_s, u"31 min"_s)
                .add(u"Detour"_s, u"+3 min"_s)
                .addAction(Action(u"add"_s, u"As a stop"_s).icon(u"list-add"_s).style(u"primary"_s))
                .addAction(Action(u"new"_s, u"New destination"_s).icon(u"mark-location"_s));
        ListTemplate t(u"Settings"_s);
        t.add(Row(u"a"_s, u"General"_s).preview(u"/place/1"_s));
        return t;
    }
    QString removed;
    qsizetype removedAt = 0;

    Q_INVOKABLE QObject *open(const QString &, const QString &path)
    {
        auto *s = new Screen;
        s->apps = this;
        s->path = path.isEmpty() ? u"/"_s : path;
        s->load();
        open_ << s;
        QQmlEngine::setObjectOwnership(s, QQmlEngine::CppOwnership);
        return s;
    }
    Q_INVOKABLE void close(QObject *s)
    {
        open_.removeOne(static_cast<Screen *>(s));
        s->deleteLater();
    }
    Q_INVOKABLE void notice(const QString &text) { notices << text; }
    Q_INVOKABLE void input() { ++inputs; }
    void reload()
    {
        for (Screen *s : std::as_const(open_))
            s->load();
    }
    QStringList paths() const
    {
        QStringList out;
        for (const Screen *s : open_)
            out << s->path;
        return out;
    }
    QStringList order() const
    {
        QStringList out;
        for (const Stop &s : stops)
            out << s.id;
        return out;
    }

Q_SIGNALS:
    void reset();
};

void Screen::load()
{
    CarTemplate::Options o;
    o.visibility = 1;
    QStringList warnings;
    content = CarTemplate::screen(apps->raw(path), o, &warnings);
    if (!warnings.isEmpty())
        qWarning() << path << warnings;
    previews = false;
    const QVariantList all = sections();
    for (const QVariant &s : all)
        for (const QVariant &r : s.toMap().value(u"rows"_s).toList())
            previews |= r.toMap().contains(u"preview"_s);
    Q_EMIT contentChanged();
}

void Screen::activate(const QString &action, const QString &row, const QVariant &)
{
    apps->actions << action + u':' + row;
    if (action == u"remove") {
        for (qsizetype i = 0; i < apps->stops.size(); ++i)
            if (apps->stops[i].id == row) {
                apps->removed = apps->stops.takeAt(i).name;
                apps->removedAt = i;
            }
        apps->reload();
    } else if (action == u"add") {
        apps->stops.insert(0, {u"new"_s, u"Restaurant"_s, u"food"_s});
        apps->reload();
        Q_EMIT result({{u"push"_s, u"/way"_s}});
    } else if (action == u"set") {
        Q_EMIT result({{u"push"_s, u"/settings"_s}});
    }
}

void Screen::move(const QString &action, const QString &row, const QString &before)
{
    apps->moves << action + u':' + row + u'>' + before;
    ++apps->moving;
    QTimer::singleShot(80, this, [this, row, before] {
        --apps->moving;
        if (apps->failing) {
            Q_EMIT moveDone();
            Q_EMIT result({{u"toast"_s, u"No way there"_s}});
            return;
        }
        auto find = [this](const QString &id) {
            for (qsizetype i = 0; i < apps->stops.size(); ++i)
                if (apps->stops[i].id == id)
                    return i;
            return apps->stops.size();
        };
        const Stop s = apps->stops.takeAt(find(row));
        apps->stops.insert(find(before), s);
        if (apps->moving > 0)
            return;
        load();
        Q_EMIT moveDone();
    });
}

class Map : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QString app MEMBER app NOTIFY changed)
    Q_PROPERTY(bool ready MEMBER ready NOTIFY changed)
    Q_PROPERTY(bool guided MEMBER guided NOTIFY guidanceChanged)
    Q_PROPERTY(QVariantMap guidance MEMBER guidance NOTIFY guidanceChanged)

public:
    QString app = u"nav"_s;
    bool ready = true;
    bool guided = true;
    QVariantMap guidance;
    Q_INVOKABLE void zoom(int) {}
    Q_INVOKABLE static QString distanceText(double m, bool = false) { return m >= 10000 ? u"%1 km"_s.arg(qRound(m / 1000)) : u"%1 km"_s.arg(m / 1000, 0, 'f', 1); }
    Q_INVOKABLE static QString durationText(double) { return u"1:06 h"_s; }
    Q_INVOKABLE static QString arrivalText(double) { return u"17:16"_s; }

Q_SIGNALS:
    void changed();
    void guidanceChanged();
};

class Surface : public QObject
{
    Q_OBJECT
public:
    Q_INVOKABLE void addControl(QQuickItem *) {}
};

class Stub : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool zoomButtons MEMBER no CONSTANT)
    Q_PROPERTY(bool available MEMBER no CONSTANT)
    Q_PROPERTY(QString title MEMBER none CONSTANT)
    Q_PROPERTY(QString identity MEMBER none CONSTANT)
    Q_PROPERTY(QString artist MEMBER none CONSTANT)
    Q_PROPERTY(QString artUrl MEMBER none CONSTANT)
    Q_PROPERTY(bool playing MEMBER no CONSTANT)
    Q_PROPERTY(bool starting MEMBER no CONSTANT)
    Q_PROPERTY(bool canNext MEMBER no CONSTANT)

public:
    bool no = false;
    QString none;
};

}

class MapTest : public QObject
{
    Q_OBJECT

    Apps *m_apps = nullptr;
    Map *m_map = nullptr;
    Surface m_surface;
    Stub m_stub;
    Knob *m_knob = nullptr;
    QQuickView *m_window = nullptr;

    void show(int width, int height, double unit)
    {
        m_window = new QQuickView;
        KLocalization::setupLocalizedContext(m_window->engine());
        QQmlContext *c = m_window->rootContext();
        m_knob = new Knob(m_window);
        m_knob->setWindow(m_window);
        c->setContextProperty(u"carApps"_s, m_apps);
        c->setContextProperty(u"fakeApps"_s, m_apps);
        c->setContextProperty(u"carMap"_s, m_map);
        c->setContextProperty(u"mapSurface"_s, &m_surface);
        c->setContextProperty(u"settings"_s, &m_stub);
        c->setContextProperty(u"media"_s, &m_stub);
        c->setContextProperty(u"host"_s, &m_stub);
        m_window->setResizeMode(QQuickView::SizeRootObjectToView);
        m_window->resize(width, height);
        m_window->setInitialProperties({{u"scale_"_s, unit}});
        m_window->setSource(QUrl::fromLocalFile(QStringLiteral(TEST_QML)));
        QVERIFY2(m_window->status() == QQuickView::Ready, qPrintable(m_window->errors().value(0).toString()));
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window));
        frame();
    }
    void frame()
    {
        QSignalSpy swapped(m_window, &QQuickWindow::frameSwapped);
        m_window->update();
        QVERIFY(swapped.wait(2000));
        QTest::qWait(40);
    }
    void shot(const QString &name)
    {
        const QString dir = qEnvironmentVariable("MAPTEST_SHOTS");
        if (!dir.isEmpty())
            m_window->grabWindow().save(dir + u'/' + name + u'-' + QString::number(m_window->width()) + u".png"_s);
    }
    static void collect(QQuickItem *item, const std::function<bool(QQuickItem *)> &wanted, QList<QQuickItem *> &out)
    {
        if (!item->isVisible())
            return;
        if (wanted(item))
            out << item;
        const auto children = item->childItems();
        for (QQuickItem *c : children)
            collect(c, wanted, out);
    }
    QList<QQuickItem *> all(const std::function<bool(QQuickItem *)> &wanted)
    {
        QList<QQuickItem *> out;
        collect(m_window->contentItem(), wanted, out);
        return out;
    }
    static bool is(QQuickItem *i, const char *type) { return QByteArray(i->metaObject()->className()).startsWith(type); }
    QQuickItem *text(const QString &t)
    {
        return all([&t](QQuickItem *i) { return i->inherits("QQuickText") && i->property("text").toString() == t; }).value(0);
    }
    QRectF rect(QQuickItem *i) { return i ? i->mapRectToScene(QRectF(0, 0, i->width(), i->height())) : QRectF(); }
    QRectF card(const char *type) { return rect(all([type](QQuickItem *i) { return is(i, type) && i->opacity() > 0; }).value(0)); }
    void tap(const QPointF &p)
    {
        QTest::mouseClick(m_window, Qt::LeftButton, {}, p.toPoint());
        frame();
    }
    void tap(QQuickItem *i)
    {
        QVERIFY(i);
        tap(rect(i).center());
    }
    QList<QQuickItem *> handles()
    {
        auto out = all([](QQuickItem *i) { return i->inherits("QQuickMouseArea") && i->property("knobMoves").toBool(); });
        std::sort(out.begin(), out.end(), [this](QQuickItem *a, QQuickItem *b) { return rect(a).y() < rect(b).y(); });
        return out;
    }
    QList<QQuickItem *> shortcuts()
    {
        auto out = all([](QQuickItem *i) { return i->property("modelData").isValid() && i->property("on").isValid() && i->height() > 20; });
        return out;
    }
    /// The line begins at the first row and ends at the last.
    void wayEnds()
    {
        auto rows = all([](QQuickItem *i) { return is(i, "TemplateRow_"); });
        std::sort(rows.begin(), rows.end(), [this](QQuickItem *a, QQuickItem *b) { return rect(a).y() < rect(b).y(); });
        for (qsizetype i = 0; i < rows.size(); ++i) {
            QCOMPARE(rows[i]->property("routeFirst").toBool(), i == 0);
            QCOMPARE(rows[i]->property("routeLast").toBool(), i == rows.size() - 1);
        }
    }
    /// Names of the rows from top to bottom.
    QStringList shownRows()
    {
        auto rows = all([](QQuickItem *i) { return is(i, "TemplateRow_"); });
        std::sort(rows.begin(), rows.end(), [this](QQuickItem *a, QQuickItem *b) { return rect(a).y() < rect(b).y(); });
        QStringList out;
        for (QQuickItem *r : std::as_const(rows))
            out << r->property("rowData").toMap().value(u"id"_s).toString();
        return out;
    }

private Q_SLOTS:
    void initTestCase()
    {
        KLocalizedString::setApplicationDomain("linauto");
        QIcon::setThemeName(u"breeze-dark"_s);
        qmlRegisterType<TemplateRows>("org.linauto.ui", 1, 0, "TemplateRows");
    }

    void init()
    {
        QTest::failOnWarning(QRegularExpression(QStringLiteral("TypeError|ReferenceError|[Bb]inding loop|Cannot assign|Unable to assign")));
        m_apps = new Apps;
        m_apps->stops = {{u"aral"_s, u"Aral pulse"_s, u"battery-charging"_s}, {u"home"_s, u"Harbour Street 8"_s, u"mark-location"_s}};
        m_map = new Map;
        m_map->guidance = {{u"remaining_s"_s, 3960.0}, {u"remaining_m"_s, 100000.0}, {u"to_next_m"_s, 5900.0}, {u"speed"_s, 13.4},
                           {u"maneuver"_s, QVariantMap{{u"type"_s, u"turn"_s}, {u"modifier"_s, u"slight right"_s}, {u"road"_s, u"L 384"_s}}}};
    }

    void cleanup()
    {
        delete m_window;
        m_window = nullptr;
        qDeleteAll(m_apps->open_);
        delete m_apps;
        delete m_map;
    }

    void withoutTripAsBefore()
    {
        m_apps->withTrip = false;
        show(1810, 1047, 1);
        tap(text(u"17:16"_s));
        QCOMPARE(m_apps->paths(), QStringList{u"/"_s});
        shot(u"0-ohne"_s);
    }

    /// Without news of the traffic a sign stands beside the time of arrival, and nothing moves.
    void oldTimesAreMarked_data()
    {
        QTest::addColumn<QSize>("size");
        QTest::addColumn<double>("unit");
        QTest::newRow("wide") << QSize(1810, 1047) << 1.0;
        QTest::newRow("small") << QSize(800, 480) << 0.5;
    }
    void oldTimesAreMarked()
    {
        QFETCH(QSize, size);
        QFETCH(double, unit);
        show(size.width(), size.height(), unit);
        const auto signs = [this] { return all([](QQuickItem *i) { return i->objectName() == u"old"_s; }); };
        QCOMPARE(signs().size(), 0);
        const QRectF time = rect(text(u"17:16"_s)), card_ = card("TripCard_");
        m_map->guidance.insert(u"traffic_old"_s, true);
        Q_EMIT m_map->guidanceChanged();
        frame();
        shot(u"alte-daten"_s);
        QCOMPARE(signs().size(), 1);
        QCOMPARE(rect(text(u"17:16"_s)), time);
        QCOMPARE(card("TripCard_"), card_);
        QVERIFY(card_.contains(rect(signs().constFirst())));
    }

    /// The same in the line over the other sections.
    void oldTimesAreMarkedInTheLine()
    {
        show(1300, 700, 1);
        QQmlComponent component(m_window->engine());
        component.setData("import QtQuick\nimport \"../qml\"\nRectangle { z: 9; width: 1300; height: 130; color: \"black\"; TurnBar { x: 15; y: 15; width: 1270 } }",
                          QUrl::fromLocalFile(QStringLiteral(TEST_QML)));
        auto *line = qobject_cast<QQuickItem *>(component.create(m_window->rootContext()));
        QVERIFY2(line, qPrintable(component.errorString()));
        line->setParent(m_window->contentItem());
        line->setParentItem(m_window->contentItem());
        const auto arrival = [this] { return all([](QQuickItem *i) { return i->inherits("QQuickText") && i->property("text").toString().startsWith(u"Arrival 17:16"); }).value(0); };
        QVERIFY(arrival());
        const QRectF time = rect(arrival());
        m_map->guidance.insert(u"traffic_old"_s, true);
        Q_EMIT m_map->guidanceChanged();
        frame();
        shot(u"alte-daten-leiste"_s);
        QCOMPARE(rect(arrival()), time);
        const auto signs = all([](QQuickItem *i) { return i->objectName() == u"old"_s && is(i->parentItem(), "QQuickText"); });
        QVERIFY(std::any_of(signs.begin(), signs.end(), [&](QQuickItem *i) { return i->parentItem() == arrival() && rect(i).right() < time.left(); }));
    }

    void opensAndCloses()
    {
        show(1810, 1047, 1);
        shot(u"1-zu"_s);
        const QRectF values = rect(text(u"17:16"_s));
        const QRectF turn = card("TurnCard");
        tap(text(u"17:16"_s));
        shot(u"2-offen"_s);
        QCOMPARE(m_apps->paths(), (QStringList{u"/"_s, u"/way"_s}));
        // The values and the turn stay where they are; nothing overlaps.
        QCOMPARE(rect(text(u"17:16"_s)), values);
        QCOMPARE(card("TurnCard"), turn);
        QCOMPARE(shownRows(), (QStringList{u"here"_s, u"aral"_s, u"home"_s}));
        QCOMPARE(shortcuts().size(), 5);
        QVERIFY(rect(shortcuts().first()).top() > turn.bottom());
        QVERIFY(card("SpeedCard").left() > 722);
        tap(text(u"17:16"_s));
        QCOMPARE(m_apps->paths(), QStringList{u"/"_s});
        QCOMPARE(rect(text(u"17:16"_s)), values);
    }

    void turnMakesRoom()
    {
        for (int i = 0; i < 3; ++i)
            m_apps->stops.prepend({u"s%1"_s.arg(i), u"Stop %1"_s.arg(i), u"food"_s});
        show(1810, 1047, 1);
        tap(text(u"17:16"_s));
        shot(u"3-vier"_s);
        QVERIFY(card("TurnCard").left() > 722);
        QVERIFY(rect(shortcuts().first()).top() < 60);
        QCOMPARE(shownRows().size(), 6);
    }

    void shortcutsAndDetails()
    {
        show(1810, 1047, 1);
        tap(text(u"17:16"_s));
        tap(shortcuts().at(1));
        shot(u"4-essen"_s);
        QCOMPARE(m_apps->paths(), (QStringList{u"/"_s, u"/way"_s, u"/near/food"_s}));
        const QRectF first = rect(shortcuts().first());
        QVERIFY(shortcuts().at(1)->property("on").toBool());
        tap(text(u"Filter food"_s));
        QCOMPARE(m_apps->inputs, 1);
        tap(text(u"Restaurant 1"_s));
        shot(u"5-ort"_s);
        QCOMPARE(m_apps->paths().last(), u"/place/1"_s);
        QVERIFY(shortcuts().at(1)->property("on").toBool());
        QCOMPARE(rect(shortcuts().first()), first);
        // Another one instead, not on top.
        tap(shortcuts().at(0));
        QCOMPARE(m_apps->paths(), (QStringList{u"/"_s, u"/way"_s, u"/near/charge"_s}));
        // The same again: the way.
        tap(shortcuts().at(0));
        QCOMPARE(m_apps->paths(), (QStringList{u"/"_s, u"/way"_s}));
        // As a stop: back to the way, once.
        tap(shortcuts().at(1));
        tap(text(u"Restaurant 1"_s));
        tap(text(u"As a stop"_s));
        QCOMPARE(m_apps->paths(), (QStringList{u"/"_s, u"/way"_s}));
        QCOMPARE(shownRows(), (QStringList{u"here"_s, u"new"_s, u"aral"_s, u"home"_s}));
    }

    void removeAndUndoRow()
    {
        m_apps->stops.prepend({u"park"_s, u"Car park"_s, u"mark-location"_s});
        show(1810, 1047, 1);
        tap(text(u"17:16"_s));
        const QRectF h = rect(handles().first());
        tap(QPointF(h.right() + 50, h.center().y()));
        QCOMPARE(m_apps->actions, QStringList{u"remove:park"_s});
        QCOMPARE(shownRows(), (QStringList{u"here"_s, u"gone"_s, u"aral"_s, u"home"_s}));
        wayEnds();
        shot(u"6-entfernt"_s);
        tap(text(u"Undo"_s));
        QCOMPARE(m_apps->actions.last(), u"undo:gone"_s);
    }

    void movesWithTheFinger()
    {
        for (int i = 0; i < 3; ++i)
            m_apps->stops.prepend({u"s%1"_s.arg(i), u"Stop %1"_s.arg(i), u"food"_s});
        show(1810, 1047, 1);
        tap(text(u"17:16"_s));
        QCOMPARE(m_apps->order(), (QStringList{u"s2"_s, u"s1"_s, u"s0"_s, u"aral"_s, u"home"_s}));
        QCOMPARE(handles().size(), 5);
        QPoint p = rect(handles().last()).center().toPoint();
        const int start = p.y();
        QTest::mousePress(m_window, Qt::LeftButton, {}, p);
        // The row stays under the finger.
        for (int i = 1; i <= 12; ++i) {
            p.ry() -= 10;
            QTest::mouseMove(m_window, p, 8);
            m_apps->reload(); // new times come all the while
        }
        frame();
        shot(u"7-ziehen"_s);
        QQuickItem *lifted = all([](QQuickItem *i) { return is(i, "TemplateRow_") && i->property("lifted").toBool(); }).value(0);
        QVERIFY(lifted);
        QVERIFY(qAbs(rect(lifted).center().y() - (start - 120)) < 12);
        QTest::mouseRelease(m_window, Qt::LeftButton, {}, p);
        const QStringList wanted{u"here"_s, u"s2"_s, u"s1"_s, u"s0"_s, u"home"_s, u"aral"_s};
        QTRY_COMPARE(m_apps->moves, QStringList{u"move:home>aral"_s});
        // Before and after the answer: never the old order again.
        for (int i = 0; i < 10; ++i) {
            QCOMPARE(shownRows(), wanted);
            QTest::qWait(20);
        }
        QCOMPARE(m_apps->order(), wanted.mid(1));
        shot(u"8-getauscht"_s);
        // To the end, and past the first one: that is fixed.
        p = rect(handles().first()).center().toPoint();
        QTest::mousePress(m_window, Qt::LeftButton, {}, p);
        for (int i = 0; i < 50; ++i)
            QTest::mouseMove(m_window, p += QPoint(0, 12), 2);
        QTest::mouseRelease(m_window, Qt::LeftButton, {}, p);
        QTRY_COMPARE(m_apps->moves.size(), 2);
        QCOMPARE(m_apps->moves.last(), u"move:s2>"_s);
        QTest::qWait(200);
        p = rect(handles().last()).center().toPoint();
        QTest::mousePress(m_window, Qt::LeftButton, {}, p);
        for (int i = 0; i < 70; ++i)
            QTest::mouseMove(m_window, p -= QPoint(0, 12), 2);
        QTest::mouseRelease(m_window, Qt::LeftButton, {}, p);
        QTRY_COMPARE(m_apps->moves.size(), 3);
        QCOMPARE(shownRows().mid(0, 2), (QStringList{u"here"_s, u"s2"_s}));
        QTest::qWait(200);
        // Back at its own place: nothing to say.
        p = rect(handles().first()).center().toPoint();
        QTest::mousePress(m_window, Qt::LeftButton, {}, p);
        QTest::mouseMove(m_window, p + QPoint(0, 30), 10);
        QTest::mouseRelease(m_window, Qt::LeftButton, {}, p + QPoint(0, 30));
        QTest::qWait(250);
        QCOMPARE(m_apps->moves.size(), 3);
    }

    void oldOrderAfterAnError()
    {
        m_apps->failing = true;
        show(1810, 1047, 1);
        tap(text(u"17:16"_s));
        QPoint p = rect(handles().last()).center().toPoint();
        QTest::mousePress(m_window, Qt::LeftButton, {}, p);
        for (int i = 0; i < 10; ++i)
            QTest::mouseMove(m_window, p -= QPoint(0, 10), 5);
        QTest::mouseRelease(m_window, Qt::LeftButton, {}, p);
        QTRY_COMPARE(m_apps->moves.size(), 1);
        QTRY_COMPARE(m_apps->notices, QStringList{u"No way there"_s});
        QCOMPARE(shownRows(), (QStringList{u"here"_s, u"aral"_s, u"home"_s}));
        // And it can be tried again.
        QCOMPARE(handles().size(), 2);
    }

    void movesWithTheKnob()
    {
        m_apps->stops.prepend({u"park"_s, u"Car park"_s, u"mark-location"_s});
        show(1810, 1047, 1);
        tap(text(u"17:16"_s));
        const QRectF wanted = rect(handles().first());
        for (int i = 0; i < 40 && m_knob->rect() != wanted; ++i)
            QTest::keyClick(m_window, Qt::Key_Tab);
        QCOMPARE(m_knob->rect(), wanted);
        QTest::keyClick(m_window, Qt::Key_Return);
        QVERIFY(m_knob->zooming());
        QTest::keyClick(m_window, Qt::Key_Tab);
        frame();
        shot(u"9-knopf"_s);
        QVERIFY(m_apps->moves.isEmpty());
        QCOMPARE(shownRows(), (QStringList{u"here"_s, u"aral"_s, u"park"_s, u"home"_s}));
        QTest::keyClick(m_window, Qt::Key_Return);
        QVERIFY(!m_knob->zooming());
        QCOMPARE(m_apps->moves, QStringList{u"move:park>home"_s});
        QTRY_COMPARE(m_apps->order(), (QStringList{u"aral"_s, u"park"_s, u"home"_s}));
    }

    void endOfTheGuidance()
    {
        show(1810, 1047, 1);
        tap(text(u"17:16"_s));
        tap(shortcuts().at(1));
        m_map->guided = false;
        Q_EMIT m_map->guidanceChanged();
        frame();
        QCOMPARE(m_apps->paths(), QStringList{u"/"_s});
        QVERIFY(!text(u"17:16"_s));
    }

    /// It ends with a stop still under the finger, or on the knob.
    void endsWhileMoving_data()
    {
        QTest::addColumn<bool>("knob");
        QTest::newRow("finger") << false;
        QTest::newRow("knob") << true;
    }
    void endsWhileMoving()
    {
        QFETCH(bool, knob);
        show(1810, 1047, 1);
        tap(text(u"17:16"_s));
        QPoint p = rect(handles().last()).center().toPoint();
        if (knob) {
            for (int i = 0; i < 40 && m_knob->rect() != rect(handles().last()); ++i)
                QTest::keyClick(m_window, Qt::Key_Tab);
            QTest::keyClick(m_window, Qt::Key_Return);
            QVERIFY(m_knob->zooming());
        } else {
            QTest::mousePress(m_window, Qt::LeftButton, {}, p);
            QTest::mouseMove(m_window, p -= QPoint(0, 60), 5);
        }
        m_map->guided = false;
        Q_EMIT m_map->guidanceChanged();
        frame();
        QTest::mouseRelease(m_window, Qt::LeftButton, {}, p);
        QTest::keyClick(m_window, Qt::Key_Tab);
        QVERIFY(!m_knob->zooming());
        QTest::qWait(200);
        QCOMPARE(m_apps->paths(), QStringList{u"/"_s});
        QVERIFY(m_apps->moves.isEmpty());
        // The next trip works.
        m_map->guided = true;
        Q_EMIT m_map->guidanceChanged();
        frame();
        tap(text(u"17:16"_s));
        p = rect(handles().last()).center().toPoint();
        QTest::mousePress(m_window, Qt::LeftButton, {}, p);
        for (int i = 0; i < 10; ++i)
            QTest::mouseMove(m_window, p -= QPoint(0, 10), 2);
        QTest::mouseRelease(m_window, Qt::LeftButton, {}, p);
        QTRY_COMPARE(m_apps->moves.size(), 1);
    }

    /// The display changes its size with the card open, to every other one.
    void otherSizeWhileOpen()
    {
        m_apps->stops.prepend({u"park"_s, u"Car park"_s, u"mark-location"_s});
        show(1810, 1047, 1);
        tap(text(u"17:16"_s));
        tap(shortcuts().at(1));
        struct Size { int w, h; double u; };
        for (const Size &s : {Size{727, 480, 0.6667}, {1207, 720, 1}, {1207, 480, 0.6667}, {1810, 1047, 1}, {727, 480, 0.6667}, {1810, 1047, 1}}) {
            m_window->rootObject()->setProperty("scale_", s.u);
            m_window->resize(s.w, s.h);
            frame();
            QVERIFY(QRectF(0, 0, s.w, s.h).contains(rect(shortcuts().last())));
            QVERIFY(text(u"Restaurant 0"_s));
            QCOMPARE(m_apps->paths().size(), 3);
        }
        tap(shortcuts().at(1));
        QCOMPARE(handles().size(), 3);
    }

    /// Taps everywhere, moves and new content between them: the screens
    /// never pile up, and what is shown is what the application has.
    void anyTaps_data()
    {
        QTest::addColumn<uint>("seed");
        for (uint seed = 1; seed <= 5; ++seed)
            QTest::addRow("%u", seed) << seed;
    }
    void anyTaps()
    {
        QFETCH(uint, seed);
        QRandomGenerator random(seed);
        for (int i = 0; i < 2; ++i)
            m_apps->stops.prepend({u"s%1"_s.arg(i), u"Stop %1"_s.arg(i), u"food"_s});
        const bool low = seed % 2;
        show(low ? 727 : 1810, low ? 480 : 1047, low ? 0.6667 : 1);
        static const QRegularExpression fine(u"^/( /way( (/near/\\w+|/search)( /place/\\d+)?)?)?$"_s);
        int opened = 0;
        for (int step = 0; step < 90; ++step) {
            const auto h = handles(), s = shortcuts();
            QQuickItem *values = text(u"17:16"_s);
            const int what = random.bounded(10);
            if (what < 2 && values) {
                QTest::mouseClick(m_window, Qt::LeftButton, {}, rect(values).center().toPoint());
            } else if (what < 5 && !s.isEmpty()) {
                // Twice in a row now and then.
                for (int i = random.bounded(1, 3); i > 0; --i)
                    QTest::mouseClick(m_window, Qt::LeftButton, {}, rect(s[random.bounded(s.size())]).center().toPoint());
            } else if (what < 7 && !h.isEmpty()) {
                m_apps->failing = random.bounded(4) == 0;
                QPoint p = rect(h[random.bounded(h.size())]).center().toPoint();
                QTest::mousePress(m_window, Qt::LeftButton, {}, p);
                for (int i = 0, by = random.bounded(-40, 40); i < 5; ++i)
                    QTest::mouseMove(m_window, p += QPoint(0, by), 2);
                QTest::mouseRelease(m_window, Qt::LeftButton, {}, p);
            } else if (what == 7) {
                if (QQuickItem *r = text(u"Restaurant 1"_s))
                    QTest::mouseClick(m_window, Qt::LeftButton, {}, rect(r).center().toPoint());
            } else if (what == 8) {
                if (QQuickItem *add = text(u"As a stop"_s); add && m_apps->stops.size() < 5 && !m_apps->order().contains(u"new"_s))
                    QTest::mouseClick(m_window, Qt::LeftButton, {}, rect(add).center().toPoint());
            } else {
                m_apps->reload();
            }
            QTest::qWait(random.bounded(3) * 30);
            const QString paths = m_apps->paths().join(u' ');
            QVERIFY2(fine.match(paths).hasMatch(), qPrintable(paths));
            opened += m_apps->paths().size() > 1;
        }
        QVERIFY(opened > 10);
        QTest::qWait(400);
        if (m_apps->paths().size() == 1)
            tap(text(u"17:16"_s));
        for (int i = 0; i < 2 && m_apps->paths().size() > 2; ++i)
            for (QQuickItem *s : shortcuts())
                if (s->property("on").toBool()) {
                    tap(s);
                    break;
                }
        QCOMPARE(m_apps->paths(), (QStringList{u"/"_s, u"/way"_s}));
        wayEnds();
        const QStringList now = shownRows(), wanted = QStringList{u"here"_s} + m_apps->order();
        QCOMPARE(now.mid(0, wanted.size()), wanted);
    }

    void settingsTakeThePage()
    {
        show(1810, 1047, 1);
        QMetaObject::invokeMethod(m_window->rootObject()->findChild<QQuickItem *>(u"page"_s), "show", Q_ARG(QVariant, u"/settings"_s));
        frame();
        QVERIFY(!text(u"17:16"_s));
        QVERIFY(text(u"Settings"_s));
    }

    void otherDisplays_data()
    {
        QTest::addColumn<int>("width");
        QTest::addColumn<int>("height");
        QTest::addColumn<double>("unit");
        QTest::newRow("800x480") << 727 << 480 << 0.6667;
        QTest::newRow("1280x480") << 1207 << 480 << 0.6667;
        QTest::newRow("1280x720") << 1207 << 720 << 1.0;
    }
    void otherDisplays()
    {
        QFETCH(int, width);
        QFETCH(int, height);
        QFETCH(double, unit);
        m_apps->stops.prepend({u"park"_s, u"Car park"_s, u"mark-location"_s});
        show(width, height, unit);
        shot(u"1-zu"_s + QString::number(height));
        tap(text(u"17:16"_s));
        shot(u"2-offen"_s + QString::number(height));
        const QRectF inside(0, 0, width, height);
        QVERIFY(inside.contains(rect(shortcuts().last())));
        tap(shortcuts().at(1));
        shot(u"4-essen"_s + QString::number(height));
        // At least three rows to choose from.
        QVERIFY(text(u"Restaurant 2"_s));
        const QRectF third = rect(text(u"Restaurant 2"_s));
        const qreal end = text(u"17:16"_s) ? rect(text(u"17:16"_s)).top() : height - 24 * unit;
        QVERIFY2(third.bottom() < end, qPrintable(QString::number(third.bottom())));
        tap(text(u"Restaurant 1"_s));
        shot(u"5-ort"_s + QString::number(height));
        QVERIFY(rect(text(u"As a stop"_s)).bottom() < end);
    }
};

QTEST_MAIN(MapTest)
#include "maptest.moc"
