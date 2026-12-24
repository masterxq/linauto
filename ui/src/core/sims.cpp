// SPDX-License-Identifier: GPL-3.0-or-later
#include "sims.h"
#include "simidentities.h"

#include <KLocalizedString>
#include <algorithm>
#include <limits>

Sims::Sims(QObject *parent)
    : QObject(parent)
{
    connect(SimIdentities::instance(), &SimIdentities::changed, this, &Sims::changed);
}

void Sims::set(QList<Sim> sims)
{
    // In the order of the slots, SIMs without a known slot last.
    const auto order = [](const Sim &s) { return s.slot > 0 ? s.slot : std::numeric_limits<int>::max(); };
    std::stable_sort(sims.begin(), sims.end(), [&order](const Sim &a, const Sim &b) { return order(a) < order(b); });
    m_sims = sims;
    Q_EMIT changed();
}

const Sim *Sims::find(const QString &id) const
{
    if (id.isEmpty())
        return nullptr;
    const auto it = std::find_if(m_sims.cbegin(), m_sims.cend(), [&id](const Sim &s) { return s.id == id; });
    return it == m_sims.cend() ? nullptr : &*it;
}

const Sim *Sims::defaultEntry() const
{
    if (const Sim *chosen = find(SimIdentities::instance()->defaultSim()))
        return chosen;
    return m_sims.isEmpty() ? nullptr : &m_sims.first();
}

bool Sims::inserted(const QString &id) const
{
    return find(id) != nullptr;
}

QString Sims::defaultSim() const
{
    const Sim *s = defaultEntry();
    return s ? s->id : QString();
}

QString Sims::usable(const QString &wanted) const
{
    return inserted(wanted) ? wanted : defaultSim();
}

QString Sims::other(const QString &wanted) const
{
    const QString id = usable(wanted);
    for (const Sim &s : m_sims)
        if (s.id != id && !s.id.isEmpty())
            return s.id;
    return id;
}

QString Sims::modemFor(const QString &wanted) const
{
    const Sim *s = find(wanted);
    if (!s)
        s = defaultEntry();
    if (s && s->voice)
        return s->modem;
    for (const Sim &any : m_sims)
        if (any.voice)
            return any.modem;
    return {};
}

QString Sims::simOfModem(const QString &modem) const
{
    for (const Sim &s : m_sims)
        if (s.modem == modem)
            return s.id;
    return {};
}

QVariantMap Sims::shown(const QString &id) const
{
    if (!several() || id.isEmpty())
        return {};
    QString name;
    if (const Sim *s = find(id))
        name = s->slot > 0 ? i18nc("@label name of a SIM card after its slot", "SIM %1", s->slot) : s->operatorName;
    return {{QStringLiteral("icon"), SimIdentities::instance()->icon(id)}, {QStringLiteral("name"), name}};
}
