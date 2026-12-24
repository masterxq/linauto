// SPDX-License-Identifier: GPL-3.0-or-later
#include "nameindex.h"

#include "phonemes.h"

#include <QRegularExpression>
#include <QSet>
#include <algorithm>
#include <cmath>
#include <vector>

/// What a name written by ear counts less.
static constexpr double ByEar = 0.03;

/// Letters of other alphabets in the nearest German (or plain) ones.
static QString fold(const QString &s)
{
    static const QHash<QChar, QString> special{{u'ł', QStringLiteral("l")}, {u'Ł', QStringLiteral("L")}, {u'đ', QStringLiteral("d")}, {u'Đ', QStringLiteral("D")},
                                               {u'ı', QStringLiteral("i")}, {u'ø', QStringLiteral("ö")}, {u'Ø', QStringLiteral("Ö")}, {u'æ', QStringLiteral("ä")},
                                               {u'Æ', QStringLiteral("Ä")}, {u'å', QStringLiteral("o")}, {u'Å', QStringLiteral("O")}, {u'-', QStringLiteral(" ")}};
    static const QString keep = QStringLiteral("ÄÖÜäöüß");
    QString out;
    for (const QChar c : s) {
        const auto it = special.constFind(c);
        if (it != special.cend()) {
            out += *it;
        } else if (c.unicode() < 128 || keep.contains(c)) {
            out += c;
        } else {
            for (const QChar d : QString(c).normalized(QString::NormalizationForm_D))
                if (d.unicode() < 128)
                    out += d;
        }
    }
    return out;
}

QString NameIndex::letters(const QString &text)
{
    static const QString umlauts = QStringLiteral("äöüß");
    QString out;
    for (const QChar c : fold(text).toLower())
        if ((c >= u'a' && c <= u'z') || umlauts.contains(c))
            out += c;
    return out;
}

double NameIndex::similarity(QStringView a, QStringView b)
{
    const qsizetype n = a.size();
    const qsizetype m = b.size();
    if (n == 0 || m == 0)
        return n == m ? 1 : 0;
    std::vector<int> row(size_t(m) + 1);
    for (size_t j = 0; j <= size_t(m); ++j)
        row[j] = int(j);
    for (qsizetype i = 0; i < n; ++i) {
        int diagonal = row[0];
        row[0] = int(i) + 1;
        for (size_t j = 1; j <= size_t(m); ++j) {
            const int up = row[j];
            row[j] = std::min({up + 1, row[j - 1] + 1, diagonal + (a[i] == b[qsizetype(j) - 1] ? 0 : 1)});
            diagonal = up;
        }
    }
    return 1.0 - double(row.back()) / double(std::max(n, m));
}

static QString phonemeVoice(const QString &language)
{
    return language == QLatin1String("en") ? QStringLiteral("en-gb-x-rp") : language;
}

QString NameIndex::sounds(const QString &text, const QString &language)
{
    QString s = Phonemes::ipa(phonemeVoice(language), text);
    static const QString drop = QStringLiteral(" ˈˌː.,");
    s.removeIf([](QChar c) { return drop.contains(c); });
    return s;
}

double NameIndex::likeness(const QString &a, const QString &b, const QString &language)
{
    const double l = similarity(letters(a), letters(b));
    const QString sa = sounds(a, language);
    return sa.isEmpty() ? l : (l + similarity(sa, sounds(b, language))) / 2;
}

