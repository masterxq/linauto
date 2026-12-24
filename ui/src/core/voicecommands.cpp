// SPDX-License-Identifier: GPL-3.0-or-later
#include "voicecommands.h"

#include <KLocalizedString>
#include <QHash>
#include <QMutex>
#include <QRegularExpression>
#include <algorithm>

namespace
{

struct Phrase {
    int kind;
    QString text;
    int number = 0;
};

struct Language {
    QList<Phrase> commands;
    QList<Phrase> choices;
    QList<Phrase> confirmations;
    /// The words before the name; the words after it.
    QRegularExpression callBefore;
    QRegularExpression callAfter;
    QRegularExpression messageBefore;
    QRegularExpression play;
    QStringList playWords;
    /// Words before what to play that are not part of it.
    QRegularExpression playFiller;
    QString call;
    QString message;
};

QList<Phrase> phrases(std::initializer_list<std::pair<int, const char *>> list)
{
    QList<Phrase> out;
    for (const auto &[kind, texts] : list)
        for (const QString &t : QString::fromUtf8(texts).split(u'|'))
            out << Phrase{kind, t};
    return out;
}

void numbers(QList<Phrase> &to, std::initializer_list<const char *> list)
{
    int n = 0;
    for (const char *texts : list) {
        ++n;
        for (const QString &t : QString::fromUtf8(texts).split(u'|'))
            to << Phrase{VoiceChoice::Number, t, n};
    }
}

QRegularExpression words(const char *pattern)
{
    return QRegularExpression(QString::fromUtf8(pattern), QRegularExpression::CaseInsensitiveOption | QRegularExpression::UseUnicodePropertiesOption);
}

const Language &german()
{
    static const Language l = [] {
        Language d;
        d.commands = phrases({{VoiceCommand::Read, "Lies vor|Vorlesen|Nachrichten vorlesen|Lies die Nachricht vor|Lies die Nachrichten vor|Lies meine Nachrichten vor|Neue Nachrichten"},
                              {VoiceCommand::Resume, "Musik weiter|Weiter|Weiterspielen|Musik weiterspielen|Musik an|Spiele Musik|Musik abspielen|Spiele weiter"},
                              {VoiceCommand::Pause, "Pause|Musik Pause|Musik anhalten|Musik aus|Musik stoppen|Stopp"},
                              {VoiceCommand::Next, "Nächster Titel|Nächstes Lied|Nächster Song|Nächstes Stück"},
                              {VoiceCommand::Previous, "Vorheriger Titel|Vorheriges Lied|Voriges Lied|Voriger Titel|Letztes Lied|Zurück"},
                              {VoiceCommand::Help, "Hilfe|Was kann ich sagen"},
                              {VoiceCommand::Cancel, "Abbrechen|Abbruch"}});
        d.choices = phrases({{VoiceChoice::Yes, "Ja|Ja bitte|Genau|Okay|Richtig"},
                             {VoiceChoice::More, "Weiter|Mehr|Weitere|Nächste Seite"},
                             {VoiceChoice::Again, "Nochmal|Noch mal|Noch einmal|Wiederholen"},
                             {VoiceChoice::Cancel, "Abbrechen|Abbruch|Nein|Stopp|Zurück"}});
        // With what short words are often taken for.
        numbers(d.choices, {"Eins|Heinz|Nummer eins|Die Eins|Die erste|Der erste|Erste", "Zwei|Zwo|Nummer zwei|Die Zwei|Die zweite|Der zweite|Zweite", "Drei|Nummer drei|Die Drei|Die dritte|Der dritte|Dritte",
                            "Vier|Wir|Tier|Nummer vier|Die Vier|Die vierte|Der vierte|Vierte", "Fünf|Nummer fünf|Die Fünf|Die fünfte|Der fünfte|Fünfte"});
        d.confirmations = phrases({{VoiceChoice::Send, "Senden|Abschicken|Schicken|Absenden|Ja|Ja senden|Okay"},
                                   {VoiceChoice::Again, "Nochmal|Noch mal|Noch einmal|Neu|Ändern"},
                                   {VoiceChoice::Cancel, "Abbrechen|Abbruch|Nein|Nicht senden|Stopp|Zurück"}});
        d.callBefore = words("^\\s*(bitte\\s+)?(an\\s?ruf\\w*|einrufen|rufe?t?|wähle?)\\b[\\s,.:]*");
        d.callAfter = words("[\\s,.:]+(anrufen|an)\\s*[.!?]*\\s*$");
        d.messageBefore = words("^\\s*(bitte\\s+)?((schrei[bt]e?|sende?|schicke?)\\s+)?((eine|ne)\\s+)?(nachricht|sms)(\\s+an)?\\b[\\s,.:]*|^\\s*(bitte\\s+)?schreibe?\\b[\\s,.:]*");
        d.play = words("^\\s*(bitte\\s+)?spiele?\\b[\\s,.:]*|[\\s,.:]+(ab)?spielen\\s*[.!?]*\\s*$");
        // "Viele" is what "spiele" is taken for most often.
        d.playWords = {QStringLiteral("spiele"), QStringLiteral("spiel"), QStringLiteral("viele")};
        d.playFiller = words("^(mir\\s+)?((das|die|den|ein|etwas|mal)\\s+)?((album|lied|titel|song|musik|band|künstler|playlist)\\s+)?(von\\s+)?");
        d.call = QStringLiteral("Anrufen %1");
        d.message = QStringLiteral("Nachricht an %1");
        return d;
    }();
    return l;
}

const Language &english()
{
    static const Language l = [] {
        Language e;
        e.commands = phrases({{VoiceCommand::Read, "Read messages|Read my messages|Read the message|Read aloud|New messages"},
                              {VoiceCommand::Resume, "Resume music|Resume|Continue|Continue music|Play music|Music on|Play"},
                              {VoiceCommand::Pause, "Pause|Pause music|Stop music|Music off|Stop"},
                              {VoiceCommand::Next, "Next track|Next song|Next title|Skip"},
                              {VoiceCommand::Previous, "Previous track|Previous song|Previous title|Last song"},
                              {VoiceCommand::Help, "Help|What can I say"},
                              {VoiceCommand::Cancel, "Cancel|Never mind"}});
        e.choices = phrases({{VoiceChoice::Yes, "Yes|Yes please|Okay|Right|Correct"},
                             {VoiceChoice::More, "More|Next page|Next"},
                             {VoiceChoice::Again, "Again|Repeat|Try again"},
                             {VoiceChoice::Cancel, "Cancel|No|Stop|Back"}});
        numbers(e.choices, {"One|Number one|The first|First", "Two|Number two|The second|Second", "Three|Number three|The third|Third", "Four|Number four|The fourth|Fourth", "Five|Number five|The fifth|Fifth"});
        e.confirmations = phrases({{VoiceChoice::Send, "Send|Send it|Yes|Yes send|Okay"},
                                   {VoiceChoice::Again, "Again|Try again|Change|Repeat"},
                                   {VoiceChoice::Cancel, "Cancel|No|Do not send|Stop|Back"}});
        e.callBefore = words("^\\s*(please\\s+)?(call|phone|ring|dial)\\b[\\s,.:]*");
        e.callAfter = words("(?!)");
        e.messageBefore = words("^\\s*(please\\s+)?((send|write)\\s+)?((a|an)\\s+)?(message|text|sms)(\\s+to)?\\b[\\s,.:]*");
        e.play = words("^\\s*(please\\s+)?play\\b[\\s,.:]*");
        e.playWords = {QStringLiteral("play")};
        e.playFiller = words("^(me\\s+)?((the|a|some|something)\\s+)?((album|song|track|title|music|band|artist|playlist)\\s+)?(by\\s+)?");
        e.call = QStringLiteral("Call %1");
        e.message = QStringLiteral("Message to %1");
        return e;
    }();
    return l;
}

const Language &words(const QString &language)
{
    return language == QLatin1String("en") ? english() : german();
}

QString plain(const QString &text)
{
    static const QRegularExpression ends(QStringLiteral("^[\\s\\p{P}]+|[\\s\\p{P}]+$"));
    QString t = text.simplified();
    return t.remove(ends);
}

struct Match {
    Phrase phrase;
    double score = 0;
    /// Score of the best phrase with another meaning.
    double other = 0;
};

Match match(const QString &heard, const QList<Phrase> &list, const QString &language)
{
    Match m;
    const QString l = NameIndex::letters(heard);
    if (l.isEmpty())
        return m;
    const QString s = NameIndex::sounds(plain(heard), language);
    static QHash<QString, QString> sounds; // of the phrases; they are few
    static QMutex mutex;
    for (const Phrase &p : list) {
        const QString pl = NameIndex::letters(p.text);
        double score = l == pl ? 1 : NameIndex::similarity(l, pl);
        if (score < 1 && !s.isEmpty()) {
            QMutexLocker lock(&mutex);
            QString &ps = sounds[language + p.text];
            if (ps.isEmpty())
                ps = NameIndex::sounds(p.text, language);
            score = std::min(0.99, (score + NameIndex::similarity(s, ps)) / 2);
        }
        const bool same = p.kind == m.phrase.kind && p.number == m.phrase.number;
        if (score > m.score) {
            if (!same)
                m.other = m.score;
            m.score = score;
            m.phrase = p;
        } else if (!same) {
            m.other = std::max(m.other, score);
        }
    }
    return m;
}

/// How sure an answer has to be: it may start a call.
constexpr double NumberScore = 0.6;
constexpr double WordScore = 0.5;
constexpr double ChoiceMargin = 0.1;

VoiceChoice answer(const Match &m)
{
    if (m.score < (m.phrase.kind == VoiceChoice::Number ? NumberScore : WordScore) || (m.score < 1 && m.score - m.other < ChoiceMargin))
        return {};
    return {VoiceChoice::Kind(m.phrase.kind), m.phrase.number, m.score};
}

/// The hits, with those the letters fit.
QList<NameIndex::Hit> persons(const QString &heard, const QString &name, const NameIndex &index, NameIndex::Purpose purpose)
{
    QList<NameIndex::Hit> hits = index.rank(heard, purpose);
    const QString l = NameIndex::letters(name);
    if (l.isEmpty() || (l.size() > 3 && !index.spelled(name)))
        return hits;
    QHash<int, double> spelled;
    for (const NameIndex::Hit &h : index.rankSpelled(name, {}))
        if (h.score >= 0.8)
            spelled.insert(h.person, h.score);
    for (NameIndex::Hit &h : hits)
        h.score = std::max(h.score, spelled.value(h.person));
    std::stable_sort(hits.begin(), hits.end(), [](const NameIndex::Hit &a, const NameIndex::Hit &b) { return a.score > b.score; });
    return hits;
}

}

