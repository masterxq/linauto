// SPDX-License-Identifier: GPL-3.0-or-later
#include "templaterows.h"

#include <QSet>
#include <algorithm>

TemplateRows::TemplateRows(QObject *parent)
    : QAbstractListModel(parent)
{
    connect(this, &TemplateRows::rowsInserted, this, &TemplateRows::countChanged);
    connect(this, &TemplateRows::rowsRemoved, this, &TemplateRows::countChanged);
    connect(this, &TemplateRows::rowsMoved, this, &TemplateRows::countChanged);
    connect(this, &TemplateRows::modelReset, this, &TemplateRows::countChanged);
}

int TemplateRows::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_lines.size());
}

QVariant TemplateRows::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_lines.size() || role != EntryRole)
        return {};
    return m_lines.at(index.row()).entry;
}

QHash<int, QByteArray> TemplateRows::roleNames() const
{
    return {{EntryRole, "entry"}};
}

QList<TemplateRows::Line> TemplateRows::build(const QVariantList &sections, int columns) const
{
    QList<Line> lines;
    // An id used twice names two lines.
    QHash<QString, int> seen;
    auto unique = [&seen](const QString &name) {
        return name + QLatin1Char('#') + QString::number(seen[name]++);
    };
    for (const QVariant &s : sections) {
        const QVariantMap section = s.toMap();
        const QString title = section.value(QStringLiteral("title")).toString();
        const QVariantList rows = section.value(QStringLiteral("rows")).toList();
        if (!title.isEmpty())
            lines << Line{unique(QStringLiteral("title:") + title), {}, {{QStringLiteral("header"), true}, {QStringLiteral("title"), title}}};
        if (columns > 0) {
            for (qsizetype i = 0; i < rows.size(); i += columns) {
                Line line;
                const QVariantList tiles = rows.mid(i, columns);
                for (const QVariant &tile : tiles)
                    line.tiles << unique(tile.toMap().value(QStringLiteral("id")).toString());
                line.entry = {{QStringLiteral("header"), false}, {QStringLiteral("tiles"), tiles}, {QStringLiteral("columns"), int(qMin(rows.size(), qsizetype(columns)))}};
                lines << line;
            }
            continue;
        }
        for (const QVariant &row : rows) {
            const bool separator = !lines.isEmpty() && !lines.last().entry.value(QStringLiteral("header")).toBool();
            lines << Line{unique(QStringLiteral("row:") + row.toMap().value(QStringLiteral("id")).toString()),
                          {},
                          {{QStringLiteral("header"), false}, {QStringLiteral("separator"), separator}, {QStringLiteral("row"), row}}};
        }
    }
    if (columns > 0)
        nameTiles(lines);
    return lines;
}

/// One tile more shifts all after it: a line is still the one that most of
/// its tiles were in.
void TemplateRows::nameTiles(QList<Line> &lines) const
{
    QHash<QString, int> before;
    for (int i = 0; i < m_lines.size(); ++i)
        for (const QString &tile : m_lines.at(i).tiles)
            before.insert(tile, i);
    int last = -1;
    for (Line &line : lines) {
        if (line.tiles.isEmpty())
            continue;
        QMap<int, int> found;
        for (const QString &tile : std::as_const(line.tiles)) {
            const int at = before.value(tile, -1);
            if (at > last)
                ++found[at];
        }
        int best = -1;
        for (auto it = found.cbegin(); it != found.cend(); ++it)
            if (best < 0 || it.value() > found.value(best))
                best = it.key();
        if (best >= 0) {
            last = best;
            line.key = m_lines.at(best).key;
        } else {
            line.key = QStringLiteral("tiles:") + QString::number(++m_serial);
        }
    }
}

void TemplateRows::show(const QVariantList &sections, int columns)
{
    const QList<Line> lines = build(sections, columns);
    QSet<QString> keys;
    for (const Line &line : lines)
        keys.insert(line.key);
    for (int end = int(m_lines.size()) - 1; end >= 0; --end) {
        if (keys.contains(m_lines.at(end).key))
            continue;
        int begin = end;
        while (begin > 0 && !keys.contains(m_lines.at(begin - 1).key))
            --begin;
        beginRemoveRows({}, begin, end);
        m_lines.remove(begin, end - begin + 1);
        endRemoveRows();
        end = begin;
    }
    QSet<QString> have;
    for (const Line &line : std::as_const(m_lines))
        have.insert(line.key);
    for (int i = 0; i < lines.size(); ++i) {
        if (!have.contains(lines.at(i).key)) {
            int end = i;
            while (end + 1 < lines.size() && !have.contains(lines.at(end + 1).key))
                ++end;
            beginInsertRows({}, i, end);
            for (int n = i; n <= end; ++n)
                m_lines.insert(n, lines.at(n));
            endInsertRows();
            i = end;
            continue;
        }
        if (m_lines.at(i).key != lines.at(i).key) {
            int from = i + 1;
            while (m_lines.at(from).key != lines.at(i).key)
                ++from;
            beginMoveRows({}, from, from, {}, i);
            m_lines.move(from, i);
            endMoveRows();
        }
        const bool changed = m_lines.at(i).entry != lines.at(i).entry;
        m_lines[i] = lines.at(i);
        if (changed)
            Q_EMIT dataChanged(index(i), index(i));
    }
}

