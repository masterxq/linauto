// SPDX-License-Identifier: GPL-3.0-or-later
#include "cartemplate.h"
#include "dbustypes.h"
#include "host.h"
#include "privacy.h"

#include <KLocalizedString>
#include <QUrl>

#include <algorithm>

namespace CarTemplate
{

QVariantMap Limits::map() const
{
    return {{QStringLiteral("list_rows"), rowsPerPage}, {QStringLiteral("rows"), rows},           {QStringLiteral("grid_items"), rows},
            {QStringLiteral("actions"), rowActions},    {QStringLiteral("tabs"), tabs}, {QStringLiteral("accounts"), accounts},           {QStringLiteral("pane_rows"), paneRows},
            {QStringLiteral("messages"), messages},     {QStringLiteral("stack_depth"), stackDepth}};
}

QStringList supportedTypes()
{
    return {QStringLiteral("list"),    QStringLiteral("grid"),         QStringLiteral("pane"),   QStringLiteral("message"),
            QStringLiteral("long-message"), QStringLiteral("tabs"),    QStringLiteral("search"), QStringLiteral("conversation"),
            QStringLiteral("media-browse"), QStringLiteral("map")};
}

namespace
{

struct Context {
    const Options &o;
    QStringList *warnings;
    void warn(const QString &w) const
    {
        if (warnings && warnings->size() < 200)
            *warnings << w;
    }
};

QString K(const char *s)
{
    return QString::fromLatin1(s);
}

QVariantMap sim(const QVariant &v, const Context &c)
{
    const QString identifier = id(v, 32);
    return identifier.isEmpty() || !c.o.sim ? QVariantMap() : c.o.sim(identifier);
}

bool isFormatting(char32_t c)
{
    // Direction embeddings and overrides change the order of the visible
    // text; isolates (U+2066-2069) are kept.
    return (c >= 0x202A && c <= 0x202E);
}

QString clean(const QVariant &v, int max, bool keepBreaks, const Context *ctx, const QString &what)
{
    if (!v.isValid())
        return {};
    const QString in = v.toString().left(qsizetype(max) * 2 + 2);
    QString out;
    out.reserve(qMin(in.size(), qsizetype(max) + 1));
    bool cut = false;
    for (const char32_t c : QStringView(in).toUcs4()) {
        if (out.size() >= max) {
            cut = true;
            break;
        }
        if (c == U'\n' && keepBreaks) {
            out += QLatin1Char('\n');
        } else if (c < 0x20 || (c >= 0x7f && c < 0xa0) || c == 0x2028 || c == 0x2029) {
            out += QLatin1Char(' ');
        } else if (!isFormatting(c)) {
            out += QString::fromUcs4(&c, 1);
        }
    }
    if (cut) {
        out += QStringLiteral("…");
        if (ctx)
            ctx->warn(QStringLiteral("%1 cut to %2 characters").arg(what).arg(max));
    }
    return keepBreaks ? out.trimmed() : out.simplified();
}

QVariantList list(const QVariant &v)
{
    const QVariant p = DBusTypes::plain(v);
    if (p.metaType().id() == QMetaType::QVariantList)
        return p.toList();
    if (p.metaType().id() == QMetaType::QStringList) {
        QVariantList out;
        for (const QString &s : p.toStringList())
            out << s;
        return out;
    }
    return {};
}

QVariantMap map(const QVariant &v)
{
    const QVariant p = DBusTypes::plain(v);
    return p.metaType().id() == QMetaType::QVariantMap ? p.toMap() : QVariantMap();
}

QString time(const QVariant &v)
{
    bool ok = false;
    const qint64 ms = v.toLongLong(&ok);
    if (!ok || ms <= 0)
        return {};
    return Host::formatTime(QDateTime::fromMSecsSinceEpoch(ms));
}

QVariantMap image(const QVariant &v, const Context &c)
{
    const QVariantMap m = map(v);
    if (m.isEmpty())
        return {};
    QString source;
    const QString url = m.value(K("url")).toString();
    if (!url.isEmpty()) {
        const QUrl u(url);
        if (!u.isLocalFile()) {
            c.warn(QStringLiteral("image url %1 is not a local file").arg(url.left(80)));
            return {};
        }
        source = c.o.imageBase + QStringLiteral("file/") + QString::fromLatin1(u.toLocalFile().toUtf8().toPercentEncoding());
    } else {
        const QString imageId = id(m.value(K("id")), c.o.limits.id);
        if (imageId.isEmpty()) {
            c.warn(QStringLiteral("image without id or url"));
            return {};
        }
        source = c.o.imageBase + QString::number(m.value(K("rev")).toUInt()) + QLatin1Char('/') + QString::fromLatin1(imageId.toUtf8().toPercentEncoding());
    }
    static const QStringList kinds{K("avatar"), K("cover"), K("photo"), K("icon")};
    QString kind = m.value(K("kind")).toString();
    if (!kinds.contains(kind))
        kind = K("photo");
    double aspect = m.value(K("aspect")).toDouble();
    if (!(aspect > 0.2 && aspect < 5))
        aspect = 1;
    return {{K("source"), source}, {K("kind"), kind}, {K("aspect"), aspect}};
}

QString icon(const QVariant &v)
{
    // Names of the icon theme only.
    const QString name = v.toString();
    if (name.size() > 100)
        return {};
    for (const QChar ch : name)
        if (!(ch.isLetterOrNumber() || ch == QLatin1Char('-') || ch == QLatin1Char('_') || ch == QLatin1Char('.')))
            return {};
    return name;
}

QVariantMap action(const QVariant &v, const Context &c)
{
    const QVariantMap m = map(v);
    const QString actionId = id(m.value(K("id")), c.o.limits.id);
    if (actionId.isEmpty()) {
        c.warn(QStringLiteral("action without id"));
        return {};
    }
    static const QStringList styles{K("primary"), K("normal"), K("destructive")};
    static const QStringList kinds{K("reply"), K("call"), K("navigate"), K("play"), K("mark-read"), K("open-on-phone")};
    QVariantMap out{{K("id"), actionId},
                    {K("title"), clean(m.value(K("title")), 60, false, &c, K("action title"))},
                    {K("icon"), icon(m.value(K("icon")))},
                    {K("style"), styles.contains(m.value(K("style")).toString()) ? m.value(K("style")).toString() : K("normal")},
                    {K("kind"), kinds.contains(m.value(K("kind")).toString()) ? m.value(K("kind")).toString() : QString()},
                    {K("enabled"), m.value(K("enabled"), true).toBool()}};
    if (out.value(K("title")).toString().isEmpty() && out.value(K("icon")).toString().isEmpty()) {
        c.warn(QStringLiteral("action %1 without title and icon").arg(actionId));
        return {};
    }
    const QVariantMap input = map(m.value(K("input")));
    if (!input.isEmpty()) {
        const QString field = id(input.value(K("field")), c.o.limits.id);
        if (!field.isEmpty())
            out.insert(K("input"), QVariantMap{{K("field"), field},
                                               {K("prompt"), clean(input.value(K("prompt")), c.o.limits.title, false, &c, K("prompt"))},
                                               {K("confirm"), input.value(K("confirm"), true).toBool()},
                                               {K("typing"), id(input.value(K("typing")), c.o.limits.id)}});
    }
    return out;
}

/// Texts that can take the place of the typed one.
QVariantMap completions(const QVariant &v, const Context &c)
{
    const QVariantMap m = map(v);
    QVariantList entries;
    QStringList seen;
    for (const QVariant &e : list(m.value(K("entries")))) {
        if (entries.size() >= c.o.limits.completions) {
            c.warn(QStringLiteral("more than %1 completions").arg(c.o.limits.completions));
            break;
        }
        const QVariantMap in = map(e);
        // Goes into the field as it is, with a space at its end: whole or not at all.
        const QString text = id(in.value(K("text")), c.o.limits.line);
        const QString plain = clean(text, c.o.limits.line, false, nullptr, {});
        if (plain.isEmpty() || plain != text.simplified() || seen.contains(text)) {
            c.warn(QStringLiteral("completion without a usable text, or twice"));
            continue;
        }
        seen << text;
        const QString title = clean(in.value(K("title")), c.o.limits.title, false, &c, K("completion"));
        const QString next = in.value(K("next")).toString();
        entries << QVariantMap{{K("title"), title.isEmpty() ? plain : title},
                               {K("text"), text},
                               {K("next"), next == QLatin1String("digits") || next == QLatin1String("letters") ? next : QString()}};
    }
    // Only compared with the typed text, never shown.
    return {{K("field"), id(m.value(K("field")), c.o.limits.id)}, {K("for"), m.value(K("for")).toString()}, {K("entries"), entries}};
}

QVariantList actions(const QVariant &v, int max, const Context &c, const QString &where)
{
    QVariantList out;
    const QVariantList in = list(v);
    for (const QVariant &a : in) {
        if (out.size() >= max) {
            c.warn(QStringLiteral("%1: more than %2 actions").arg(where).arg(max));
            break;
        }
        const QVariantMap m = action(a, c);
        if (!m.isEmpty())
            out << m;
    }
    return out;
}

/// Effective level of a private element: the setting, at least "only the
/// sender" for sensitive elements.
int level(const QVariantMap &privacy, int visibility)
{
    if (privacy.value(K("sensitive")).toBool())
        return qMax(visibility, int(CarPrivacy::Sender));
    return visibility;
}

/// Level of a screen the user opened: "only the sender" hides what appears
/// by itself (rows, previews, notices); what the user opens is shown.
int openedLevel(const QVariantMap &privacy, int visibility)
{
    const int lvl = level(privacy, visibility);
    return lvl == CarPrivacy::Sender ? int(CarPrivacy::Full) : lvl;
}

QString hiddenText()
{
    return i18nc("@info content of an application hidden in the car", "Content hidden");
}

/// A row or tile; empty if it must not be shown.
QVariantMap row(const QVariant &v, const Context &c, int *hidden)
{
    const QVariantMap m = map(v);
    const QString rowId = id(m.value(K("id")), c.o.limits.id);
    if (rowId.isEmpty()) {
        c.warn(QStringLiteral("row without id"));
        return {};
    }
    QVariantMap out{{K("id"), rowId}, {K("title"), clean(m.value(K("title")), c.o.limits.title, false, &c, K("row title"))}};
    QStringList texts;
    const QVariant textValue = DBusTypes::plain(m.value(K("text")));
    if (textValue.metaType().id() == QMetaType::QString)
        texts << clean(textValue, c.o.limits.line, false, &c, K("row text"));
    else
        for (const QVariant &t : list(textValue))
            if (texts.size() < 2)
                texts << clean(t, c.o.limits.line, false, &c, K("row text"));
    QVariantMap img = image(m.value(K("image")), c);
    const QString iconName = icon(m.value(K("icon")));
    const QString push = id(m.value(K("push")), c.o.limits.id);
    const QString act = id(m.value(K("action")), c.o.limits.id);
    const QString preview = id(m.value(K("preview")), c.o.limits.id);

    const QVariant privacyValue = m.value(K("privacy"));
    if (privacyValue.isValid()) {
        const QVariantMap privacy = map(privacyValue);
        const int lvl = level(privacy, c.o.visibility);
        if (lvl >= CarPrivacy::Application) {
            ++*hidden;
            return {};
        }
        if (lvl == CarPrivacy::Sender) {
            const QString sender = clean(privacy.value(K("sender")), c.o.limits.title, false, &c, K("privacy sender"));
            if (!sender.isEmpty())
                out.insert(K("title"), sender);
            const QString pub = clean(privacy.value(K("public")), c.o.limits.line, false, &c, K("privacy public"));
            texts = {pub.isEmpty() ? hiddenText() : pub};
            if (img.value(K("kind")).toString() != QLatin1String("avatar"))
                img.clear();
            out.insert(K("reduced"), true);
        }
    }
    out.insert(K("text"), texts);
    out.insert(K("image"), img);
    out.insert(K("icon"), iconName);
    if (!push.isEmpty())
        out.insert(K("push"), push);
    else if (!act.isEmpty())
        out.insert(K("action"), act);
    if (!preview.isEmpty())
        out.insert(K("preview"), preview);
    out.insert(K("actions"), actions(m.value(K("actions")), c.o.limits.rowActions, c, QStringLiteral("row %1").arg(rowId)));
    static const QStringList roles{K("start"), K("stop"), K("end")};
    if (const QString role = m.value(K("role")).toString(); roles.contains(role))
        out.insert(K("role"), role);
    else if (!role.isEmpty())
        c.warn(QStringLiteral("row %1: unknown role \"%2\"").arg(rowId, role.left(40)));
    if (m.value(K("movable")).toBool())
        out.insert(K("movable"), true);
    out.insert(K("enabled"), m.value(K("enabled"), true).toBool());
    out.insert(K("time"), time(m.value(K("time"))));
    out.insert(K("sim"), sim(m.value(K("sim")), c));
    out.insert(K("playable"), m.value(K("playable")).toBool());
    out.insert(K("browsable"), m.value(K("browsable")).toBool() || !push.isEmpty());

    const QVariantMap trailing = map(m.value(K("trailing")));
    QVariantMap t;
    if (trailing.contains(K("toggle")))
        t = {{K("kind"), K("toggle")}, {K("value"), trailing.value(K("toggle")).toBool()}};
    else if (trailing.contains(K("radio")))
        t = {{K("kind"), K("radio")}, {K("value"), trailing.value(K("radio")).toBool()}};
    else if (trailing.contains(K("badge")))
        t = {{K("kind"), K("badge")}, {K("value"), clean(trailing.value(K("badge")), 24, false, &c, K("badge"))}};
    else if (trailing.contains(K("value")))
        t = {{K("kind"), K("value")}, {K("value"), clean(trailing.value(K("value")), 40, false, &c, K("value"))}};
    else if (trailing.contains(K("count")))
        t = {{K("kind"), K("count")}, {K("value"), qMin(trailing.value(K("count")).toUInt(), 9999u)}};
    else if (trailing.contains(K("progress")))
        t = {{K("kind"), K("progress")}, {K("value"), qBound(0.0, trailing.value(K("progress")).toDouble(), 1.0)}};
    out.insert(K("trailing"), t);
    return out;
}

QVariantList rowList(const QVariant &v, const Context &c, int max, int *hidden)
{
    QVariantList out;
    const QVariantList in = list(v);
    for (const QVariant &r : in) {
        if (out.size() >= max) {
            c.warn(QStringLiteral("more than %1 rows").arg(max));
            break;
        }
        const QVariantMap m = row(r, c, hidden);
        if (!m.isEmpty())
            out << m;
    }
    return out;
}

QVariantMap message(const QString &title, const QString &text, const QString &iconName)
{
    return {{K("type"), K("message")}, {K("title"), title}, {K("text"), text}, {K("icon"), iconName}, {K("actions"), QVariantList()}};
}

QVariantMap hiddenScreen()
{
    return message(hiddenText(), i18nc("@info", "The visibility setting of this application hides it in the car."), K("view-hidden"));
}

void lists(const QVariantMap &m, QVariantMap &out, const Context &c)
{
    int hidden = 0;
    int total = 0;
    QVariantList sections;
    const QVariantList rows = list(m.value(K("rows")));
    if (!rows.isEmpty()) {
        const QVariantList r = rowList(rows, c, c.o.limits.rowsPerPage * 4, &hidden);
        total += r.size();
        sections << QVariantMap{{K("title"), QString()}, {K("rows"), r}};
    }
    for (const QVariant &s : list(m.value(K("sections")))) {
        if (sections.size() >= c.o.limits.sections) {
            c.warn(QStringLiteral("more than %1 sections").arg(c.o.limits.sections));
            break;
        }
        const QVariantMap sm = map(s);
        const QVariantList r = rowList(sm.value(K("rows")), c, qMax(0, c.o.limits.rowsPerPage * 4 - total), &hidden);
        total += r.size();
        sections << QVariantMap{{K("title"), clean(sm.value(K("title")), c.o.limits.title, false, &c, K("section title"))}, {K("rows"), r}};
    }
    out.insert(K("sections"), sections);
    out.insert(K("hidden"), hidden);
    out.insert(K("empty"), clean(m.value(K("empty")), c.o.limits.line, false, &c, K("empty text")));
    out.insert(K("actions"), actions(m.value(K("actions")), c.o.limits.headerActions, c, K("header")));
    out.insert(K("floating"), actions(m.value(K("floating")), c.o.limits.floatingActions, c, K("floating")));
    // The accounts the list can show. Their names are content: without them
    // there is nothing to choose.
    const QVariantMap accounts = map(m.value(K("accounts")));
    if (!accounts.isEmpty() && c.o.visibility < CarPrivacy::Application) {
        QVariantList entries;
        QString current;
        int real = 0;
        const QVariant wanted = accounts.value(K("current"));
        for (const QVariant &e : list(accounts.value(K("entries")))) {
            if (entries.size() >= c.o.limits.accounts) {
                c.warn(QStringLiteral("more than %1 accounts").arg(c.o.limits.accounts));
                break;
            }
            const QVariantMap a = map(e);
            // An empty id is the entry for all accounts together.
            const QString accountId = id(a.value(K("id")), c.o.limits.id);
            const QString title = clean(a.value(K("title")), 60, false, &c, K("account title"));
            if (title.isEmpty()) {
                c.warn(QStringLiteral("account without title"));
                continue;
            }
            real += accountId.isEmpty() ? 0 : 1;
            if (entries.isEmpty() || accountId == wanted.toString())
                current = accountId;
            entries << QVariantMap{{K("id"), accountId}, {K("title"), title}, {K("icon"), icon(a.value(K("icon")))}, {K("count"), a.value(K("count")).toUInt()}};
        }
        // One account: nothing to choose.
        if (real > 1)
            out.insert(K("accounts"), QVariantMap{{K("entries"), entries}, {K("current"), current}});
    }
    const QVariantMap paged = map(m.value(K("paged")));
    const QString pagedList = id(paged.value(K("list")), c.o.limits.id);
    if (!pagedList.isEmpty()) {
        // With an index the host jumps in the list and fetches what is
        // shown; such lists may be long.
        QVariantList index;
        const uint count = qMin(paged.value(K("count")).toUInt(), uint(c.o.limits.indexedRows));
        for (const QVariant &e : list(paged.value(K("index")))) {
            const QVariantMap m = map(e);
            const uint offset = m.value(K("offset")).toUInt();
            const QString title = clean(m.value(K("title")), 3, false, &c, K("index title"));
            if (index.size() >= c.o.limits.indexEntries)
                break;
            if (offset < count && !title.isEmpty())
                index << QVariantMap{{K("title"), title}, {K("offset"), offset}};
        }
        if (sections.size() > 1)
            index.clear();
        out.insert(K("paged"), QVariantMap{{K("list"), pagedList}, {K("index"), index}, {K("total"), index.isEmpty() ? qMin(count, uint(c.o.limits.rows)) : count}, {K("loaded"), total + hidden}});
    }
}

QVariantMap conversation(const QVariantMap &m, QVariantMap out, const Context &c)
{
    const QVariantMap privacy = map(m.value(K("privacy")));
    if (openedLevel(privacy, c.o.visibility) >= CarPrivacy::Application)
        return hiddenScreen();
    out.insert(K("id"), clean(m.value(K("id")), c.o.limits.id, false, &c, K("conversation id")));
    out.insert(K("group"), m.value(K("group")).toBool());
    out.insert(K("sim"), sim(m.value(K("sim")), c));
    out.insert(K("unread"), qMin(m.value(K("unread")).toUInt(), 9999u));
    out.insert(K("image"), image(m.value(K("image")), c));
    out.insert(K("actions"), actions(m.value(K("actions")), c.o.limits.conversationActions, c, K("conversation")));
    QVariantList in = list(m.value(K("messages")));
    if (in.size() > c.o.limits.messages) {
        c.warn(QStringLiteral("more than %1 messages: the oldest are left out").arg(c.o.limits.messages));
        in = in.mid(in.size() - c.o.limits.messages);
    }
    int received = 0;
    QVariantList messages;
    for (const QVariant &v : std::as_const(in)) {
        const QVariantMap mm = map(v);
        const bool mine = mm.value(K("mine")).toBool();
        if (!mine)
            ++received;
        messages << QVariantMap{{K("id"), clean(mm.value(K("id")), c.o.limits.id, false, &c, K("message id"))},
                                {K("sender"), mine ? QString() : clean(mm.value(K("sender")), c.o.limits.title, false, &c, K("message sender"))},
                                {K("text"), clean(mm.value(K("text")), c.o.limits.message, true, &c, K("message text"))},
                                {K("attachment"), clean(mm.value(K("attachment")), 60, false, &c, K("attachment"))},
                                {K("time"), time(mm.value(K("time")))},
                                {K("mine"), mine},
                                {K("sim"), sim(mm.value(K("sim")), c)},
                                {K("failed"), mm.value(K("failed")).toBool()}};
    }
    out.insert(K("received"), received);
    out.insert(K("messages"), messages);
    return out;
}

}

QString line(const QVariant &v, int max)
{
    return clean(v, max, false, nullptr, {});
}

QString text(const QVariant &v, int max)
{
    return clean(v, max, true, nullptr, {});
}

QString id(const QVariant &v, int max)
{
    const QVariant p = DBusTypes::plain(v);
    if (p.metaType().id() != QMetaType::QString)
        return {};
    const QString s = p.toString();
    if (s.isEmpty() || s.size() > max)
        return {};
    for (const QChar ch : s)
        if (ch.unicode() < 0x20)
            return {};
    return s;
}

QVariantList places(const QVariantList &before, const QVariantList &entries, int count)
{
    QVariantList left = entries;
    QVariantList out;
    for (int i = 0; i < count; ++i) {
        const QVariant text = before.value(i).toMap().value(K("text"));
        const auto it = std::find_if(left.cbegin(), left.cend(), [&text](const QVariant &e) { return e.toMap().value(K("text")) == text; });
        out << (it == left.cend() ? QVariant(QVariantMap()) : *it);
        if (it != left.cend())
            left.erase(it);
    }
    for (QVariant &place : out)
        if (place.toMap().isEmpty() && !left.isEmpty())
            place = left.takeFirst();
    return out;
}

QVariantMap screen(const QVariant &raw, const Options &options, QStringList *warnings)
{
    const Context c{options, warnings};
    const QVariantMap m = map(raw);
    QString type = m.value(K("type")).toString();
    QVariantMap out{{K("title"), clean(m.value(K("title")), options.limits.title, false, &c, K("title"))}};
    if (m.contains(K("completions")))
        out.insert(K("completions"), completions(m.value(K("completions")), c));
    if (m.contains(K("completions")) && out.value(K("completions")).toMap().value(K("field")).toString().isEmpty())
        c.warn(QStringLiteral("completions without field"));
    if (type == QLatin1String("list") || type == QLatin1String("grid") || type == QLatin1String("media-browse") || type == QLatin1String("search")) {
        QString layout = type == QLatin1String("grid") ? K("grid") : K("list");
        if (type == QLatin1String("media-browse"))
            layout = m.value(K("layout")).toString() == QLatin1String("grid") ? K("grid") : K("list");
        if (type == QLatin1String("list") && m.value(K("layout")).toString() == QLatin1String("route"))
            layout = K("route");
        out.insert(K("type"), type == QLatin1String("search") ? K("search") : K("list"));
        out.insert(K("layout"), layout);
        lists(m, out, c);
        out.insert(K("move"), id(m.value(K("move")), options.limits.id));
        if (type == QLatin1String("search")) {
            out.insert(K("query"), clean(m.value(K("query")), options.limits.line, false, &c, K("query")));
            out.insert(K("hint"), clean(m.value(K("hint")), options.limits.line, false, &c, K("hint")));
            const QString field = id(m.value(K("field")), options.limits.id);
            out.insert(K("field"), field.isEmpty() ? K("query") : field);
            // The field that takes the text while it is typed.
            out.insert(K("typing"), id(m.value(K("typing")), options.limits.id));
            out.insert(K("shortcuts"), actions(m.value(K("shortcuts")), options.limits.shortcuts, c, K("search")));
        }
        return out;
    }
    if (type == QLatin1String("pane")) {
        const QVariant privacyValue = m.value(K("privacy"));
        if (privacyValue.isValid() && openedLevel(map(privacyValue), options.visibility) >= CarPrivacy::Application)
            return hiddenScreen();
        QVariantList rows;
        for (const QVariant &v : list(m.value(K("rows")))) {
            if (rows.size() >= options.limits.paneRows) {
                c.warn(QStringLiteral("pane: more than %1 rows").arg(options.limits.paneRows));
                break;
            }
            const QVariantMap r = map(v);
            rows << QVariantMap{{K("title"), clean(r.value(K("title")), options.limits.title, false, &c, K("pane label"))},
                                {K("text"), clean(r.value(K("text")), options.limits.line, false, &c, K("pane value"))}};
        }
        out.insert(K("image"), image(m.value(K("image")), c));
        out.insert(K("type"), K("pane"));
        out.insert(K("subtitle"), clean(m.value(K("subtitle")), options.limits.line, false, &c, K("subtitle")));
        out.insert(K("rows"), rows);
        out.insert(K("actions"), actions(m.value(K("actions")), options.limits.buttons, c, K("pane")));
        return out;
    }
    if (type == QLatin1String("message") || type == QLatin1String("long-message")) {
        const bool isLong = type == QLatin1String("long-message");
        const QVariant privacyValue = m.value(K("privacy"));
        if (privacyValue.isValid() && openedLevel(map(privacyValue), options.visibility) >= CarPrivacy::Application)
            return hiddenScreen();
        out.insert(K("type"), type);
        out.insert(K("text"), clean(m.value(K("text")), isLong ? options.limits.longText : options.limits.message, true, &c, K("text")));
        out.insert(K("icon"), icon(m.value(K("icon"))));
        out.insert(K("image"), image(m.value(K("image")), c));
        out.insert(K("loading"), m.value(K("loading")).toBool());
        out.insert(K("actions"), actions(m.value(K("actions")), options.limits.buttons, c, K("message")));
        return out;
    }
    if (type == QLatin1String("tabs")) {
        QVariantList tabs;
        int current = 0;
        const QString currentPath = m.value(K("current")).toString();
        for (const QVariant &v : list(m.value(K("tabs")))) {
            if (tabs.size() >= options.limits.tabs) {
                c.warn(QStringLiteral("more than %1 tabs").arg(options.limits.tabs));
                break;
            }
            const QVariantMap t = map(v);
            const QString path = id(t.value(K("path")), options.limits.id);
            if (path.isEmpty()) {
                c.warn(QStringLiteral("tab without path"));
                continue;
            }
            if (path == currentPath)
                current = tabs.size();
            tabs << QVariantMap{{K("title"), clean(t.value(K("title")), 40, false, &c, K("tab title"))}, {K("path"), path}, {K("icon"), icon(t.value(K("icon")))}};
        }
        if (tabs.isEmpty())
            return message(i18nc("@title", "Nothing to show"), QString(), K("dialog-warning"));
        out.insert(K("type"), K("tabs"));
        out.insert(K("tabs"), tabs);
        out.insert(K("current"), current);
        return out;
    }
    if (type == QLatin1String("conversation")) {
        out.insert(K("type"), K("conversation"));
        return conversation(m, out, c);
    }
    if (type == QLatin1String("map")) {
        // The map itself is a surface of the application; here is what the
        // host draws over it.
        out.insert(K("type"), K("map"));
        if (const QVariantMap trip = map(m.value(K("trip"))); !trip.isEmpty()) {
            const QString path = id(trip.value(K("path")), options.limits.id);
            QVariantList shortcuts;
            for (const QVariant &v : list(trip.value(K("shortcuts")))) {
                if (shortcuts.size() >= options.limits.shortcuts) {
                    c.warn(QStringLiteral("more than %1 shortcuts of the trip").arg(options.limits.shortcuts));
                    break;
                }
                const QVariantMap s = map(v);
                const QString to = id(s.value(K("path")), options.limits.id);
                const QString symbol = icon(s.value(K("icon")));
                if (to.isEmpty() || symbol.isEmpty()) {
                    c.warn(QStringLiteral("shortcut of the trip without path or icon"));
                    continue;
                }
                shortcuts << QVariantMap{{K("id"), id(s.value(K("id")), options.limits.id)},
                                         {K("title"), clean(s.value(K("title")), 60, false, &c, K("shortcut title"))},
                                         {K("icon"), symbol},
                                         {K("path"), to}};
            }
            if (path.isEmpty())
                c.warn(QStringLiteral("trip without path"));
            else
                out.insert(K("trip"), QVariantMap{{K("path"), path}, {K("shortcuts"), shortcuts}});
        }
        for (const QString &single : {K("search"), K("stop")})
            if (const QVariantMap a = map(m.value(single)); !a.isEmpty())
                out.insert(single, action(a, c));
        out.insert(K("buttons"), actions(m.value(K("buttons")), options.limits.mapButtons, c, K("map")));
        out.insert(K("note"), clean(m.value(K("note")), 120, false, &c, K("note")));
        if (const QVariantMap alert = map(m.value(K("alert"))); !alert.isEmpty())
            out.insert(K("alert"), QVariantMap{{K("icon"), icon(alert.value(K("icon")))},
                                               {K("title"), clean(alert.value(K("title")), 60, false, &c, K("alert title"))},
                                               {K("text"), clean(alert.value(K("text")), options.limits.line, false, &c, K("alert text"))},
                                               {K("actions"), actions(alert.value(K("actions")), options.limits.buttons, c, K("alert"))}});
        out.insert(K("attribution"), clean(m.value(K("attribution")), 120, false, &c, K("attribution")));
        return out;
    }
    c.warn(QStringLiteral("unknown template type \"%1\"").arg(type.left(40)));
    return message(i18nc("@title", "Not supported"), i18nc("@info", "This screen of the application cannot be shown in the car."), K("dialog-warning"));
}

QVariantList rows(const QVariant &raw, const Options &options, int *hidden, QStringList *warnings)
{
    const Context c{options, warnings};
    int h = 0;
    const QVariantList out = rowList(raw, c, options.limits.rowsPerPage, &h);
    if (hidden)
        *hidden = h;
    return out;
}

QVariantMap result(const QVariant &raw, const Options &options, QStringList *warnings)
{
    const Context c{options, warnings};
    const QVariantMap m = map(raw);
    QVariantMap out;
    const QString push = id(m.value(K("push")), options.limits.id);
    const QString replace = id(m.value(K("replace")), options.limits.id);
    if (!push.isEmpty())
        out.insert(K("push"), push);
    else if (!replace.isEmpty())
        out.insert(K("replace"), replace);
    else if (m.contains(K("pop")))
        out.insert(K("pop"), qBound(1u, m.value(K("pop")).toUInt(), uint(options.limits.stackDepth)));
    if (m.contains(K("invalidate"))) {
        QStringList paths;
        for (const QVariant &p : list(m.value(K("invalidate")))) {
            const QString path = id(p, options.limits.id);
            if (!path.isEmpty() && paths.size() < 32)
                paths << path;
        }
        out.insert(K("invalidate"), paths);
    }
    const QString toast = clean(m.value(K("toast")), options.limits.title, false, &c, K("toast"));
    if (!toast.isEmpty())
        out.insert(K("toast"), toast);
    const QVariantMap input = map(m.value(K("input")));
    const QString field = id(input.value(K("field")), options.limits.id);
    if (!field.isEmpty()) {
        QStringList suggestions;
        for (const QVariant &s : list(input.value(K("suggestions"))))
            if (suggestions.size() < 6)
                suggestions << clean(s, 80, false, &c, K("suggestion"));
        out.insert(K("input"), QVariantMap{{K("field"), field},
                                           {K("prompt"), clean(input.value(K("prompt")), options.limits.title, false, &c, K("prompt"))},
                                           {K("confirm"), input.value(K("confirm"), true).toBool()},
                                           {K("typing"), id(input.value(K("typing")), options.limits.id)},
                                           {K("suggestions"), suggestions}});
    }
    const QString call = clean(m.value(K("call")), 40, false, &c, K("call"));
    if (!call.isEmpty())
        out.insert(K("call"), call);
    if (m.value(K("open-on-phone")).toBool())
        out.insert(K("openOnPhone"), true);
    return out;
}

}