QStringList VoiceCommands::languages()
{
    return {QStringLiteral("de"), QStringLiteral("en")};
}

QString VoiceCommands::callSentence(const QString &name, const QString &language)
{
    return words(language).call.arg(plain(name));
}

QString VoiceCommands::messageSentence(const QString &name, const QString &language)
{
    return words(language).message.arg(plain(name));
}

QString VoiceCommands::withoutCommand(const QString &heard, const QString &language)
{
    const Language &w = words(language);
    QString t = heard.simplified();
    const auto call = w.callBefore.match(t);
    const auto message = w.messageBefore.match(t);
    t = t.mid(std::max(call.capturedLength(), message.capturedLength()));
    if (call.hasMatch() || !message.hasMatch())
        t.remove(w.callAfter);
    return plain(t);
}

VoiceCommand VoiceCommands::parse(const QString &heard, const QString &language, const NameIndex *index)
{
    const Language &w = words(language);
    const QString t = heard.simplified();
    if (NameIndex::letters(t).isEmpty())
        return {};
    const Match fixed = match(t, w.commands, language);
    if (fixed.score >= 0.85)
        return {VoiceCommand::Kind(fixed.phrase.kind), {}, {}};

    // Something to play: the word stands at the beginning, perhaps joined
    // with the next one or with a letter wrong.
    QString rest;
    const auto play = w.play.match(t);
    if (play.hasMatch()) {
        rest = t;
        rest.remove(play.capturedStart(), play.capturedLength());
    } else {
        const QString first = t.section(u' ', 0, 0);
        for (const QString &p : w.playWords) {
            if (first.size() > p.size() + 2 && first.startsWith(p, Qt::CaseInsensitive))
                rest = t.mid(p.size());
            else if (t.contains(u' ') && NameIndex::similarity(NameIndex::letters(first), p) >= 0.8)
                rest = t.section(u' ', 1);
            if (!rest.isEmpty())
                break;
        }
    }
    if (!rest.isEmpty()) {
        QString wanted = plain(rest);
        wanted.remove(w.playFiller);
        if (!wanted.isEmpty())
            return {VoiceCommand::Play, wanted, {}};
        return {VoiceCommand::Resume, {}, {}};
    }

    const bool messageWords = w.messageBefore.match(t).hasMatch();
    const bool callWords = !messageWords && (w.callBefore.match(t).hasMatch() || w.callAfter.match(t).hasMatch());
    const QString name = withoutCommand(t, language);
    // Only the word: the name is missing.
    if (callWords && NameIndex::letters(name).isEmpty() && !name.contains(QRegularExpression(QStringLiteral("\\d"))))
        return {VoiceCommand::Call, {}, {}};
    if (messageWords && NameIndex::letters(name).isEmpty())
        return {VoiceCommand::Message, {}, {}};
    if (callWords) {
        // A number that was said.
        static const QRegularExpression notDigits(QStringLiteral("[^0-9+]"));
        QString digits = name;
        digits.remove(notDigits);
        if (digits.size() >= 3 && NameIndex::letters(name).size() <= 4)
            return {VoiceCommand::Call, digits, {}};
    }
    QList<NameIndex::Hit> call;
    QList<NameIndex::Hit> message;
    if (index && !index->persons().isEmpty()) {
        if (!messageWords)
            call = persons(t, name, *index, NameIndex::Call);
        if (!callWords)
            message = persons(t, name, *index, NameIndex::Message);
    }
    const double callScore = call.isEmpty() ? 0 : call.first().score;
    const double messageScore = message.isEmpty() ? 0 : message.first().score;
    if (fixed.score >= 0.7 && fixed.score >= std::max(callScore, messageScore))
        return {VoiceCommand::Kind(fixed.phrase.kind), {}, {}};
    if (messageWords)
        return {VoiceCommand::Message, {}, message};
    if (callWords)
        return {VoiceCommand::Call, {}, call};
    // Without a word of a command the whole sentence has to fit: a talk in
    // the car is not a command.
    if (std::max(callScore, messageScore) < 0.62)
        return {};
    if (messageScore > callScore)
        return {VoiceCommand::Message, {}, message};
    return {VoiceCommand::Call, {}, call};
}

