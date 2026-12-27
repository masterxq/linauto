// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QAbstractListModel>
#include <QStringList>
#include <QVariant>

/// The lines of a template list for a view: section titles, rows, and in a
/// grid lines of tiles. New content of the same screen becomes insertions,
/// moves, removals and changes of single lines, found by the ids of the
/// rows, so that a view keeps its place and its delegates.
class TemplateRows : public QAbstractListModel
{
    Q_OBJECT
    /// After every single change; the count of a view tells only of those
    /// that are left at the end.
    Q_PROPERTY(int count READ count NOTIFY countChanged)

public:
    enum Roles { EntryRole = Qt::UserRole + 1 };


    explicit TemplateRows(QObject *parent = nullptr);
    int count() const { return rowCount(); }
    int rowCount(const QModelIndex &parent = {}) const override;
    /// entry: {header: true, title} or {header: false, separator, row} or
    /// {header: false, tiles, columns}.
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    /// Shows the sections of a checked template; columns: tiles in a line
    /// of a grid, 0 for a list.
    void show(const QVariantList &sections, int columns);
    /// The part of show() that can be done under a finger: new values in
    /// lines that keep their height, and lines added at the end. Returns
    /// whether that was all.
    bool showInPlace(const QVariantList &sections, int columns);
    /// One of them with the sections of a screen, which stay out of
    /// JavaScript: that would copy every row.
    Q_INVOKABLE bool update(QObject *screen, int columns, bool inPlace);
    /// Shows a number of lines without content.
    Q_INVOKABLE void showPlaces(int count);
    Q_INVOKABLE void clear();
    /// Moves a line until the next content says where it is.
    Q_INVOKABLE void move(int from, int to);
    /// Id of the row of a line; empty for others.
    Q_INVOKABLE QString row(int line) const;
    /// Rows of a screen that can be moved.
    Q_INVOKABLE static int movables(QObject *screen);
    /// The lines around one that its row can be moved among: {first, last}.
    Q_INVOKABLE QVariantMap range(int line) const;

    /// Names a line as long as it is there, whatever its position.
    Q_INVOKABLE QString key(int line) const;
    Q_INVOKABLE int indexOf(const QString &key) const;

Q_SIGNALS:
    void countChanged();

private:
    struct Line {
        QString key;
        /// Rows of a line of tiles.
        QStringList tiles;
        QVariantMap entry;
    };
    QList<Line> build(const QVariantList &sections, int columns) const;
    void nameTiles(QList<Line> &lines) const;
    static bool sameHeight(const Line &a, const Line &b);

    QList<Line> m_lines;
    mutable quint64 m_serial = 0;
};
