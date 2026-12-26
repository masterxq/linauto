// SPDX-License-Identifier: GPL-3.0-or-later
#include "mapsurface.h"
#include "carmap.h"

#include <QQuickWindow>

MapSurface::MapSurface(CarMap *map, QObject *parent)
    : QObject(parent)
    , m_map(map)
{
}

void MapSurface::setWindow(QQuickWindow *window, const std::function<QMargins()> &margins)
{
    m_window = window;
    m_margins = margins;
    connect(window, &QQuickWindow::afterAnimating, this, &MapSurface::update);
    connect(this, &MapSurface::changed, window, &QQuickWindow::update);
}

void MapSurface::addControl(QQuickItem *item)
{
    m_controls << item;
}

static QRect area(const QQuickItem *item)
{
    return item && item->isVisible() ? item->mapRectToScene(QRectF(0, 0, item->width(), item->height())).toAlignedRect() : QRect();
}

void MapSurface::update()
{
    const QRect whole(QPoint(0, 0), m_window->size());
    const QRect hole = area(m_hole) & whole;
    QRegion mask(whole);
    if (!hole.isEmpty() && !m_small) {
        mask -= hole;
        m_controls.removeAll(QPointer<QQuickItem>());
        for (const auto &c : std::as_const(m_controls))
            mask += area(c) & whole;
    }
    if (mask != m_mask) {
        m_mask = mask;
        m_window->setMask(mask);
    }
    // The map does not reach into the margins of the picture.
    const QMargins margins = m_margins();
    const QPoint origin(margins.left(), margins.top());
    const QRect free = m_free ? area(m_free) & hole : hole;
    const QRect open = free.isEmpty() ? hole : free;
    QVariantList covered;
    if (!m_small) {
        for (const auto &c : std::as_const(m_controls)) {
            if (const QRect r = (area(c) & open).translated(-origin); !r.isEmpty())
                covered << r.x() << r.y() << r.width() << r.height();
        }
    }
    m_map->place(hole.translated(-origin), open.translated(-origin), m_small, covered);
}
