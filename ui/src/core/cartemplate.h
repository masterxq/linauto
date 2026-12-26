// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QStringList>
#include <QVariantMap>

#include <functional>

/// Checks and normalizes what an application sends over org.linauto.CarApp1
/// before anything of it reaches QML: known keys only, plain text of limited
/// length, limited numbers of elements, images as sources of the image
/// provider, and the visibility setting of the application applied to its
/// private elements. Unknown template types become "unsupported".
namespace CarTemplate
{

/// Version of org.linauto.CarApp1 the host implements.
inline constexpr uint ApiMajor = 1;
inline constexpr uint ApiMinor = 1;

struct Limits {
    int rowsPerPage = 50;
    /// Rows a list holds in total, including fetched pages.
    int rows = 1000;
    /// Rows of a list with an index, and entries of the index.
    int indexedRows = 100000;
    int indexEntries = 40;
    int sections = 20;
    int rowActions = 2;
    int headerActions = 2;
    int floatingActions = 2;
    int buttons = 2;
    int mapButtons = 5;
    int shortcuts = 5;
    /// Completions of a typed text, and how many of them are shown.
    int completions = 6;
    int completionPlaces = 3;
    int conversationActions = 4;
    int tabs = 4;
    int accounts = 30;
    int paneRows = 8;
    int messages = 50;
    int stackDepth = 5;
    /// Characters of single-line texts, of message texts and of long texts.
    int line = 300;
    int title = 200;
    int message = 4000;
    int longText = 20000;
    /// Characters of ids and paths; longer ones drop the element.
    int id = 512;
    /// For Hello and the context.
    QVariantMap map() const;
};

struct Options {
    /// CarPrivacy::Visibility for the private elements of the application
    /// (Hidden while "do not disturb" is on).
    int visibility = 1;
    /// Prefix of image sources: <imageBase><rev>/<percent-encoded id>.
    QString imageBase;
    /// What is shown of a SIM (icon, name) from its identifier; empty if
    /// there is only one.
    std::function<QVariantMap(const QString &)> sim;
    Limits limits;
};

/// Template types the host draws.
QStringList supportedTypes();

/// A template for QML. warnings, if given, collects what was dropped or
/// cut (for the checking tool).
QVariantMap screen(const QVariant &raw, const Options &options, QStringList *warnings = nullptr);

/// Rows of a page of a paged list; hidden counts rows the visibility
/// setting removed.
QVariantList rows(const QVariant &raw, const Options &options, int *hidden, QStringList *warnings = nullptr);

/// The completions to show, count places (empty maps: free). What was shown
/// before and is still offered keeps its place, the others follow in order.
QVariantList places(const QVariantList &before, const QVariantList &entries, int count);

/// The result of Activate or SubmitText: push, replace (paths), pop
/// (number), invalidate (paths), toast, input (field, prompt, confirm,
/// typing, suggestions), call, openOnPhone.
QVariantMap result(const QVariant &raw, const Options &options, QStringList *warnings = nullptr);

/// Plain single-line text: no control or direction override characters,
/// at most max characters.
QString line(const QVariant &v, int max);
/// The same with line breaks kept.
QString text(const QVariant &v, int max);

/// A path or id, empty if not usable.
QString id(const QVariant &v, int max);

}