/// Whether a line can become the other without moving those below it or
/// putting something else under the finger.
bool TemplateRows::sameHeight(const Line &a, const Line &b)
{
    if (!a.tiles.isEmpty() || !b.tiles.isEmpty())
        return a.entry.value(QStringLiteral("columns")) == b.entry.value(QStringLiteral("columns")) && b.tiles.mid(0, a.tiles.size()) == a.tiles;
    auto parts = [](const Line &line) {
        const QVariantMap row = line.entry.value(QStringLiteral("row")).toMap();
        const QVariantMap trailing = row.value(QStringLiteral("trailing")).toMap();
        const bool progress = trailing.value(QStringLiteral("kind")).toString() == QLatin1String("progress") && trailing.value(QStringLiteral("value")).toDouble() > 0;
        return std::make_pair(row.value(QStringLiteral("text")).toList().size(), progress);
    };
    return parts(a) == parts(b);
}

bool TemplateRows::showInPlace(const QVariantList &sections, int columns)
{
    const QList<Line> lines = build(sections, columns);
    QHash<QString, int> places;
    for (int i = 0; i < lines.size(); ++i)
        places.insert(lines.at(i).key, i);
    bool all = true;
    QSet<QString> have;
    for (int i = 0; i < m_lines.size(); ++i) {
        have.insert(m_lines.at(i).key);
        const int place = places.value(m_lines.at(i).key, -1);
        all = all && place == i;
        if (place < 0 || m_lines.at(i).entry == lines.at(place).entry)
            continue;
        if (!sameHeight(m_lines.at(i), lines.at(place))) {
            all = false;
            continue;
        }
        m_lines[i] = lines.at(place);
        Q_EMIT dataChanged(index(i), index(i));
    }
    QList<Line> added;
    const int last = m_lines.isEmpty() ? -1 : places.value(m_lines.last().key, int(lines.size()));
    for (int i = last + 1; i < lines.size(); ++i)
        if (!have.contains(lines.at(i).key))
            added << lines.at(i);
    if (!added.isEmpty()) {
        beginInsertRows({}, int(m_lines.size()), int(m_lines.size() + added.size()) - 1);
        m_lines << added;
        endInsertRows();
    }
    return all && m_lines.size() == lines.size();
}

bool TemplateRows::update(QObject *screen, int columns, bool inPlace)
{
    const QVariantList sections = screen ? screen->property("sections").toList() : QVariantList();
    if (inPlace)
        return showInPlace(sections, columns);
    show(sections, columns);
    return true;
}

void TemplateRows::showPlaces(int count)
{
    const int have = int(m_lines.size());
    if (count > have) {
        beginInsertRows({}, have, count - 1);
        m_lines.resize(count);
        endInsertRows();
    } else if (count < have) {
        beginRemoveRows({}, count, have - 1);
        m_lines.resize(count);
        endRemoveRows();
    }
}

void TemplateRows::clear()
{
    if (m_lines.isEmpty())
        return;
    beginResetModel();
    m_lines.clear();
    endResetModel();
}

QString TemplateRows::key(int line) const
{
    return line >= 0 && line < m_lines.size() ? m_lines.at(line).key : QString();
}

int TemplateRows::indexOf(const QString &key) const
{
    for (int i = 0; i < m_lines.size(); ++i)
        if (m_lines.at(i).key == key)
            return i;
    return -1;
}

void TemplateRows::move(int from, int to)
{
    if (from == to || from < 0 || to < 0 || from >= m_lines.size() || to >= m_lines.size())
        return;
    beginMoveRows({}, from, from, {}, to > from ? to + 1 : to);
    m_lines.move(from, to);
    endMoveRows();
}

QString TemplateRows::row(int line) const
{
    return line >= 0 && line < m_lines.size() ? m_lines.at(line).entry.value(QStringLiteral("row")).toMap().value(QStringLiteral("id")).toString() : QString();
}

QVariantMap TemplateRows::range(int line) const
{
    auto movable = [this](int i) {
        return i >= 0 && i < m_lines.size() && m_lines.at(i).entry.value(QStringLiteral("row")).toMap().value(QStringLiteral("movable")).toBool();
    };
    int first = line;
    int last = line;
    while (movable(first - 1))
        --first;
    while (movable(last + 1))
        ++last;
    return {{QStringLiteral("first"), first}, {QStringLiteral("last"), last}};
}

int TemplateRows::movables(QObject *screen)
{
    int n = 0;
    const QVariantList sections = screen ? screen->property("sections").toList() : QVariantList();
    for (const QVariant &s : sections) {
        const QVariantList rows = s.toMap().value(QStringLiteral("rows")).toList();
        n += int(std::count_if(rows.cbegin(), rows.cend(), [](const QVariant &r) { return r.toMap().contains(QStringLiteral("movable")); }));
    }
    return n;
}
