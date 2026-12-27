// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QObject>
#include <QPointer>
#include <QQuickItem>
#include <QRectF>

class QQuickWindow;

/// The user interface with the rotary controller of the car, which turns up
/// as Tab, Shift+Tab, the arrow keys and Enter.
///
/// Turning goes through whatever takes a tap where it can be seen, in the
/// order of the page, and scrolls lists on; pressing taps it, at the place
/// of a finger, so that the pages need to know nothing about it. On the map
/// itself pressing makes the knob zoom, until it is pressed again. A touch
/// ends the selection.
class Knob : public QObject
{
    Q_OBJECT
    /// The selected element, in the coordinates of the window; empty: none.
    Q_PROPERTY(QRectF rect READ rect NOTIFY changed)
    Q_PROPERTY(qreal radius READ radius NOTIFY changed)
    /// Turning zooms the map, or moves what was selected.
    Q_PROPERTY(bool zooming READ zooming NOTIFY changed)
    /// The item that shows the map, or null.
    Q_PROPERTY(QQuickItem *map MEMBER m_map)

public:
    using QObject::QObject;

    void setWindow(QQuickWindow *window);
    QRectF rect() const { return m_rect; }
    qreal radius() const { return m_radius; }
    bool zooming() const { return m_zooming || m_moving; }

Q_SIGNALS:
    void changed();
    void zoom(int steps);

protected:
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    QList<QQuickItem *> targets() const;
    void collect(QQuickItem *item, QList<QQuickItem *> &out) const;
    /// Where a tap reaches the item, in the coordinates of the window.
    bool spot(QQuickItem *item, QPointF *point) const;
    QQuickItem *hit(QQuickItem *item, const QPointF &point) const;
    void turn(int step);
    void press(bool down);
    void select(QQuickItem *item);
    void drop();
    void follow();

    QQuickWindow *m_window = nullptr;
    QPointer<QQuickItem> m_map;
    QPointer<QQuickItem> m_item;
    QRectF m_rect;
    /// Where the selection was last.
    QPointF m_last;
    qreal m_radius = 0;
    bool m_active = false;
    bool m_zooming = false;
    /// The selected element has been taken along and moves with the knob.
    bool m_moving = false;
    bool m_down = false;
    bool m_sending = false;
    QPointF m_point;
};