/// A name as a German would write it who hears it in its language.
static QString byEar(const QString &name, const QString &voice)
{
    static const QList<std::pair<QString, QString>> foreign{
        {QStringLiteral("ɪ̯"), QStringLiteral("j")}, {QStringLiteral("ɟ"), QStringLiteral("ɡ")}, {QStringLiteral("ɫ"), QStringLiteral("l")}, {QStringLiteral("ɯ"), QStringLiteral("ɪ")},
        {QStringLiteral("ɕ"), QStringLiteral("ʃ")}, {QStringLiteral("ʑ"), QStringLiteral("ʒ")}, {QStringLiteral("ɲ"), QStringLiteral("nj")}, {QStringLiteral("θ"), QStringLiteral("s")},
        {QStringLiteral("ð"), QStringLiteral("d")}, {QStringLiteral("w"), QStringLiteral("v")}, {QStringLiteral("æ"), QStringLiteral("ɛ")}, {QStringLiteral("ʌ"), QStringLiteral("a")},
        {QStringLiteral("ɹ"), QStringLiteral("r")}, {QStringLiteral("ɾ"), QStringLiteral("r")}, {QStringLiteral("ʁ"), QStringLiteral("r")}, {QStringLiteral("ʎ"), QStringLiteral("lj")},
        {QStringLiteral("β"), QStringLiteral("b")}, {QStringLiteral("ɣ"), QStringLiteral("ɡ")}, {QStringLiteral("ʂ"), QStringLiteral("ʃ")}, {QStringLiteral("ʐ"), QStringLiteral("ʒ")},
        {QStringLiteral("ɑ"), QStringLiteral("a")}, {QStringLiteral("ɜ"), QStringLiteral("œ")}, {QStringLiteral("ɨ"), QStringLiteral("ɪ")}, {QStringLiteral("ᵻ"), QStringLiteral("ɪ")},
        {QStringLiteral("ɚ"), QStringLiteral("ɐ")}, {QStringLiteral("ɬ"), QStringLiteral("l")}, {QStringLiteral("ɓ"), QStringLiteral("b")}, {QStringLiteral("ɗ"), QStringLiteral("d")},
        {QStringLiteral("ɒ"), QStringLiteral("ɔ")}, {QStringLiteral("ɘ"), QStringLiteral("ə")}, {QStringLiteral("ɤ"), QStringLiteral("ɔ")}, {QStringLiteral("ʝ"), QStringLiteral("j")}};
    static const QList<std::pair<QString, QString>> spelling{
        {QStringLiteral("tʃ"), QStringLiteral("tsch")}, {QStringLiteral("ʃ"), QStringLiteral("sch")}, {QStringLiteral("ʒ"), QStringLiteral("sch")}, {QStringLiteral("ç"), QStringLiteral("ch")},
        {QStringLiteral("x"), QStringLiteral("ch")},    {QStringLiteral("ŋ"), QStringLiteral("ng")},  {QStringLiteral("aɪ"), QStringLiteral("ei")}, {QStringLiteral("ɔʏ"), QStringLiteral("eu")},
        {QStringLiteral("aʊ"), QStringLiteral("au")},   {QStringLiteral("v"), QStringLiteral("w")},   {QStringLiteral("ts"), QStringLiteral("z")},  {QStringLiteral("s"), QStringLiteral("ss")},
        {QStringLiteral("z"), QStringLiteral("s")},     {QStringLiteral("ɛ"), QStringLiteral("e")},   {QStringLiteral("ə"), QStringLiteral("e")},   {QStringLiteral("ɐ"), QStringLiteral("er")},
        {QStringLiteral("ɪ"), QStringLiteral("i")},     {QStringLiteral("ʊ"), QStringLiteral("u")},   {QStringLiteral("ɔ"), QStringLiteral("o")},   {QStringLiteral("œ"), QStringLiteral("ö")},
        {QStringLiteral("ø"), QStringLiteral("ö")},     {QStringLiteral("ʏ"), QStringLiteral("ü")},   {QStringLiteral("y"), QStringLiteral("ü")},   {QStringLiteral("ɡ"), QStringLiteral("g")}};
    QString s = Phonemes::ipa(voice, name);
    for (const auto &[a, b] : foreign)
        s.replace(a, b);
    for (const auto &[a, b] : spelling)
        s.replace(a, b);
    static const QString umlauts = QStringLiteral("äöüß");
    s.removeIf([](QChar c) { return !((c >= u'a' && c <= u'z') || umlauts.contains(c) || c == u' '); });
    static const QRegularExpression triple(QStringLiteral("(.)\\1\\1"));
    static const QRegularExpression sharp(QStringLiteral("(^|(?<=[^aeiouäöü]))ss"));
    s.replace(triple, QStringLiteral("\\1\\1"));
    s.replace(sharp, QStringLiteral("s"));
    return s.simplified();
}

/// The ways to ask for a person; %1 is the name.
static QStringList sentences(const QString &language, NameIndex::Purpose purpose)
{
    if (language == QLatin1String("en"))
        return purpose == NameIndex::Call ? QStringList{QStringLiteral("Call %1"), QStringLiteral("Phone %1")}
                                          : QStringList{QStringLiteral("Message to %1"), QStringLiteral("Send a message to %1"), QStringLiteral("Text %1")};
    return purpose == NameIndex::Call ? QStringList{QStringLiteral("Anrufen %1"), QStringLiteral("Ruf %1 an"), QStringLiteral("%1 anrufen")}
                                      : QStringList{QStringLiteral("Nachricht an %1"), QStringLiteral("Schreib %1"), QStringLiteral("Schreib eine Nachricht an %1")};
}

struct Alphabet {
    QHash<QChar, QString> letters;
    QHash<QChar, QString> words;
};

