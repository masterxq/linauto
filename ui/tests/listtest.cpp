// SPDX-License-Identifier: GPL-3.0-or-later
// A template list keeps its place when the application sends new content:
// the model of its lines, and the list itself in a window.
#include "knob.h"
#include "templaterows.h"

#include <KLocalizedQmlContext>
#include <KLocalizedString>

#include <QAbstractItemModelTester>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickView>
#include <QElapsedTimer>
#include <QRandomGenerator>
#include <QRegularExpression>
#include <QTimer>
#include <QSignalSpy>
#include <QTest>

namespace
{

/// As much of CarScreen as a list uses.
class FakeScreen : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QVariantMap content READ head NOTIFY contentChanged)
    Q_PROPERTY(QVariantList sections READ sections NOTIFY contentChanged)
    Q_PROPERTY(QString busyAction MEMBER busyAction CONSTANT)
    Q_PROPERTY(QString appId MEMBER busyAction CONSTANT)

public:
    QVariantMap content;
    QString busyAction;
    int more = 0;
    QString prefix = QStringLiteral("p");

    /// Called for more rows.
    std::function<void()> fetch;

    QVariantMap head() const
    {
        QVariantMap c = content;
        c.remove(QStringLiteral("sections"));
        return c;
    }
    QVariantList sections() const { return content.value(QStringLiteral("sections")).toList(); }
    void set(const QVariantMap &c)
    {
        content = c;
        Q_EMIT contentChanged();
    }

    /// The application behind it when rows can be moved: its order, the
    /// time it takes, and what it was told.
    QStringList order;
    std::function<QVariantMap(const QStringList &)> made;
    int takes = 40;
    int running = 0;
    bool failing = false;
    QStringList moves;
    void show() { set(made(order)); }
    Q_INVOKABLE void move(const QString &action, const QString &row, const QString &before)
    {
        moves << action + QLatin1Char(':') + row + QLatin1Char('>') + before;
        ++running;
        const bool fails = failing;
        QTimer::singleShot(takes, this, [this, row, before, fails] {
            if (!fails) {
                QVERIFY2(order.removeOne(row), qPrintable(row));
                const qsizetype at = order.indexOf(before);
                QVERIFY2(at >= 0 || before.isEmpty() || before == QLatin1String("end"), qPrintable(before));
                order.insert(at < 0 ? order.size() : at, row);
            }
            if (--running > 0)
                return;
            show();
            Q_EMIT moveDone();
        });
    }
    Q_INVOKABLE void loadMore()
    {
        ++more;
        if (fetch)
            fetch();
    }
    Q_INVOKABLE QVariantMap item(int i) { return {{QStringLiteral("id"), prefix + QString::number(i)}, {QStringLiteral("title"), prefix + QString::number(i)}}; }

Q_SIGNALS:
    void contentChanged();
    void itemsChanged(int first, int count);
    void moveDone();
};

class FakeApps : public QObject
{
    Q_OBJECT
Q_SIGNALS:
    void reset();
};

QVariantMap row(const QString &id, const QStringList &text = {})
{
    return {{QStringLiteral("id"), id}, {QStringLiteral("title"), id}, {QStringLiteral("text"), text}, {QStringLiteral("enabled"), true}};
}

QVariantList numbered(int from, int to, const QStringList &text = {})
{
    QVariantList out;
    for (int i = from; i < to; ++i)
        out << row(QStringLiteral("r%1").arg(i), text);
    return out;
}

QVariantMap section(const QVariantList &rows, const QString &title = {})
{
    return {{QStringLiteral("title"), title}, {QStringLiteral("rows"), rows}};
}

QVariantMap list(const QVariantList &rows, const QString &layout = QStringLiteral("list"))
{
    return {{QStringLiteral("type"), QStringLiteral("list")}, {QStringLiteral("layout"), layout}, {QStringLiteral("sections"), QVariantList{section(rows)}}};
}

QStringList ids(const TemplateRows &m)
{
    QStringList out;
    for (int i = 0; i < m.rowCount(); ++i) {
        const QVariantMap e = m.data(m.index(i), TemplateRows::EntryRole).toMap();
        if (e.value(QStringLiteral("header")).toBool())
            out << e.value(QStringLiteral("title")).toString();
        else if (e.contains(QStringLiteral("row")))
            out << e.value(QStringLiteral("row")).toMap().value(QStringLiteral("id")).toString();
        else
            for (const QVariant &t : e.value(QStringLiteral("tiles")).toList())
                out << t.toMap().value(QStringLiteral("id")).toString();
    }
    return out;
}

}

class ListTest : public QObject
{
    Q_OBJECT

    FakeApps m_apps;
    FakeScreen *m_screen = nullptr;
    QQuickView *m_window = nullptr;
    QTimer m_ends;