VoiceChoice VoiceCommands::choice(const QString &heard, const QString &language, int rows, const QStringList &names)
{
    static const QRegularExpression digit(QStringLiteral("^\\D*([1-9])\\D*$"));
    const auto d = digit.match(heard);
    if (d.hasMatch()) {
        const int n = d.captured(1).toInt();
        return n <= rows ? VoiceChoice{VoiceChoice::Number, n, 1} : VoiceChoice{};
    }
    QList<Phrase> list;
    for (const Phrase &p : words(language).choices)
        if (p.kind != VoiceChoice::Number || p.number <= rows)
            list << p;
    const VoiceChoice c = answer(match(heard, list, language));
    if (names.isEmpty())
        return c;
    // "Heinz" is a one, unless Heinz stands in the list.
    double best = 0;
    for (const QString &name : names) {
        best = std::max(best, NameIndex::likeness(plain(heard), name, language));
        for (const QString &part : name.split(u' ', Qt::SkipEmptyParts))
            best = std::max(best, NameIndex::likeness(plain(heard), part, language));
    }
    if (c.kind != VoiceChoice::None && (best < 0.8 || c.score > best))
        return c;
    return NameIndex::letters(heard).size() >= 2 ? VoiceChoice{VoiceChoice::Name, 0, best} : VoiceChoice{};
}

