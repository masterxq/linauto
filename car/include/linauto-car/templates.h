// SPDX-License-Identifier: LGPL-2.1-or-later
#pragma once

#include <QDateTime>
#include <QStringList>
#include <QVariantList>
#include <QVariantMap>

/// Builders for the templates and elements of org.linauto.CarApp1. Each one
/// fills a QVariantMap with the keys described in docs/car-apps/; map()
/// returns it, and every builder converts to QVariant where an element is
/// expected. Nothing here is required: a QVariantMap with the same keys is
/// equivalent.
namespace Linauto
{

namespace detail
{
template<typename Self>
class Builder
{
public:
    QVariantMap map() const { return m; }
    operator QVariantMap() const { return m; }
    operator QVariant() const { return m; }
    /// Any key, also those this builder has no function for.
    Self &set(const QString &key, const QVariant &value)
    {
        m.insert(key, value);
        return static_cast<Self &>(*this);
    }

protected:
    QVariantMap m;
};
}

/// What remains of an element at a stricter visibility setting in the car:
/// sender is shown at "only the sender" (e.g. the name of a chat), publicText
/// replaces the content there (like x-kde-public-summary), sensitive limits
/// the element to "only the sender" whatever the setting. The host applies
/// the setting; the application only separates sender and content.
struct Privacy {
    QString sender;
    QString publicText;
    bool sensitive = false;
    QVariantMap map() const;
};

/// A text that can take the place of the typed one.
struct Completion {
    /// What the button says.
    QString title;
    /// The whole text of the field afterwards; may end with a space.
    QString text;
    /// What is probably typed next: "digits", "letters" or nothing.
    QString next;
};

/// The key "completions" of a template, for its set(): texts that can take
/// the place of typed, the most important first. field and typed are what
/// submitText() got while typing, unchanged; in another field or at another
/// text they cannot be chosen.
QVariantMap completions(const QString &field, const QString &typed, const QList<Completion> &entries);

/// An image: fetched by the host through GetImage(id, size) and kept until
/// rev changes; kind: "avatar", "cover", "photo" or "icon".
class Image : public detail::Builder<Image>
{
public:
    Image(const QString &id, uint rev = 0, const QString &kind = QStringLiteral("photo"));
    /// A local image file instead of GetImage.
    static Image file(const QString &path, const QString &kind = QStringLiteral("photo"));
    Image &aspect(double widthByHeight) { return set(QStringLiteral("aspect"), widthByHeight); }

private:
    Image() = default;
};

/// An action: a button or entry in a menu. kind lets the host place equal
/// things equally and bind car keys to them: "reply", "call", "navigate",
/// "play", "mark-read", "open-on-phone".
class Action : public detail::Builder<Action>
{
public:
    Action(const QString &id, const QString &title);
    Action &icon(const QString &name) { return set(QStringLiteral("icon"), name); }
    /// "primary", "normal" (default) or "destructive".
    Action &style(const QString &style) { return set(QStringLiteral("style"), style); }
    Action &kind(const QString &kind) { return set(QStringLiteral("kind"), kind); }
    Action &enabled(bool on) { return set(QStringLiteral("enabled"), on); }
    /// The host asks for text first and sends it with SubmitText(path,
    /// field, text) instead of calling Activate.
    /// typing: as SearchTemplate::typing().
    Action &input(const QString &field, const QString &prompt, bool confirm = true, const QString &typing = {});
};

/// A row of a list or a tile of a grid.
class Row : public detail::Builder<Row>
{
public:
    Row(const QString &id, const QString &title);
    /// Up to two lines below the title.
    Row &text(const QString &line) { return addText(line); }
    Row &text(const QString &line1, const QString &line2) { return addText(line1).addText(line2); }
    Row &icon(const QString &name) { return set(QStringLiteral("icon"), name); }
    Row &image(const Image &image) { return set(QStringLiteral("image"), image.map()); }
    /// Tapping the row calls Activate(path, action, {row: id}).
    Row &action(const QString &action) { return set(QStringLiteral("action"), action); }
    /// Tapping the row opens the screen at path.
    Row &push(const QString &path) { return set(QStringLiteral("push"), path); }
    /// On wide displays the screen at path is shown beside the list.
    Row &preview(const QString &path) { return set(QStringLiteral("preview"), path); }
    Row &addAction(const Action &action);
    Row &toggle(bool on) { return trailing(QStringLiteral("toggle"), on); }
    Row &radio(bool on) { return trailing(QStringLiteral("radio"), on); }
    Row &badge(const QString &text) { return trailing(QStringLiteral("badge"), text); }
    Row &count(uint n) { return trailing(QStringLiteral("count"), n); }
    Row &progress(double fraction) { return trailing(QStringLiteral("progress"), fraction); }
    Row &time(const QDateTime &time) { return set(QStringLiteral("time"), time.toMSecsSinceEpoch()); }
    Row &privacy(const Privacy &privacy) { return set(QStringLiteral("privacy"), privacy.map()); }
    /// SIM of a message or call by its identifier (ICCID); the host shows its
    /// icon if the phone has several.
    Row &sim(const QString &identifier) { return set(QStringLiteral("sim"), identifier); }
    Row &enabled(bool on) { return set(QStringLiteral("enabled"), on); }
    /// In a RouteTemplate: "start", "stop" or "end" of the way, for the colour
    /// of its icon.
    Row &role(const QString &role) { return set(QStringLiteral("role"), role); }
    /// The user can move the row (ListTemplate::move).
    Row &movable(bool on = true) { return set(QStringLiteral("movable"), on); }
    /// Media trees: the row plays when tapped (Activate) or opens a level.
    Row &playable(bool on = true) { return set(QStringLiteral("playable"), on); }
    Row &browsable(bool on = true) { return set(QStringLiteral("browsable"), on); }

private:
    Row &addText(const QString &line);
    Row &trailing(const QString &key, const QVariant &value);
};

class Section : public detail::Builder<Section>
{
public:
    explicit Section(const QString &title = {});
    Section &add(const Row &row);
};

/// An account whose content a list can show. An empty id stands for all
/// accounts together.
class Account : public detail::Builder<Account>
{
public:
    Account(const QString &id, const QString &title);
    Account &icon(const QString &name) { return set(QStringLiteral("icon"), name); }
    /// What is new in it.
    Account &count(uint n) { return set(QStringLiteral("count"), n); }
};

/// A place to jump to in a long list: a letter and the first row with it.
struct IndexEntry {
    QString title;
    uint offset = 0;
};

/// "list", also "media-browse" and the results of "search".
class ListTemplate : public detail::Builder<ListTemplate>
{
public:
    explicit ListTemplate(const QString &title = {});
    /// Rows without a section heading.
    ListTemplate &add(const Row &row);
    ListTemplate &add(const Section &section);
    /// Up to two actions in the header.
    ListTemplate &addAction(const Action &action);
    /// Up to two actions floating over the list.
    ListTemplate &addFloating(const Action &action);
    /// Text shown while the list is empty.
    ListTemplate &empty(const QString &text) { return set(QStringLiteral("empty"), text); }
    /// More rows than the template holds: the host fetches them with
    /// GetItems(path, list, offset, count). total 0: unknown.
    ListTemplate &paged(const QString &list, uint total = 0);
    /// The same for long lists in the order of the index: the host shows
    /// the letters, jumps to them and fetches only what is seen.
    ListTemplate &paged(const QString &list, uint total, const QList<IndexEntry> &index);
    /// The accounts to choose from and the one this list shows. The host
    /// remembers the choice and sends it with every request (Context
    /// "account"); with fewer than two accounts it shows nothing.
    ListTemplate &accounts(const QList<Account> &accounts, const QString &current);
    /// The user moved a movable row: activate(path, action, {row, before}),
    /// before: the row it stands before now, empty at the end. The host
    /// fetches the template again after the answer.
    ListTemplate &move(const QString &action) { return set(QStringLiteral("move"), action); }

protected:
    ListTemplate(const QString &type, const QString &title);
};

/// A tree of media: rows that are playable or browsable, as a list or as
/// a grid of covers.
class MediaBrowseTemplate : public ListTemplate
{
public:
    explicit MediaBrowseTemplate(const QString &title = {}, bool grid = false);
};

/// The way ahead: rows joined by a line through their icons.
class RouteTemplate : public ListTemplate
{
public:
    explicit RouteTemplate(const QString &title = {});
};

/// A search field with results. The host sends the entered text with
/// SubmitText(path, field, text) and shows the template again.
class SearchTemplate : public ListTemplate
{
public:
    explicit SearchTemplate(const QString &title = {}, const QString &field = QStringLiteral("query"));
    SearchTemplate &query(const QString &text) { set(QStringLiteral("query"), text); return *this; }
    SearchTemplate &hint(const QString &text) { set(QStringLiteral("hint"), text); return *this; }
    /// Name under which submitText() gets the text during pauses in typing;
    /// the first rows of the screen are then shown above the keyboard.
    SearchTemplate &typing(const QString &field) { set(QStringLiteral("typing"), field); return *this; }
};

class GridTemplate : public detail::Builder<GridTemplate>
{
public:
    explicit GridTemplate(const QString &title = {});
    GridTemplate &add(const Row &tile);
    GridTemplate &add(const Section &section);
    GridTemplate &addAction(const Action &action);
    GridTemplate &empty(const QString &text) { return set(QStringLiteral("empty"), text); }
};

/// Up to 8 lines of label and value, an image and up to two buttons.
class PaneTemplate : public detail::Builder<PaneTemplate>
{
public:
    explicit PaneTemplate(const QString &title = {});
    PaneTemplate &add(const QString &label, const QString &value);
    PaneTemplate &image(const Image &image) { return set(QStringLiteral("image"), image.map()); }
    PaneTemplate &addAction(const Action &action);
    PaneTemplate &privacy(const Privacy &privacy) { return set(QStringLiteral("privacy"), privacy.map()); }
};

/// A short message (an icon or image, a title, two lines, two buttons);
/// longText: a long scrolling text ("long-message").
class MessageTemplate : public detail::Builder<MessageTemplate>
{
public:
    MessageTemplate(const QString &title, const QString &text, bool longText = false);
    MessageTemplate &icon(const QString &name) { return set(QStringLiteral("icon"), name); }
    MessageTemplate &image(const Image &image) { return set(QStringLiteral("image"), image.map()); }
    MessageTemplate &loading(bool on = true) { return set(QStringLiteral("loading"), on); }
    MessageTemplate &addAction(const Action &action);
};

/// A button with an icon that opens a screen beside the trip.
struct Shortcut {
    QString id;
    /// Not shown, read out.
    QString title;
    QString icon;
    QString path;
};

/// The first screen of a navigation application: what the host draws over
/// the map (CarAppService::mapSurface). The next manoeuvre and the rest of
/// the trip come from org.linauto.Navigation1.
class MapTemplate : public detail::Builder<MapTemplate>
{
public:
    explicit MapTemplate(const QString &title = {});
    /// Opens the search.
    MapTemplate &search(const Action &action) { return set(QStringLiteral("search"), action.map()); }
    /// Ends the trip.
    MapTemplate &stop(const Action &action) { return set(QStringLiteral("stop"), action.map()); }
    /// Tapping the rest of the trip opens the screen at path, best a
    /// RouteTemplate; it and every other screen then stand in the card of
    /// the trip, below up to five shortcuts. Hosts that can do it name
    /// "trip" in the features of Hello.
    MapTemplate &trip(const QString &path, const QList<Shortcut> &shortcuts = {});
    /// Up to five round buttons with an icon.
    MapTemplate &addButton(const Action &action);
    /// A short state, such as "No position".
    MapTemplate &note(const QString &text) { return set(QStringLiteral("note"), text); }
    /// Where the map comes from.
    MapTemplate &attribution(const QString &text) { return set(QStringLiteral("attribution"), text); }
};

/// Two to four tabs, each the path of a list, grid or pane.
class TabsTemplate : public detail::Builder<TabsTemplate>
{
public:
    TabsTemplate();
    TabsTemplate &add(const QString &title, const QString &path, const QString &icon = {});
    TabsTemplate &current(const QString &path) { return set(QStringLiteral("current"), path); }
};

/// One message of a conversation.
class Message : public detail::Builder<Message>
{
public:
    Message(const QString &id, const QString &sender, const QString &text, const QDateTime &time, bool mine = false);
    /// Placeholder for an attachment ("Photo", "Voice message").
    Message &attachment(const QString &description) { return set(QStringLiteral("attachment"), description); }
    Message &failed(bool on = true) { return set(QStringLiteral("failed"), on); }
    /// SIM an SMS came or went through (ICCID).
    Message &sim(const QString &identifier) { return set(QStringLiteral("sim"), identifier); }
};

/// A conversation: participants, the newest messages, and actions (reply,
/// mark as read, call). Everything in a conversation counts as content
/// except its title, which counts as the sender.
class ConversationTemplate : public detail::Builder<ConversationTemplate>
{
public:
    ConversationTemplate(const QString &id, const QString &title);
    ConversationTemplate &image(const Image &image) { return set(QStringLiteral("image"), image.map()); }
    ConversationTemplate &group(bool on = true) { return set(QStringLiteral("group"), on); }
    ConversationTemplate &add(const Message &message);
    ConversationTemplate &addAction(const Action &action);
    /// SIM a reply goes through (ICCID).
    ConversationTemplate &sim(const QString &identifier) { return set(QStringLiteral("sim"), identifier); }
    ConversationTemplate &unread(uint n) { return set(QStringLiteral("unread"), n); }
    ConversationTemplate &privacy(const Privacy &privacy) { return set(QStringLiteral("privacy"), privacy.map()); }
};

/// Results of Activate and SubmitText; several in one with combine().
namespace Result
{
QVariantMap push(const QString &path);
QVariantMap replace(const QString &path);
QVariantMap pop(uint screens = 1);
QVariantMap invalidate(const QStringList &paths = {});
QVariantMap toast(const QString &text);
/// The host asks for text and calls SubmitText(path, field, text).
QVariantMap input(const QString &field, const QString &prompt, bool confirm = true, const QStringList &suggestions = {}, const QString &typing = {});
/// The host calls the number with the phone function of the car.
QVariantMap call(const QString &number);
/// The host says to continue on the phone.
QVariantMap openOnPhone();
/// One result of several (later keys win), e.g. toast and invalidate.
QVariantMap combine(std::initializer_list<QVariantMap> results);
}

}
