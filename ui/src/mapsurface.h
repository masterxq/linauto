// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QList>
#include <QObject>
#include <QPointer>
#include <QQuickItem>
#include <QRegion>
#include <functional>

class CarMap;
class QQuickWindow;

/// Where the window of the user interface lets the map through. The page
/// that shows the map names an item for the place where it is seen, and all
/// controls over it; touches beside them go to the map. Looked at with every
/// frame, because the items move with what is around them.
class MapSurface : public QObject
{
    Q_OBJECT
    /// Item whose area shows the map; null: hidden.
    Q_PROPERTY(QQuickItem *hole MEMBER m_hole NOTIFY changed)
    /// Item whose area no control covers for long; the map keeps the
    /// vehicle and routes in it.
    Q_PROPERTY(QQuickItem *free MEMBER m_free NOTIFY changed)
    /// The map is a small picture: a touch belongs to the user interface.
    Q_PROPERTY(bool small MEMBER m_small NOTIFY changed)

public:
    explicit MapSurface(CarMap *map, QObject *parent = nullptr);
    void setWindow(QQuickWindow *window, const std::function<QMargins()> &margins);

    /// An item over the map that takes touches while it is visible.
    Q_INVOKABLE void addControl(QQuickItem *item);

Q_SIGNALS:
    void changed();

private:
    void update();

    CarMap *m_map;
    QPointer<QQuickWindow> m_window;
    std::function<QMargins()> m_margins;
    QQuickItem *m_hole = nullptr;
    QQuickItem *m_free = nullptr;
    bool m_small = false;
    QList<QPointer<QQuickItem>> m_controls;
    QRegion m_mask;
};