VoiceChoice VoiceCommands::confirmation(const QString &heard, const QString &language)
{
    VoiceChoice c = answer(match(heard, words(language).confirmations, language));
    // Sending cannot be taken back.
    if (c.kind == VoiceChoice::Send && c.score < 0.75)
        return {};
    return c;
}

QString VoiceCommands::phrase(const QString &kind, const QString &name, const QString &language)
{
    const bool en = language == QLatin1String("en");
    if (kind == QLatin1String("call"))
        return callSentence(name, language);
    if (kind == QLatin1String("message"))
        return messageSentence(name, language);
    if (kind == QLatin1String("play"))
        return en ? QStringLiteral("Play Queen") : QStringLiteral("Spiele Queen");
    if (kind == QLatin1String("pause"))
        return en ? QStringLiteral("Pause music") : QStringLiteral("Musik Pause");
    if (kind == QLatin1String("number"))
        return en ? QStringLiteral("One") : QStringLiteral("Eins");
    if (kind == QLatin1String("letters")) {
        const QStringList parts = name.split(u' ', Qt::SkipEmptyParts);
        return parts.isEmpty() ? QString() : parts.first().left(1).toUpper() + u' ' + (parts.size() > 1 ? parts.last().left(1) : parts.first().mid(1, 1)).toUpper();
    }
    return {};
}

QVariantList VoiceCommands::examples(const QString &language)
{
    const bool en = language == QLatin1String("en");
    const auto entry = [](const char *say, const QString &does) {
        return QVariantMap{{QStringLiteral("say"), QString::fromUtf8(say)}, {QStringLiteral("does"), does}};
    };
    return {entry(en ? "Call Anna" : "Anrufen Anna", i18nc("@info what a voice command does", "Call: choose the person from the list by number")),
            entry(en ? "Call A B" : "Anrufen A B", i18nc("@info what a voice command does", "Call by the initials of the first and last name")),
            entry(en ? "Message to Anna" : "Nachricht an Anna", i18nc("@info what a voice command does", "Dictate an SMS")),
            entry(en ? "Read messages" : "Lies vor", i18nc("@info what a voice command does", "Read new messages aloud")),
            entry(en ? "Play Queen" : "Spiele Queen", i18nc("@info what a voice command does", "Search in the music application")),
            entry(en ? "Resume, Pause, Next song" : "Musik weiter, Pause, Nächstes Lied", i18nc("@info what a voice command does", "Control the music"))};
}