    QQuickItem *find(const char *className)
    {
        const auto all = m_window->rootObject()->findChildren<QQuickItem *>();
        for (QQuickItem *i : all)
            if (i->inherits(className) && i->isVisible())
                return i;
        return nullptr;
    }
    /// Lines kept to be used again are still there, but not shown.
    bool used(QQuickItem *i)
    {
        QQuickItem *view = find("QQuickListView");
        QQuickItem *at = nullptr;
        QMetaObject::invokeMethod(view, "itemAtIndex", Q_RETURN_ARG(QQuickItem *, at), Q_ARG(int, i->property("index").toInt()));
        return at == i || view->property("currentItem").value<QQuickItem *>() == i;
    }
    /// The line of a row, wherever it is.
    QQuickItem *line(const QString &id)
    {
        const auto lines = find("QQuickListView")->property("contentItem").value<QQuickItem *>()->childItems();
        for (QQuickItem *i : lines)
            if (i->isVisible() && i->property("entry").toMap().value(QStringLiteral("row")).toMap().value(QStringLiteral("id")).toString() == id && used(i))
                return i;
        return nullptr;
    }
    /// Its top in the window, with what is on its way.
    qreal topOf(const QString &id)
    {
        QQuickItem *i = line(id);
        return i ? i->mapToScene({0, 0}).y() : -1e6;
    }
    QPoint handle(const QString &id)
    {
        QQuickItem *i = line(id);
        if (!i)
            return {};
        const auto all = i->findChildren<QQuickItem *>();
        for (QQuickItem *h : all)
            if (h->property("knobMoves").toBool() && h->isVisible())
                return h->mapToScene({h->width() / 2, h->height() / 2}).toPoint();
        return {};
    }
    /// The rows in the window from top to bottom, as they are seen.
    QStringList seenRows()
    {
        QMap<qreal, QString> out;
        QQuickItem *view = find("QQuickListView");
        const auto lines = view->property("contentItem").value<QQuickItem *>()->childItems();
        for (QQuickItem *i : lines) {
            const QString id = i->property("entry").toMap().value(QStringLiteral("row")).toMap().value(QStringLiteral("id")).toString();
            const qreal y = i->mapToItem(view, {0, i->height() / 2}).y();
            if (i->isVisible() && !id.isEmpty() && y > 0 && y < view->height() && used(i))
                out.insert(y, id);
        }
        return out.values();
    }
    /// What is seen is a part of this order, without a gap.
    static bool partOf(const QStringList &seen, const QStringList &order)
    {
        const qsizetype at = seen.isEmpty() ? -1 : order.indexOf(seen.first());
        return at >= 0 && order.mid(at, seen.size()) == seen;
    }
    QString places()
    {
        QString out;
        const auto lines = find("QQuickListView")->property("contentItem").value<QQuickItem *>()->childItems();
        for (QQuickItem *i : lines)
            if (i->isVisible() && i->property("entry").isValid())
                out += QStringLiteral("%1: y %2 aside %3 h %4 seen %5 | ").arg(i->property("entry").toMap().value(QStringLiteral("row")).toMap().value(QStringLiteral("id")).toString()).arg(i->y()).arg(i->property("aside").toReal()).arg(i->height()).arg(i->mapToScene({0, 0}).y());
        return out + (templateList()->property("moving").toBool() ? QStringLiteral("moving") : QString());
    }
    QQuickItem *templateList() { return m_window->rootObject()->childItems().first(); }
    void movable(int count, const std::function<QVariantMap(const QStringList &)> &made = {})
    {
        for (int i = 0; i < count; ++i)
            m_screen->order << QStringLiteral("r%1").arg(i);
        m_screen->made = made ? made : [](const QStringList &order) { return movableList(order); };
        m_screen->show();
        frame();
    }
    static QVariantMap movableRow(const QString &id, const QStringList &text = {})
    {
        QVariantMap r = row(id, text);
        r.insert(QStringLiteral("movable"), true);
        return r;
    }
    static QVariantMap movableList(const QStringList &order, const QVariantList &before = {}, const QVariantList &after = {})
    {
        QVariantList rows = before;
        for (const QString &id : order)
            rows << movableRow(id);
        QVariantMap c = list(rows + after);
        c.insert(QStringLiteral("move"), QStringLiteral("move"));
        return c;
    }
    void press(const QPoint &p) { QTest::mousePress(m_window, Qt::LeftButton, {}, p); }
    void release(const QPoint &p) { QTest::mouseRelease(m_window, Qt::LeftButton, {}, p); }
    void drag(QPoint &p, qreal by, int steps = 6)
    {
        const QPoint from = p;
        for (int i = 1; i <= steps; ++i)
            QTest::mouseMove(m_window, p = QPoint(from.x(), qBound(1, from.y() + qRound(by * i / steps), m_window->height() - 2)), 2);
    }
    void answered() { QTRY_COMPARE(m_screen->running, 0); }

    /// The first line that can be seen and where it is.
    std::pair<QString, qreal> top()
    {
        QQuickItem *view = find("QQuickListView");
        const qreal y = view->property("contentY").toReal();
        QQuickItem *best = nullptr;
        const auto lines = view->property("contentItem").value<QQuickItem *>()->childItems();
        for (QQuickItem *i : lines)
            if (i->property("entry").isValid() && i->isVisible() && i->y() + i->height() > y && (!best || i->y() < best->y()) && used(i))
                best = i;
        if (!best)
            return {};
        const QVariantMap e = best->property("entry").toMap();
        const QVariantMap r = e.contains(QStringLiteral("row")) ? e.value(QStringLiteral("row")).toMap() : e.value(QStringLiteral("tiles")).toList().value(0).toMap();
        return {r.value(QStringLiteral("id")).toString(), best->y() - y};
    }
    void frame()
    {
        QSignalSpy swapped(m_window, &QQuickWindow::frameSwapped);
        m_window->update();
        QVERIFY(swapped.wait(2000));
        QTest::qWait(30);
    }
    void scrollTo(qreal y)
    {
        find("QQuickListView")->setProperty("contentY", y);
        frame();
    }

private Q_SLOTS:
    void initTestCase()
    {
        m_ends.setSingleShot(true);
        m_ends.setInterval(0);
        KLocalizedString::setApplicationDomain("linauto");
        qmlRegisterType<TemplateRows>("org.linauto.ui", 1, 0, "TemplateRows");
    }