static const Alphabet &alphabet(const QString &language)
{
    static const auto make = [](const char *letters, const char *words) {
        Alphabet a;
        const QStringList l = QString::fromUtf8(letters).split(u' ');
        const QStringList w = QString::fromUtf8(words).split(u' ');
        const QString keys = QStringLiteral("ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÜ");
        for (int i = 0; i < keys.size(); ++i) {
            a.letters.insert(keys.at(i), l.value(i, QString(keys.at(i))));
            a.words.insert(keys.at(i), w.value(i, QString(keys.at(i))));
        }
        return a;
    };
    static const Alphabet de = make("Ah Be Ce De E Ef Ge Ha I Jot Ka El Em En O Pe Ku Er Es Te U Vau We Ix Ypsilon Zet Ä Ö Ü",
                                    "Anton Berta Cäsar Dora Emil Friedrich Gustav Heinrich Ida Julius Kaufmann Ludwig Martha Nordpol Otto Paula Quelle Richard Samuel "
                                    "Theodor Ulrich Viktor Wilhelm Xanthippe Ypsilon Zacharias Ärger Ökonom Übermut");
    static const Alphabet en = make("A Bee See Dee E Ef Gee Aitch I Jay Kay El Em En O Pee Cue Ar Ess Tee You Vee Double-u Ex Why Zed",
                                    "Alpha Bravo Charlie Delta Echo Foxtrot Golf Hotel India Juliet Kilo Lima Mike November Oscar Papa Quebec Romeo Sierra Tango Uniform "
                                    "Victor Whiskey Xray Yankee Zulu");
    return language == QLatin1String("en") ? en : de;
}

/// How letters may come back from the recogniser.
static QStringList spellings(const QString &letters, const QString &language)
{
    const Alphabet &a = alphabet(language);
    QString names;
    QString words;
    for (const QChar c : letters) {
        names += a.letters.value(c, QString(c));
        words += a.words.value(c, QString(c));
    }
    return {NameIndex::letters(letters), NameIndex::letters(names), NameIndex::letters(words)};
}

std::shared_ptr<const NameIndex> NameIndex::build(const QList<Person> &persons, const QString &language)
{
    auto index = std::make_shared<NameIndex>();
    index->m_language = language;
    index->m_persons = persons;
    // The ways to write each person.
    QList<QStringList> written;
    QHash<QString, QStringList> foreign; // name -> by ear
    for (const Person &p : persons) {
        const QString full = fold(p.name).simplified().replace(QStringLiteral("Dr."), QStringLiteral("Doktor"));
        const QStringList parts = full.split(u' ', Qt::SkipEmptyParts);
        QStringList w{full};
        if (parts.size() > 1)
            w << parts.first() << parts.last();
        if (!p.nickname.isEmpty())
            w << fold(p.nickname);
        w.removeDuplicates();
        written << w;
        for (const QString &n : {p.name, parts.size() > 1 ? p.name.section(u' ', 0, 0) : QString(), parts.size() > 1 ? p.name.section(u' ', -1) : QString()})
            if (!n.isEmpty())
                foreign.insert(n, {});
        QStringList spelled;
        if (!parts.isEmpty()) {
            const QString first = parts.first().toUpper();
            if (parts.size() > 1)
                spelled << spellings(QString(first.at(0)) + parts.last().at(0).toUpper(), language);
            if (first.size() > 1)
                spelled << spellings(first.left(2), language);
        }
        index->m_spellings << spelled;
        QStringList heard;
        for (const QString &h : p.heard)
            heard << letters(h);
        index->m_heard << heard;
    }
    // By ear only for the German recogniser: it writes foreign names in
    // German spelling. Voice by voice, changing the voice takes time.
    QList<qsizetype> own;
    for (const QStringList &w : std::as_const(written))
        own << w.size();
    if (language == QLatin1String("de") && Phonemes::available()) {
        for (const char *voice : {"tr", "pl", "en-us", "fr-fr", "es", "it", "vi", "de"})
            for (auto it = foreign.begin(); it != foreign.end(); ++it) {
                const QString s = byEar(it.key(), QString::fromLatin1(voice));
                if (!s.isEmpty() && !it->contains(s))
                    it->append(s);
            }
        for (int i = 0; i < persons.size(); ++i) {
            const QString &name = persons.at(i).name;
            QStringList &w = written[i];
            for (const QString &n : {name, name.section(u' ', 0, 0), name.section(u' ', -1)})
                for (const QString &s : foreign.value(n))
                    if (!w.contains(s))
                        w << s;
        }
    }
    for (const Purpose purpose : {Call, Message}) {
        const QStringList all = sentences(language, purpose);
        QHash<QString, QString> known; // sentence -> sounds
        for (int i = 0; i < written.size(); ++i)
            for (qsizetype k = 0; k < written.at(i).size(); ++k)
                for (const QString &s : all) {
                    const QString t = s.arg(written.at(i).at(k));
                    auto it = known.constFind(t);
                    if (it == known.cend())
                        it = known.insert(t, sounds(t, language));
                    index->m_forms[purpose] << Form{i, letters(t), *it, k >= own.at(i)};
                }
    }
    return index;
}

