// SPDX-License-Identifier: GPL-3.0-or-later
#include "knob.h"

#include <QCoreApplication>
#include <QKeyEvent>
#include <QMouseEvent>
#include <QQuickWindow>
#include <algorithm>

static bool takesTaps(const QQuickItem *item)
{
    if (item->inherits("QQuickMouseArea") || item->inherits("QQuickTextInput"))
        return true;
    // Handlers are children of the object they belong to.
    for (const QObject *o : item->children())
        if (o->inherits("QQuickTapHandler") && o->property("enabled").toBool())
            return true;
    return false;
}

static QQuickItem *flickableOf(const QQuickItem *item)
{
    for (QQuickItem *p = item->parentItem(); p; p = p->parentItem())
        if (p->inherits("QQuickFlickable"))
            return p;
    return nullptr;
}

void Knob::setWindow(QQuickWindow *window)
{
    m_window = window;
    window->installEventFilter(this);
    connect(window, &QQuickWindow::afterAnimating, this, &Knob::follow);
}

void Knob::collect(QQuickItem *item, QList<QQuickItem *> &out) const
{
    if (!item->isVisible() || !item->isEnabled() || item->opacity() <= 0)
        return;
    if (item->width() > 1 && item->height() > 1 && (item == m_map || takesTaps(item)))
        out << item;
    QList<QQuickItem *> children = item->childItems();
    // Views create their delegates in any order.
    if (item->parentItem() && item->parentItem()->inherits("QQuickItemView"))
        std::stable_sort(children.begin(), children.end(), [](const QQuickItem *a, const QQuickItem *b) { return a->y() != b->y() ? a->y() < b->y() : a->x() < b->x(); });
    for (QQuickItem *c : std::as_const(children))
        collect(c, out);
}

QList<QQuickItem *> Knob::targets() const
{
    QList<QQuickItem *> all;
    collect(m_window->contentItem(), all);
    return all;
}

/// The topmost item at a point that takes taps.
QQuickItem *Knob::hit(QQuickItem *item, const QPointF &point) const
{
    if (!item->isVisible() || !item->isEnabled() || item->opacity() <= 0)
        return nullptr;
    const bool inside = item->contains(item->mapFromScene(point));
    if (item->clip() && !inside)
        return nullptr;
    QList<QQuickItem *> children = item->childItems();
    std::stable_sort(children.begin(), children.end(), [](const QQuickItem *a, const QQuickItem *b) { return a->z() < b->z(); });
    for (auto c = children.crbegin(); c != children.crend(); ++c)
        if (QQuickItem *found = hit(*c, point))
            return found;
    return inside && (item == m_map || takesTaps(item)) ? item : nullptr;
}

bool Knob::spot(QQuickItem *item, QPointF *point) const
{
    // Buttons on an item, such as those of a row, leave room beside them.
    static constexpr qreal places[][2] = {{0.5, 0.5}, {0.2, 0.5}, {0.8, 0.5}, {0.05, 0.5}, {0.95, 0.5}, {0.5, 0.1}, {0.5, 0.9}};
    const QRectF window(QPointF(0, 0), m_window->size());
    for (const auto &p : places) {
        *point = item->mapToScene(QPointF(item->width() * p[0], item->height() * p[1]));
        if (window.contains(*point) && hit(m_window->contentItem(), *point) == item)
            return true;
    }
    return false;
}

/// Scrolls so that the item can be seen; returns what undoes it.
static QPointF scrollTo(QQuickItem *flickable, const QQuickItem *item)
{
    const QPointF was(flickable->property("contentX").toReal(), flickable->property("contentY").toReal());
    const QRectF r = item->mapRectToItem(flickable, QRectF(0, 0, item->width(), item->height()));
    // Room for a part of the next one.
    const qreal more = qMin(r.height() / 2, flickable->height() / 4);
    if (r.height() < flickable->height()) {
        const qreal origin = flickable->property("originY").toReal();
        const qreal end = origin + qMax(0.0, flickable->property("contentHeight").toReal() - flickable->height());
        if (r.top() < 0)
            flickable->setProperty("contentY", qMax(origin, was.y() + r.top() - more));
        else if (r.bottom() > flickable->height())
            flickable->setProperty("contentY", qMax(origin, qMin(qMax(end, was.y() + r.bottom() - flickable->height()), was.y() + r.bottom() - flickable->height() + more)));
    }
    if (r.width() < flickable->width()) {
        if (r.left() < 0)
            flickable->setProperty("contentX", was.x() + r.left());
        else if (r.right() > flickable->width())
            flickable->setProperty("contentX", was.x() + r.right() - flickable->width());
    }
    return was;
}