    void init()
    {
        QTest::failOnWarning(QRegularExpression(QStringLiteral("TypeError|ReferenceError|[Bb]inding loop|Cannot assign|Unable to assign")));
        m_screen = new FakeScreen;
        m_window = new QQuickView;
        KLocalization::setupLocalizedContext(m_window->engine());
        m_window->rootContext()->setContextProperty(QStringLiteral("carApps"), &m_apps);
        m_window->rootContext()->setContextProperty(QStringLiteral("fake"), m_screen);
        m_window->setResizeMode(QQuickView::SizeRootObjectToView);
        m_window->resize(800, 480);
        m_screen->content = list(numbered(0, 30));
        m_window->setSource(QUrl::fromLocalFile(QStringLiteral(TEST_QML)));
        QVERIFY2(m_window->status() == QQuickView::Ready, qPrintable(m_window->errors().value(0).toString()));
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window));
        frame();
    }

    void cleanup()
    {
        delete m_window;
        delete m_screen;
    }

    void modelFollows()
    {
        // Whatever comes after whatever: the right lines, by valid steps.
        QRandomGenerator random(1);
        for (const int columns : {0, 3}) {
            TemplateRows m;
            QAbstractItemModelTester tester(&m, QAbstractItemModelTester::FailureReportingMode::QtTest);
            for (int n = 0; n < 200; ++n) {
                QVariantList sections;
                QStringList wanted;
                QVariantList rows = numbered(0, 25);
                std::shuffle(rows.begin(), rows.end(), random);
                for (int s = 0; s < 3; ++s) {
                    const QVariantList part = rows.mid(s * 8, random.bounded(9));
                    const QString title = s ? QStringLiteral("title") : QString();
                    if (s)
                        wanted << title;
                    for (const QVariant &r : part)
                        wanted << r.toMap().value(QStringLiteral("id")).toString();
                    sections << section(part, title);
                }
                m.show(sections, columns);
                QCOMPARE(ids(m), wanted);
                QVERIFY(m.showInPlace(sections, columns));
            }
        }
    }

    void modelInPlace()
    {
        // Under a finger: values and rows at the end, nothing that shifts.
        TemplateRows m;
        QAbstractItemModelTester tester(&m, QAbstractItemModelTester::FailureReportingMode::QtTest);
        const QStringList a{QStringLiteral("a")}, b{QStringLiteral("b")}, two{QStringLiteral("a"), QStringLiteral("b")};
        auto text = [&m](int i) { return m.data(m.index(i), TemplateRows::EntryRole).toMap()[QStringLiteral("row")].toMap()[QStringLiteral("text")].toStringList(); };
        m.show({section(numbered(0, 10, a))}, 0);
        QVERIFY(m.showInPlace({section(numbered(0, 15, b))}, 0));
        QCOMPARE(m.rowCount(), 15);
        QCOMPARE(text(3), b);
        // A row above waits, values and what comes after do not.
        const QVariantList rows = numbered(100, 101) + numbered(0, 20, a);
        QVERIFY(!m.showInPlace({section(rows)}, 0));
        QCOMPARE(m.rowCount(), 20);
        QCOMPARE(ids(m).first(), QStringLiteral("r0"));
        QCOMPARE(text(3), a);
        // Higher ones wait.
        QVERIFY(!m.showInPlace({section(numbered(0, 20, two))}, 0));
        QCOMPARE(text(3), a);
        // The last line of a grid is filled up.
        TemplateRows g;
        g.show({section(numbered(0, 10))}, 4);
        QVERIFY(g.showInPlace({section(numbered(0, 21))}, 4));
        QCOMPARE(ids(g).size(), 21);
        QVERIFY(!g.showInPlace({section(numbered(1, 21))}, 4));
        QCOMPARE(ids(g).size(), 21);
    }

    void modelChangesOneLine()
    {
        TemplateRows m;
        QVariantList rows = numbered(0, 20);
        m.show({section(rows)}, 0);
        QSignalSpy reset(&m, &QAbstractItemModel::modelReset), in(&m, &QAbstractItemModel::rowsInserted), out(&m, &QAbstractItemModel::rowsRemoved),
            changed(&m, &QAbstractItemModel::dataChanged);
        rows[7] = row(QStringLiteral("r7"), {QStringLiteral("new")});
        m.show({section(rows)}, 0);
        QCOMPARE(changed.size(), 1);
        QCOMPARE(changed.first().first().toModelIndex().row(), 7);
        QCOMPARE(in.size() + out.size() + reset.size(), 0);
    }

    void keepsPlace_data()
    {
        QTest::addColumn<QVariantList>("after");
        QTest::addColumn<QString>("first");
        QVariantList changed = numbered(0, 30);
        changed[12] = row(QStringLiteral("r12"), {QStringLiteral("new")});
        QTest::newRow("a value") << changed << "r10";
        QTest::newRow("higher rows") << numbered(0, 30, {QStringLiteral("one"), QStringLiteral("two"), QStringLiteral("three")}) << "r10";
        QTest::newRow("rows above") << numbered(100, 105) + numbered(0, 30) << "r10";
        QTest::newRow("rows above and higher") << numbered(100, 105) + numbered(0, 30, {QStringLiteral("one"), QStringLiteral("two"), QStringLiteral("three")}) << "r10";
        QTest::newRow("fewer above") << numbered(6, 30) << "r10";
        // The next one keeps its place, what is above moves up to it.
        QTest::newRow("itself gone") << numbered(0, 10) + numbered(11, 30) << "r9";
        QTest::newRow("moved") << numbered(15, 30) + numbered(0, 15) << "r10";
    }
    void keepsPlace()
    {
        QFETCH(QVariantList, after);
        QFETCH(QString, first);
        QQuickItem *view = find("QQuickListView");
        const qreal height = view->property("contentHeight").toReal() / 30;
        scrollTo(10 * height + 20);
        const auto before = top();
        QCOMPARE(before.first, QStringLiteral("r10"));
        m_screen->set(list(after));
        frame();
        frame();
        const auto now = top();
        QCOMPARE(now.first, first);
        if (first == before.first)
            QVERIFY2(qAbs(now.second - before.second) < 1, qPrintable(QStringLiteral("%1 -> %2").arg(before.second).arg(now.second)));
    }

    void staysAtTheTop()
    {
        m_screen->set(list(numbered(100, 103) + numbered(0, 30)));
        frame();
        QCOMPARE(top().first, QStringLiteral("r100"));
    }

    void staysAtTheEnd()
    {
        QVariantMap paged = list(numbered(0, 30));
        paged.insert(QStringLiteral("paged"), QVariantMap{{QStringLiteral("list"), QStringLiteral("all")}});
        m_screen->set(paged);
        frame();
        QCOMPARE(m_screen->more, 0);
        QQuickItem *view = find("QQuickListView");
        scrollTo(view->property("contentHeight").toReal() - view->height());
        QVERIFY(m_screen->more > 0);
        m_screen->set(list(numbered(0, 10)));
        frame();
        QVERIFY(view->property("atYEnd").toBool());
        QVERIFY(!top().first.isEmpty());
        // Nothing left to scroll, and nothing at all.
        m_screen->set(list(numbered(0, 2)));
        frame();
        QCOMPARE(top(), std::make_pair(QStringLiteral("r0"), 0.0));
        m_screen->set(list({}));
        frame();
        QCOMPARE(view->property("count").toInt(), 0);
    }

    void grid()
    {
        m_screen->set(list(numbered(0, 40), QStringLiteral("grid")));
        frame();
        QCOMPARE(top(), std::make_pair(QStringLiteral("r0"), 0.0));
        QQuickItem *view = find("QQuickListView");
        const int columns = view->property("tilesInLine").toInt();
        QVERIFY(columns >= 2);
        scrollTo(3 * 316 + 50);
        const auto before = top();
        QCOMPARE(before.first, QStringLiteral("r%1").arg(3 * columns));
        QVariantList rows = numbered(0, 40);
        rows[3 * columns + 1] = row(QStringLiteral("r%1").arg(3 * columns + 1), {QStringLiteral("new")});
        m_screen->set(list(rows, QStringLiteral("grid")));
        frame();
        QCOMPARE(top(), before);
        // A whole line above, then a single tile.
        rows = numbered(100, 100 + columns) + rows;
        m_screen->set(list(rows, QStringLiteral("grid")));
        frame();
        QCOMPARE(top(), before);
        rows.prepend(row(QStringLiteral("single")));
        m_screen->set(list(rows, QStringLiteral("grid")));
        frame();
        QCOMPARE(top().second, before.second);
        QCOMPARE(top().first, QStringLiteral("r%1").arg(3 * columns - 1));
    }

    void newScreenOrSearchStartsAtTheTop()
    {
        scrollTo(900);
        QVariantMap other = list(numbered(0, 30));
        other.insert(QStringLiteral("query"), QStringLiteral("x"));
        m_screen->set(other);
        frame();
        QCOMPARE(top(), std::make_pair(QStringLiteral("r0"), 0.0));
        scrollTo(900);
        FakeScreen second;
        second.content = other;
        m_window->rootObject()->setProperty("screen", QVariant::fromValue<QObject *>(&second));
        frame();
        QCOMPARE(top(), std::make_pair(QStringLiteral("r0"), 0.0));
        m_window->rootObject()->setProperty("screen", QVariant::fromValue<QObject *>(m_screen));
    }

    /// The rows on the display follow the finger, and only the finger, while
    /// the application sends new content with every step; none of them is
    /// made anew.
    void smoothDrag_data()
    {
        QTest::addColumn<QString>("layout");
        QTest::addColumn<bool>("shifts");
        QTest::newRow("values") << "list" << false;
        QTest::newRow("rows above, higher rows") << "list" << true;
        QTest::newRow("grid, values") << "grid" << false;
        QTest::newRow("grid, tiles above") << "grid" << true;
    }
    void smoothDrag()
    {
        QFETCH(QString, layout);
        QFETCH(bool, shifts);
        const int rowsNow = 60;
        auto content = [&](int step) {
            QStringList text{QString::number(step)};
            if (shifts && layout == QLatin1String("list"))
                text << QStringLiteral("b") << QStringLiteral("c");
            return list((shifts ? numbered(100, 100 + step) : QVariantList()) + numbered(0, rowsNow + step, text), layout);
        };
        m_screen->set(list(numbered(0, rowsNow, {QStringLiteral("-")}), layout));
        frame();
        scrollTo(900);
        QQuickItem *view = find("QQuickListView");
        view->setProperty("maximumFlickVelocity", 0);
        auto seen = [&] {
            QHash<QQuickItem *, std::pair<QVariant, qreal>> out;
            const auto lines = view->property("contentItem").value<QQuickItem *>()->childItems();
            for (QQuickItem *i : lines) {
                const qreal y = i->y() - view->property("contentY").toReal();
                if (!i->property("entry").isValid() || !i->isVisible() || y + i->height() < 0 || y > view->height())
                    continue;
                const QVariantMap e = i->property("entry").toMap();
                const QVariantMap r = e.contains(QStringLiteral("row")) ? e.value(QStringLiteral("row")).toMap() : e.value(QStringLiteral("tiles")).toList().value(0).toMap();
                out.insert(i, {r.value(QStringLiteral("id")), y});
            }
            return out;
        };
        int y = 440;
        QTest::mousePress(m_window, Qt::LeftButton, {}, {300, y});
        for (; y > 400; y -= 10)
            QTest::mouseMove(m_window, {300, y}, 5);
        QTest::mouseMove(m_window, {300, y}, 5);
        QVERIFY(view->property("dragging").toBool());
        for (int step = 1; step <= 30; ++step) {
            const auto before = seen();
            // Down and up again.
            const int by = step <= 20 ? -9 : 9;
            y += by;
            QTest::mouseMove(m_window, {300, y}, 5);
            m_screen->set(content(step));
            if (step % 3 == 0)
                frame();
            const auto now = seen();
            int same = 0;
            for (auto it = now.cbegin(); it != now.cend(); ++it) {
                const auto was = before.constFind(it.key());
                if (was == before.cend() || was->first != it->first)
                    continue;
                ++same;
                QVERIFY2(qAbs(it->second - was->second - by) < 1.01, qPrintable(QStringLiteral("step %1: %2 moved %3").arg(step).arg(it->first.toString()).arg(it->second - was->second)));
            }
            // All but the one that left at the edge are the same items.
            QVERIFY2(same >= before.size() - 1, qPrintable(QStringLiteral("step %1: %2 of %3").arg(step).arg(same).arg(before.size())));
        }
        const auto before = top();
        QTest::mouseRelease(m_window, Qt::LeftButton, {}, {300, y});
        QTRY_VERIFY(!view->property("moving").toBool());
        frame();
        // What waited is there, the place is the same.
        if (layout == QLatin1String("list")) {
            QCOMPARE(view->property("count").toInt(), rowsNow + 30 + (shifts ? 30 : 0));
            QCOMPARE(top().first, before.first);
        }
        QVERIFY(qAbs(top().second - before.second) < 1.01);
    }

    /// Held still: nothing shifts below the finger.
    void nothingShiftsUnderTheFinger()
    {
        QQuickItem *view = find("QQuickListView");
        scrollTo(900);
        const auto before = top();
        QTest::mousePress(m_window, Qt::LeftButton, {}, {300, 400});
        m_screen->set(list(numbered(100, 110) + numbered(0, 30)));
        QCOMPARE(view->property("count").toInt(), 30);
        QTest::mouseRelease(m_window, Qt::LeftButton, {}, {300, 400});
        QTRY_COMPARE(view->property("count").toInt(), 40);
        QCOMPARE(top(), before);
    }

    /// Flicked as fast as it goes, with an application that takes 100 ms
    /// for a page: the end of what is there never comes into view.
    void endIsNeverReached()
    {
        int rows = 50;
        bool busy = false;
        auto content = [&] {
            QVariantMap c = list(numbered(0, rows));
            c.insert(QStringLiteral("paged"), QVariantMap{{QStringLiteral("list"), QStringLiteral("all")}});
            return c;
        };
        m_screen->fetch = [&] {
            if (busy)
                return;
            busy = true;
            QTimer::singleShot(100, m_screen, [&] {
                busy = false;
                rows += 50;
                m_screen->set(content());
            });
        };
        m_screen->set(content());
        frame();
        QQuickItem *view = find("QQuickListView");
        int ends = 0;
        const auto counting = connect(view, SIGNAL(atYEndChanged()), &m_ends, SLOT(start()));
        connect(&m_ends, &QTimer::timeout, m_screen, [&] { ++ends; });
        QElapsedTimer t;
        t.start();
        while (t.elapsed() < 2500) {
            QMetaObject::invokeMethod(view, "flick", Q_ARG(qreal, 0.0), Q_ARG(qreal, -view->property("maximumFlickVelocity").toReal()));
            QTest::qWait(100);
        }
        disconnect(counting);
        QMetaObject::invokeMethod(view, "cancelFlick");
        m_screen->fetch = nullptr;
        QTest::qWait(150);
        QCOMPARE(ends, 0);
        QVERIFY(view->property("contentY").toReal() > 50 * 104);
    }

    /// New content for a thousand rows, and scrolling past them, within a
    /// small part of a picture: weak processors take many times as long.
    void quickEnough()
    {
        QVariantList rows = numbered(0, 1000, {QStringLiteral("a"), QStringLiteral("b")});
        m_screen->set(list(rows));
        frame();
        QQuickItem *view = find("QQuickListView");
        scrollTo(1500);
        qint64 update = std::numeric_limits<qint64>::max();
        for (int i = 0; i < 10; ++i) {
            rows[16] = row(QStringLiteral("r16"), {QString::number(i), QStringLiteral("b")});
            const QVariantMap c = list(rows);
            QElapsedTimer t;
            t.start();
            m_screen->set(c);
            update = qMin(update, t.nsecsElapsed() / 1000);
        }
        // Warm: the items of rows that left are used again.
        scrollTo(5000);
        scrollTo(9000);
        const auto lines = view->property("contentItem").value<QQuickItem *>()->childItems();
        const QSet<QQuickItem *> before(lines.cbegin(), lines.cend());
        QElapsedTimer t;
        t.start();
        for (int i = 0; i < 200; ++i) {
            view->setProperty("contentY", 9000.0 + i * 60);
            QMetaObject::invokeMethod(view, "forceLayout");
        }
        const qint64 step = t.nsecsElapsed() / 1000 / 200;
        const auto after = view->property("contentItem").value<QQuickItem *>()->childItems();
        int made = 0;
        for (QQuickItem *i : after)
            made += !before.contains(i);
        qInfo() << "update" << update << "us, scrolling by half a row" << step << "us, items made" << made;
        QVERIFY(made <= 4);
        QVERIFY(update < 8000);
        QVERIFY(step < 4000);
    }

    void pagesComeDuringADrag()
    {
        QQuickItem *view = find("QQuickListView");
        QTest::mousePress(m_window, Qt::LeftButton, {}, {300, 400});
        for (int y = 390; y > 300; y -= 10)
            QTest::mouseMove(m_window, {300, y}, 10);
        QVERIFY(view->property("moving").toBool());
        m_screen->set(list(numbered(0, 60)));
        QCOMPARE(view->property("count").toInt(), 60);
        QTest::mouseRelease(m_window, Qt::LeftButton, {}, {300, 300});
    }

    /// Every row to every place, a little before and a little after the
    /// middle of the next one, and far past the fixed rows at both ends.
    void dropPlaces_data()
    {
        QTest::addColumn<int>("from");
        for (int from = 0; from < 4; ++from)
            QTest::addRow("row %d", from) << from;
    }
    void dropPlaces()
    {
        QFETCH(int, from);
        m_window->resize(800, 1100);
        const QVariantList top{row(QStringLiteral("top"))}, end{row(QStringLiteral("end"))};
        movable(4, [&](const QStringList &order) { return movableList(order, top, end); });
        const QStringList start = m_screen->order;
        const qreal h = line(start[0])->height();
        for (const qreal by : {-6.0, -3.45, -2.55, -2.45, -1.55, -1.45, -0.55, -0.45, 0.0, 0.45, 0.55, 1.45, 1.55, 2.45, 2.55, 3.45, 6.0}) {
            const QByteArray what = QByteArray::number(from) + " by " + QByteArray::number(by);
            m_screen->order = start;
            m_screen->moves.clear();
            m_screen->show();
            frame();
            QStringList wanted = start;
            const int to = qBound(0, from + (by < 0 ? -1 : 1) * int(qAbs(by) + 0.5), 3);
            wanted.move(from, to);
            QPoint p = handle(start[from]);
            QVERIFY2(!p.isNull(), what);
            press(p);
            drag(p, by * h);
            release(p);
            // It slides into its place and never leaves it again.
            const QStringList all = QStringList{QStringLiteral("top")} + wanted + QStringList{QStringLiteral("end")};
            QElapsedTimer t;
            t.start();
            const qreal place = topOf(QStringLiteral("top")) + h * (to + 1);
            qreal away = 1e6;
            while (t.elapsed() < 160) {
                const qreal now = qAbs(topOf(start[from]) - place);
                QVERIFY2(now <= away + 1, what + ": away from its place again by " + QByteArray::number(now - away));
                away = now;
                QTest::qWait(8);
            }
            QVERIFY2(away < 1, what);
            answered();
            QCOMPARE(seenRows(), all);
            QCOMPARE(m_screen->order, wanted);
            QCOMPARE(m_screen->moves, to == from ? QStringList() : QStringList{QStringLiteral("move:%1>%2").arg(start[from], to == 3 ? QStringLiteral("end") : wanted[to + 1])});
        }
    }

    /// Also at its very edge the row is taken, and the list does not scroll.
    void takenAtTheEdge()
    {
        movable(20);
        const qreal h = line(QStringLiteral("r1"))->height();
        for (const qreal at : {-0.48, -0.44, 0.44, 0.48}) {
            QPoint p = handle(QStringLiteral("r1"));
            p.ry() += qRound(at * h);
            press(p);
            drag(p, 20);
            QVERIFY2(templateList()->property("moving").toBool(), qPrintable(QString::number(at)));
            release(p);
            QTest::qWait(160);
            QCOMPARE(find("QQuickListView")->property("contentY").toReal(), 0.0);
        }
    }

    /// Rows of different heights: the others make exactly the room it needs.
    void dropHeights()
    {
        m_window->resize(800, 1100);
        movable(5, [](const QStringList &order) {
            QVariantList rows;
            for (const QString &id : order)
                rows << movableRow(id, QStringList(id == QLatin1String("r1") || id == QLatin1String("r4") ? 4 : 1, QStringLiteral("x")));
            QVariantMap c = list(rows);
            c.insert(QStringLiteral("move"), QStringLiteral("move"));
            return c;
        });
        QVERIFY(line(QStringLiteral("r1"))->height() > line(QStringLiteral("r0"))->height() + 20);
        const qreal start = topOf(QStringLiteral("r0"));
        for (const auto &[id, by] : {std::pair{"r1", 180}, {"r0", 260}, {"r4", -400}, {"r2", 500}, {"r1", -300}, {"r3", 90}}) {
            QPoint p = handle(QLatin1String(id));
            press(p);
            drag(p, by);
            QTest::qWait(160);
            release(p);
            QTest::qWait(170);
            // Row after row without a gap.
            qreal y = start;
            const QStringList rows = seenRows();
            QCOMPARE(rows.size(), 5);
            for (const QString &r : rows) {
                QVERIFY2(qAbs(topOf(r) - y) < 1, qPrintable(QStringLiteral("%1 after %2: ").arg(r, QLatin1String(id)) + places()));
                y += line(r)->height();
            }
            answered();
            QCOMPARE(seenRows(), rows);
            QCOMPARE(m_screen->order, rows);
        }
    }

    /// One after the other, before the application has answered and while
    /// the row before is still sliding.
    void quickMoves_data()
    {
        QTest::addColumn<int>("pause");
        QTest::newRow("while it slides") << 0;
        QTest::newRow("before the answer") << 150;
    }
    void quickMoves()
    {
        QFETCH(int, pause);
        m_window->resize(800, 1100);
        movable(5);
        m_screen->takes = 400;
        const qreal h = line(QStringLiteral("r0"))->height();
        QStringList wanted = m_screen->order;
        for (const auto &[from, to] : {std::pair{0, 2}, {4, 0}, {1, 3}, {2, 1}, {3, 4}, {0, 4}}) {
            const QString id = wanted[from];
            QPoint p = handle(id);
            press(p);
            drag(p, (to - from) * h * 1.02, 3);
            release(p);
            wanted.move(from, to);
            QTest::qWait(pause);
            if (pause > 0)
                QVERIFY2(seenRows() == wanted, qPrintable(places()));
        }
        // While they slide one covers the other: the one on top is taken.
        if (pause > 0)
            QCOMPARE(m_screen->moves.size(), 6);
        QTest::qWait(150);
        if (pause == 0) {
            QVERIFY(m_screen->moves.size() >= 4);
            wanted = seenRows();
            QCOMPARE(wanted.size(), 5);
        }
        QElapsedTimer t;
        t.start();
        while (t.elapsed() < 600) {
            QCOMPARE(seenRows(), wanted);
            QTest::qWait(10);
        }
        QCOMPARE(m_screen->order, wanted);
    }

    /// A long list as of a player: the row stays under the finger while the
    /// list scrolls on at the edge, far beyond what is built, and pages come.
    void movesFarInALongList()
    {
        int loaded = 50;
        movable(200, [&loaded](const QStringList &order) {
            QVariantMap c = movableList(order.mid(0, loaded));
            c.insert(QStringLiteral("paged"), QVariantMap{{QStringLiteral("list"), QStringLiteral("all")}, {QStringLiteral("end"), loaded >= order.size()}});
            return c;
        });
        m_screen->fetch = [&] {
            if (loaded >= 200)
                return;
            QTimer::singleShot(30, m_screen, [&] {
                loaded = qMin(200, loaded + 50);
                m_screen->show();
            });
        };
        QQuickItem *view = find("QQuickListView");
        QPoint p = handle(QStringLiteral("r1"));
        const int middle = p.y();
        press(p);
        drag(p, 470 - middle);
        QElapsedTimer t;
        t.start();
        while (!line(QStringLiteral("r120")) && t.elapsed() < 30000) {
            QTest::qWait(16);
            QVERIFY(line(QStringLiteral("r1")));
        }
        QVERIFY(line(QStringLiteral("r120")));
        // Away from the edge it stops.
        drag(p, 200 - p.y());
        frame();
        const qreal y = view->property("contentY").toReal();
        QTest::qWait(100);
        QCOMPARE(view->property("contentY").toReal(), y);
        const qreal h = line(QStringLiteral("r120"))->height();
        QVERIFY2(qAbs(topOf(QStringLiteral("r1")) + h / 2 - p.y()) < 3, qPrintable(QStringLiteral("%1 %2 %3").arg(topOf(QStringLiteral("r1"))).arg(h).arg(p.y())));
        release(p);
        QTRY_COMPARE(m_screen->moves.size(), 1);
        QStringList wanted = m_screen->order;
        const QStringList seen = seenRows();
        const qsizetype at = seen.indexOf(QStringLiteral("r1"));
        QVERIFY2(at > 0 && at + 1 < seen.size(), qPrintable(seen.join(QLatin1Char(' ')) + m_screen->moves.first()+places()));
        QCOMPARE(m_screen->moves.first(), QStringLiteral("move:r1>") + seen[at + 1]);
        wanted.removeOne(QStringLiteral("r1"));
        wanted.insert(wanted.indexOf(seen[at + 1]), QStringLiteral("r1"));
        QVERIFY(partOf(seen, wanted));
        answered();
        QTest::qWait(50);
        QCOMPARE(m_screen->order, wanted);
        QCOMPARE(seenRows(), seen);
        QVERIFY(qAbs(view->property("contentY").toReal() - y) < 1);
        // And all the way back up.
        p = handle(QStringLiteral("r1"));
        press(p);
        drag(p, 5 - p.y());
        t.restart();
        while (view->property("contentY").toReal() > view->property("originY").toReal() && t.elapsed() < 30000)
            QTest::qWait(16);
        release(p);
        QTRY_COMPARE(m_screen->moves.size(), 2);
        QCOMPARE(m_screen->moves.last(), QStringLiteral("move:r1>r0"));
        answered();
        QTRY_COMPARE(seenRows().first(), QStringLiteral("r1"));
        QCOMPARE(view->property("currentIndex").toInt(), -1);
    }

    /// The last row that is there is not the last one of the list: "to the
    /// end" would be wrong.
    void notBehindTheLastLoaded()
    {
        m_window->resize(800, 1100);
        movable(4, [](const QStringList &order) {
            QVariantMap c = movableList(order);
            c.insert(QStringLiteral("paged"), QVariantMap{{QStringLiteral("list"), QStringLiteral("all")}, {QStringLiteral("end"), false}});
            return c;
        });
        QPoint p = handle(QStringLiteral("r0"));
        press(p);
        drag(p, 500);
        release(p);
        QTRY_COMPARE(m_screen->moves, QStringList{QStringLiteral("move:r0>r3")});
    }

    /// All rows as pages, none in the template.
    void onlyPages()
    {
        bool end = false;
        m_screen->order.clear();
        m_screen->made = [&end](const QStringList &order) {
            QVariantMap c = movableList(order);
            c.insert(QStringLiteral("query"), QStringLiteral("pages"));
            c.insert(QStringLiteral("paged"), QVariantMap{{QStringLiteral("list"), QStringLiteral("all")}, {QStringLiteral("end"), end}});
            return c;
        };
        m_screen->more = 0;
        m_screen->show();
        frame();
        QVERIFY(m_screen->more > 0);
        end = true;
        const int asked = m_screen->more;
        m_screen->show();
        frame();
        QCOMPARE(m_screen->more, asked);
    }

    void staysInItsSection()
    {
        m_window->resize(800, 1100);
        movable(4, [](const QStringList &order) {
            QVariantMap c = movableList({});
            c.insert(QStringLiteral("sections"), QVariantList{section({movableRow(order[0]), movableRow(order[1])}, QStringLiteral("A")), section({movableRow(order[2]), movableRow(order[3])}, QStringLiteral("B"))});
            return c;
        });
        QPoint p = handle(QStringLiteral("r0"));
        press(p);
        drag(p, 500);
        QTest::qWait(150);
        QCOMPARE(seenRows(), (QStringList{QStringLiteral("r1"), QStringLiteral("r0"), QStringLiteral("r2"), QStringLiteral("r3")}));
        release(p);
        QTRY_COMPARE(m_screen->moves, QStringList{QStringLiteral("move:r0>")});
    }

    /// The finger is taken away by something else: as before.
    void cancelledMove()
    {
        m_window->resize(800, 1100);
        movable(4);
        QPoint p = handle(QStringLiteral("r0"));
        press(p);
        drag(p, 220);
        QVERIFY(m_window->mouseGrabberItem());
        m_window->mouseGrabberItem()->ungrabMouse();
        release(p);
        QTest::qWait(200);
        QVERIFY(m_screen->moves.isEmpty());
        QCOMPARE(seenRows(), m_screen->order);
        p = handle(QStringLiteral("r0"));
        press(p);
        drag(p, line(QStringLiteral("r0"))->height());
        release(p);
        QTRY_COMPARE(m_screen->moves, QStringList{QStringLiteral("move:r0>r2")});
    }

    /// Another search in the middle of it: nothing hangs, the list scrolls.
    void otherContentWhileMoving_data()
    {
        QTest::addColumn<bool>("sliding");
        QTest::newRow("dragged") << false;
        QTest::newRow("sliding") << true;
    }
    void otherContentWhileMoving()
    {
        QFETCH(bool, sliding);
        movable(20);
        QPoint p = handle(QStringLiteral("r0"));
        press(p);
        drag(p, 150);
        if (sliding)
            release(p);
        QVariantMap other = movableList({QStringLiteral("a"), QStringLiteral("b"), QStringLiteral("c")});
        other.insert(QStringLiteral("query"), QStringLiteral("x"));
        m_screen->set(other);
        QVERIFY(!templateList()->property("moving").toBool());
        if (!sliding)
            release(p);
        QTest::qWait(200);
        QVERIFY(m_screen->moves.isEmpty());
        QVERIFY(find("QQuickListView")->property("interactive").toBool());
        QCOMPARE(seenRows(), (QStringList{QStringLiteral("a"), QStringLiteral("b"), QStringLiteral("c")}));
    }

    /// With the knob; new rows that had to wait come only after it is said
    /// which one was moved.
    void knobAndNewContent()
    {
        m_window->resize(800, 1100);
        QVariantList top;
        movable(4, [&top](const QStringList &order) { return movableList(order, top); });
        Knob knob;
        knob.setWindow(m_window);
        const QPoint h = handle(QStringLiteral("r1"));
        for (int i = 0; i < 20 && !(knob.rect().contains(h) && knob.rect().width() < 200); ++i)
            QTest::keyClick(m_window, Qt::Key_Tab);
        QTest::keyClick(m_window, Qt::Key_Return);
        QVERIFY2(knob.zooming(), qPrintable(QDebug::toString(knob.rect()) + QDebug::toString(h)));
        // Fast, and further than it goes.
        for (int i = 0; i < 7; ++i)
            QTest::keyClick(m_window, Qt::Key_Tab);
        QTest::keyClick(m_window, Qt::Key_Backtab);
        top = {row(QStringLiteral("new"))};
        m_screen->show();
        const QStringList wanted{QStringLiteral("r0"), QStringLiteral("r2"), QStringLiteral("r1"), QStringLiteral("r3")};
        QCOMPARE(m_screen->order.size(), 4);
        QTest::keyClick(m_window, Qt::Key_Return);
        QCOMPARE(m_screen->moves, QStringList{QStringLiteral("move:r1>r3")});
        answered();
        frame();
        QCOMPARE(m_screen->order, wanted);
        QCOMPARE(seenRows(), QStringList{QStringLiteral("new")} + wanted);
    }

    /// Anything in any order: at the end the list shows what the
    /// application has, and nothing is stuck.
    void anyMoves_data()
    {
        QTest::addColumn<uint>("seed");
        for (uint seed = 1; seed <= qMax(6u, qEnvironmentVariable("LISTTEST_SEEDS").toUInt()); ++seed)
            QTest::addRow("%u", seed) << seed;
    }
    void anyMoves()
    {
        QFETCH(uint, seed);
        QRandomGenerator random(seed);
        const bool tall = seed % 2;
        m_window->resize(800, tall ? 1200 : 480);
        int step = 0;
        movable(tall ? 7 : 40, [&](const QStringList &order) {
            QVariantList rows{row(QStringLiteral("top"))};
            for (const QString &id : order)
                rows << movableRow(id, {QString::number(step)});
            QVariantMap c = list(rows);
            c.insert(QStringLiteral("move"), QStringLiteral("move"));
            return c;
        });
        for (step = 1; step <= 25; ++step) {
            m_screen->takes = random.bounded(120);
            m_screen->failing = random.bounded(5) == 0;
            QStringList can;
            for (const QString &id : seenRows())
                if (const QPoint h = handle(id); h.y() > 10 && h.y() < m_window->height() - 10)
                    can << id;
            QVERIFY(!can.isEmpty());
            QPoint p = handle(can[random.bounded(can.size())]);
            press(p);
            const int parts = random.bounded(1, 4);
            for (int i = 0; i < parts; ++i) {
                drag(p, random.bounded(m_window->height()) - p.y(), random.bounded(1, 5));
                if (random.bounded(3) == 0)
                    m_screen->show(); // new values meanwhile
            }
            if (random.bounded(8) == 0 && m_window->mouseGrabberItem())
                m_window->mouseGrabberItem()->ungrabMouse();
            release(p);
            QTest::qWait(random.bounded(3) * 80);
        }
        QTest::qWait(150);
        answered();
        frame();
        const QStringList all = QStringList{QStringLiteral("top")} + m_screen->order;
        QVERIFY2(partOf(seenRows(), all), qPrintable(seenRows().join(QLatin1Char(' ')) + QStringLiteral(" / ") + all.join(QLatin1Char(' '))));
        QVERIFY(m_screen->moves.size() > 5);
        QList<bool> stuck;
        for (const char *p : {"moving", "settling", "dropping", "waiting", "held"})
            stuck << templateList()->property(p).toBool();
        stuck << find("QQuickListView")->property("moving").toBool();
        QCOMPARE(stuck, QList<bool>(6, false));
        // All rows once.
        QStringList sorted = m_screen->order;
        sorted.sort();
        QCOMPARE(sorted.removeDuplicates(), 0);
    }

    void longList()
    {
        auto content = [](int total) {
            QVariantMap c = list({});
            c.insert(QStringLiteral("paged"), QVariantMap{{QStringLiteral("list"), QStringLiteral("all")}, {QStringLiteral("total"), total},
                                                          {QStringLiteral("index"), QVariantList{QVariantMap{{QStringLiteral("title"), QStringLiteral("A")}, {QStringLiteral("offset"), 0}},
                                                                                                 QVariantMap{{QStringLiteral("title"), QStringLiteral("B")}, {QStringLiteral("offset"), 200}}}}});
            return c;
        };
        m_screen->set(content(500));
        frame();
        QQuickItem *view = find("QQuickGridView");
        QVERIFY(view);
        view->setProperty("contentY", 9000);
        frame();
        for (const int total : {500, 501, 499}) {
            m_screen->prefix = QStringLiteral("t%1-").arg(total);
            m_screen->set(content(total));
            Q_EMIT m_screen->itemsChanged(0, total);
            frame();
            QCOMPARE(view->property("contentY").toReal(), 9000.0);
            QCOMPARE(view->property("count").toInt(), total);
            bool found = false;
            const auto cells = view->property("contentItem").value<QQuickItem *>()->childItems();
            for (QQuickItem *c : cells)
                found |= c->property("rowData").toMap().value(QStringLiteral("id")).toString().startsWith(m_screen->prefix);
            QVERIFY(found);
        }
    }
};

QTEST_MAIN(ListTest)
#include "listtest.moc"