static void sort(QList<NameIndex::Hit> &hits, const QList<NameIndex::Person> &persons)
{
    std::stable_sort(hits.begin(), hits.end(), [&](const NameIndex::Hit &a, const NameIndex::Hit &b) {
        // What was heard decides; what is as good as equal is decided by
        // the calls.
        const double x = std::round(a.score * 50);
        const double y = std::round(b.score * 50);
        if (x != y)
            return x > y;
        const double wa = persons.at(a.person).weight;
        const double wb = persons.at(b.person).weight;
        if (wa != wb)
            return wa > wb;
        if (a.score != b.score)
            return a.score > b.score;
        return persons.at(a.person).name.localeAwareCompare(persons.at(b.person).name) < 0;
    });
}

QList<NameIndex::Hit> NameIndex::rank(const QString &heard, Purpose purpose) const
{
    QList<Hit> hits;
    for (int i = 0; i < m_persons.size(); ++i)
        hits << Hit{i, 0};
    const QString l = letters(heard);
    const QString s = sounds(heard, m_language);
    if (l.isEmpty())
        return hits;
    // The best sentence by its letters and the best by its sounds need not
    // be the same.
    for (const Form &f : m_forms[purpose]) {
        const double a = similarity(l, f.letters);
        // Too far off to matter: the sounds cannot make up for it.
        const double score = (s.isEmpty() ? a : a < 0.2 ? a / 2 : (a + similarity(s, f.sounds)) / 2) - (f.byEar ? ByEar : 0);
        hits[f.person].score = std::max(hits[f.person].score, score);
    }
    for (int i = 0; i < m_heard.size(); ++i)
        for (const QString &h : m_heard.at(i))
            hits[i].score = std::max(hits[i].score, similarity(l, h));
    sort(hits, m_persons);
    return hits;
}

bool NameIndex::spelled(const QString &heard) const
{
    static const QRegularExpression separators(QStringLiteral("[^\\p{L}]+"));
    const Alphabet &a = alphabet(m_language);
    int n = 0;
    for (const QString &w : heard.split(separators, Qt::SkipEmptyParts)) {
        bool ok = w.size() == 1 || (w.size() == 2 && w.at(1).isUpper());
        for (auto it = a.words.cbegin(); !ok && it != a.words.cend(); ++it)
            ok = letters(*it) == letters(w);
        for (auto it = a.letters.cbegin(); !ok && it != a.letters.cend(); ++it)
            ok = letters(*it) == letters(w);
        if (!ok)
            return false;
        n += w.size() == 2 && w.at(1).isUpper() ? 2 : 1;
    }
    return n >= 2;
}

QList<NameIndex::Hit> NameIndex::rankSpelled(const QString &heard, const QList<Hit> &before) const
{
    const QString l = letters(heard);
    QList<double> prior(m_persons.size(), 0);
    for (const Hit &h : before)
        prior[h.person] = h.score;
    QList<Hit> hits;
    for (int i = 0; i < m_persons.size(); ++i) {
        double best = 0;
        for (const QString &s : m_spellings.at(i))
            best = std::max(best, similarity(l, s));
        hits << Hit{i, before.isEmpty() ? best : (prior.at(i) + best) / 2};
    }
    sort(hits, m_persons);
    return hits;
}

QList<std::pair<int, int>> NameIndex::confusable(const QList<Person> &persons, const QString &language, int limit)
{
    struct Pair {
        double alike;
        int a;
        int b;
    };
    QList<QString> l;
    QList<QString> s;
    for (const Person &p : persons) {
        const QString n = p.nickname.isEmpty() ? p.name : p.nickname;
        l << letters(n);
        s << sounds(n, language);
    }
    QList<Pair> pairs;
    for (int i = 0; i < l.size(); ++i)
        for (int j = i + 1; j < l.size(); ++j) {
            if (l.at(i) == l.at(j) || std::abs(l.at(i).size() - l.at(j).size()) > 3)
                continue;
            const double a = similarity(l.at(i), l.at(j));
            if (a < 0.6)
                continue;
            const double alike = s.at(i).isEmpty() ? a : (a + similarity(s.at(i), s.at(j))) / 2;
            if (alike >= 0.75)
                pairs << Pair{alike, i, j};
        }
    std::stable_sort(pairs.begin(), pairs.end(), [](const Pair &a, const Pair &b) { return a.alike > b.alike; });
    QList<std::pair<int, int>> out;
    for (const Pair &p : pairs.first(std::min<qsizetype>(limit, pairs.size())))
        out << std::pair{p.a, p.b};
    return out;
}
