// SPDX-License-Identifier: LGPL-2.1-or-later
#include "linauto-car/templates.h"

#include <QUrl>

namespace Linauto
{

static const QString K_type = QStringLiteral("type");
static const QString K_title = QStringLiteral("title");
static const QString K_actions = QStringLiteral("actions");

static void append(QVariantMap &m, const QString &key, const QVariant &value)
{
    QVariantList list = m.value(key).toList();
    list << value;
    m.insert(key, list);
}

QVariantMap Privacy::map() const
{
    QVariantMap m;
    if (!sender.isEmpty())
        m.insert(QStringLiteral("sender"), sender);
    if (!publicText.isEmpty())
        m.insert(QStringLiteral("public"), publicText);
    if (sensitive)
        m.insert(QStringLiteral("sensitive"), true);
    return m;
}

QVariantMap completions(const QString &field, const QString &typed, const QList<Completion> &entries)
{
    QVariantList list;
    for (const Completion &c : entries) {
        QVariantMap e{{K_title, c.title}, {QStringLiteral("text"), c.text}};
        if (!c.next.isEmpty())
            e.insert(QStringLiteral("next"), c.next);
        list << e;
    }
    return {{QStringLiteral("field"), field}, {QStringLiteral("for"), typed}, {QStringLiteral("entries"), list}};
}

Image::Image(const QString &id, uint rev, const QString &kind)
{
    m.insert(QStringLiteral("id"), id);
    m.insert(QStringLiteral("rev"), rev);
    m.insert(QStringLiteral("kind"), kind);
}

Image Image::file(const QString &path, const QString &kind)
{
    Image i;
    i.m.insert(QStringLiteral("url"), QUrl::fromLocalFile(path).toString());
    i.m.insert(QStringLiteral("kind"), kind);
    return i;
}

Action::Action(const QString &id, const QString &title)
{
    m.insert(QStringLiteral("id"), id);
    m.insert(K_title, title);
}

Action &Action::input(const QString &field, const QString &prompt, bool confirm, const QString &typing)
{
    QVariantMap in{{QStringLiteral("field"), field}, {QStringLiteral("prompt"), prompt}, {QStringLiteral("confirm"), confirm}};
    if (!typing.isEmpty())
        in.insert(QStringLiteral("typing"), typing);
    return set(QStringLiteral("input"), in);
}

Row::Row(const QString &id, const QString &title)
{
    m.insert(QStringLiteral("id"), id);
    m.insert(K_title, title);
}

Row &Row::addText(const QString &line)
{
    append(m, QStringLiteral("text"), line);
    return *this;
}

Row &Row::addAction(const Action &action)
{
    append(m, K_actions, action.map());
    return *this;
}

Row &Row::trailing(const QString &key, const QVariant &value)
{
    return set(QStringLiteral("trailing"), QVariantMap{{key, value}});
}

Section::Section(const QString &title)
{
    if (!title.isEmpty())
        m.insert(K_title, title);
}

Section &Section::add(const Row &row)
{
    append(m, QStringLiteral("rows"), row.map());
    return *this;
}

ListTemplate::ListTemplate(const QString &title)
    : ListTemplate(QStringLiteral("list"), title)
{
}

ListTemplate::ListTemplate(const QString &type, const QString &title)
{
    m.insert(K_type, type);
    if (!title.isEmpty())
        m.insert(K_title, title);
}

ListTemplate &ListTemplate::add(const Row &row)
{
    append(m, QStringLiteral("rows"), row.map());
    return *this;
}

ListTemplate &ListTemplate::add(const Section &section)
{
    append(m, QStringLiteral("sections"), section.map());
    return *this;
}

ListTemplate &ListTemplate::addAction(const Action &action)
{
    append(m, K_actions, action.map());
    return *this;
}

ListTemplate &ListTemplate::addFloating(const Action &action)
{
    append(m, QStringLiteral("floating"), action.map());
    return *this;
}

ListTemplate &ListTemplate::paged(const QString &list, uint total)
{
    return set(QStringLiteral("paged"), QVariantMap{{QStringLiteral("list"), list}, {QStringLiteral("count"), total}});
}

ListTemplate &ListTemplate::paged(const QString &list, uint total, const QList<IndexEntry> &index)
{
    QVariantList entries;
    for (const IndexEntry &e : index)
        entries << QVariantMap{{K_title, e.title}, {QStringLiteral("offset"), e.offset}};
    return set(QStringLiteral("paged"), QVariantMap{{QStringLiteral("list"), list}, {QStringLiteral("count"), total}, {QStringLiteral("index"), entries}});
}

ListTemplate &ListTemplate::accounts(const QList<Account> &accounts, const QString &current)
{
    QVariantList entries;
    for (const Account &a : accounts)
        entries << a.map();
    return set(QStringLiteral("accounts"), QVariantMap{{QStringLiteral("entries"), entries}, {QStringLiteral("current"), current}});
}

Account::Account(const QString &id, const QString &title)
{
    m.insert(QStringLiteral("id"), id);
    m.insert(K_title, title);
}

MediaBrowseTemplate::MediaBrowseTemplate(const QString &title, bool grid)
    : ListTemplate(QStringLiteral("media-browse"), title)
{
    if (grid)
        m.insert(QStringLiteral("layout"), QStringLiteral("grid"));
}

RouteTemplate::RouteTemplate(const QString &title)
    : ListTemplate(title)
{
    m.insert(QStringLiteral("layout"), QStringLiteral("route"));
}

SearchTemplate::SearchTemplate(const QString &title, const QString &field)
    : ListTemplate(QStringLiteral("search"), title)
{
    m.insert(QStringLiteral("field"), field);
}

GridTemplate::GridTemplate(const QString &title)
{
    m.insert(K_type, QStringLiteral("grid"));
    if (!title.isEmpty())
        m.insert(K_title, title);
}

GridTemplate &GridTemplate::add(const Row &tile)
{
    append(m, QStringLiteral("rows"), tile.map());
    return *this;
}

GridTemplate &GridTemplate::add(const Section &section)
{
    append(m, QStringLiteral("sections"), section.map());
    return *this;
}

GridTemplate &GridTemplate::addAction(const Action &action)
{
    append(m, K_actions, action.map());
    return *this;
}

PaneTemplate::PaneTemplate(const QString &title)
{
    m.insert(K_type, QStringLiteral("pane"));
    if (!title.isEmpty())
        m.insert(K_title, title);
}

PaneTemplate &PaneTemplate::add(const QString &label, const QString &value)
{
    append(m, QStringLiteral("rows"), QVariantMap{{K_title, label}, {QStringLiteral("text"), value}});
    return *this;
}

PaneTemplate &PaneTemplate::addAction(const Action &action)
{
    append(m, K_actions, action.map());
    return *this;
}

MapTemplate::MapTemplate(const QString &title)
{
    m.insert(K_type, QStringLiteral("map"));
    if (!title.isEmpty())
        m.insert(K_title, title);
}

MapTemplate &MapTemplate::trip(const QString &path, const QList<Shortcut> &shortcuts)
{
    QVariantList entries;
    for (const Shortcut &s : shortcuts)
        entries << QVariantMap{{QStringLiteral("id"), s.id}, {K_title, s.title}, {QStringLiteral("icon"), s.icon}, {QStringLiteral("path"), s.path}};
    return set(QStringLiteral("trip"), QVariantMap{{QStringLiteral("path"), path}, {QStringLiteral("shortcuts"), entries}});
}

MapTemplate &MapTemplate::addButton(const Action &action)
{
    append(m, QStringLiteral("buttons"), action.map());
    return *this;
}

MessageTemplate::MessageTemplate(const QString &title, const QString &text, bool longText)
{
    m.insert(K_type, longText ? QStringLiteral("long-message") : QStringLiteral("message"));
    m.insert(K_title, title);
    m.insert(QStringLiteral("text"), text);
}

MessageTemplate &MessageTemplate::addAction(const Action &action)
{
    append(m, K_actions, action.map());
    return *this;
}

TabsTemplate::TabsTemplate()
{
    m.insert(K_type, QStringLiteral("tabs"));
}

TabsTemplate &TabsTemplate::add(const QString &title, const QString &path, const QString &icon)
{
    QVariantMap tab{{K_title, title}, {QStringLiteral("path"), path}};
    if (!icon.isEmpty())
        tab.insert(QStringLiteral("icon"), icon);
    append(m, QStringLiteral("tabs"), tab);
    return *this;
}

Message::Message(const QString &id, const QString &sender, const QString &text, const QDateTime &time, bool mine)
{
    m.insert(QStringLiteral("id"), id);
    m.insert(QStringLiteral("sender"), sender);
    m.insert(QStringLiteral("text"), text);
    m.insert(QStringLiteral("time"), time.toMSecsSinceEpoch());
    m.insert(QStringLiteral("mine"), mine);
}

ConversationTemplate::ConversationTemplate(const QString &id, const QString &title)
{
    m.insert(K_type, QStringLiteral("conversation"));
    m.insert(QStringLiteral("id"), id);
    m.insert(K_title, title);
}

ConversationTemplate &ConversationTemplate::add(const Message &message)
{
    append(m, QStringLiteral("messages"), message.map());
    return *this;
}

ConversationTemplate &ConversationTemplate::addAction(const Action &action)
{
    append(m, K_actions, action.map());
    return *this;
}

namespace Result
{
QVariantMap push(const QString &path)
{
    return {{QStringLiteral("push"), path}};
}

QVariantMap replace(const QString &path)
{
    return {{QStringLiteral("replace"), path}};
}

QVariantMap pop(uint screens)
{
    return {{QStringLiteral("pop"), screens}};
}

QVariantMap invalidate(const QStringList &paths)
{
    return {{QStringLiteral("invalidate"), paths}};
}

QVariantMap toast(const QString &text)
{
    return {{QStringLiteral("toast"), text}};
}

QVariantMap input(const QString &field, const QString &prompt, bool confirm, const QStringList &suggestions, const QString &typing)
{
    QVariantMap in{{QStringLiteral("field"), field}, {QStringLiteral("prompt"), prompt}, {QStringLiteral("confirm"), confirm}};
    if (!suggestions.isEmpty())
        in.insert(QStringLiteral("suggestions"), suggestions);
    if (!typing.isEmpty())
        in.insert(QStringLiteral("typing"), typing);
    return {{QStringLiteral("input"), in}};
}

QVariantMap call(const QString &number)
{
    return {{QStringLiteral("call"), number}};
}

QVariantMap openOnPhone()
{
    return {{QStringLiteral("open-on-phone"), true}};
}

QVariantMap combine(std::initializer_list<QVariantMap> results)
{
    QVariantMap out;
    for (const QVariantMap &r : results)
        out.insert(r);
    return out;
}
}

}