void Knob::turn(int step)
{
    if (m_zooming) {
        Q_EMIT zoom(step);
        return;
    }
    if (m_moving && m_item) {
        QMetaObject::invokeMethod(m_item, "knobTurn", Q_ARG(QVariant, step));
        follow();
        return;
    }
    m_moving = false;
    const QList<QQuickItem *> all = targets();
    if (all.isEmpty())
        return;
    QPointF point;
    qsizetype i = m_item ? all.indexOf(m_item) : -1;
    if (!m_active || i < 0) {
        // Where the selection was, or the first one beside it.
        QQuickItem *nearest = nullptr;
        qreal best = 0;
        for (QQuickItem *item : all) {
            if (!spot(item, &point))
                continue;
            const QPointF d = item->mapToScene(QPointF(item->width() / 2, item->height() / 2)) - m_last;
            const qreal distance = QPointF::dotProduct(d, d);
            if (!nearest || distance < best) {
                nearest = item;
                best = distance;
            }
        }
        if (nearest)
            select(nearest);
        return;
    }
    for (qsizetype n = 0; n < all.size(); ++n) {
        i = (i + step + all.size()) % all.size();
        QQuickItem *item = all.at(i);
        QQuickItem *flickable = flickableOf(item);
        const QPointF was = flickable ? scrollTo(flickable, item) : QPointF();
        if (spot(item, &point)) {
            select(item);
            return;
        }
        // Covered: as before.
        if (flickable) {
            flickable->setProperty("contentX", was.x());
            flickable->setProperty("contentY", was.y());
        }
    }
}

/// What was taken along stays where it is now.
void Knob::drop()
{
    if (!m_moving)
        return;
    m_moving = false;
    if (m_item)
        QMetaObject::invokeMethod(m_item, "knobDrop");
    Q_EMIT changed();
}

void Knob::select(QQuickItem *item)
{
    drop();
    m_item = item;
    m_active = item != nullptr;
    if (!item)
        m_zooming = false;
    follow();
    m_window->update();
}

/// The frame stays with the element.
void Knob::follow()
{
    QRectF r;
    if (m_active && m_item && m_item->isVisible())
        r = m_item->mapRectToScene(QRectF(0, 0, m_item->width(), m_item->height()));
    if (r.isEmpty() && m_zooming)
        m_zooming = false;
    if (r.isEmpty())
        drop();
    const qreal radius = m_item && !r.isEmpty() ? m_item->property("radius").toReal() : 0;
    if (r == m_rect && radius == m_radius)
        return;
    if (!r.isEmpty())
        m_last = r.center();
    m_rect = r;
    m_radius = radius;
    Q_EMIT changed();
}

void Knob::press(bool down)
{
    if (down) {
        if (!m_active || !m_item || !spot(m_item, &m_point)) {
            turn(1);
            return;
        }
        if (m_moving) {
            drop();
            return;
        }
        if (m_item->property("knobMoves").toBool()) {
            QVariant taken;
            QMetaObject::invokeMethod(m_item, "knobLift", Q_RETURN_ARG(QVariant, taken));
            m_moving = taken.toBool();
            Q_EMIT changed();
            return;
        }
        if (m_item == m_map) {
            m_zooming = !m_zooming;
            Q_EMIT changed();
            return;
        }
    } else if (!m_down) {
        return;
    }
    m_down = down;
    // Held as long as the knob is: a long press works as with a finger.
    QMouseEvent e(down ? QEvent::MouseButtonPress : QEvent::MouseButtonRelease, m_point, m_point, m_window->mapToGlobal(m_point), Qt::LeftButton,
                  down ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
    m_sending = true;
    QCoreApplication::sendEvent(m_window, &e);
    m_sending = false;
}

bool Knob::eventFilter(QObject *watched, QEvent *event)
{
    if (watched != m_window || m_sending)
        return false;
    switch (event->type()) {
    case QEvent::TouchBegin:
    case QEvent::MouseButtonPress:
        if (m_active)
            select(nullptr);
        return false;
    case QEvent::KeyPress:
    case QEvent::KeyRelease: {
        const auto *key = static_cast<QKeyEvent *>(event);
        const bool down = event->type() == QEvent::KeyPress;
        switch (key->key()) {
        case Qt::Key_Tab:
        case Qt::Key_Down:
        case Qt::Key_Right:
            if (down)
                turn(1);
            return true;
        case Qt::Key_Backtab:
        case Qt::Key_Up:
        case Qt::Key_Left:
            if (down)
                turn(-1);
            return true;
        case Qt::Key_Return:
        case Qt::Key_Enter:
            if (!key->isAutoRepeat())
                press(down);
            return true;
        case Qt::Key_Escape:
            if (!m_zooming && !m_moving)
                return false;
            if (down) {
                drop();
                m_zooming = false;
                Q_EMIT changed();
            }
            return true;
        default:
            return false;
        }
    }
    default:
        return false;
    }
}
