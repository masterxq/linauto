// SPDX-License-Identifier: GPL-3.0-or-later
#include "textfrontend.h"
#include "phonemes.h"

#include <QFile>
#include <QRegularExpression>
#include <QSet>

#include <cstring>

using QRE = QRegularExpression;

TextFrontend::TextFrontend(const QString &lexicon)
{
    QFile f(lexicon);
    if (!lexicon.isEmpty() && f.open(QIODevice::ReadOnly)) {
        while (!f.atEnd()) {
            const QString line = QString::fromUtf8(f.readLine()).trimmed();
            const int tab = line.indexOf(QLatin1Char('\t'));
            if (tab <= 0 || line.startsWith(QLatin1Char('#')))
                continue;
            const QStringList fields = line.split(QLatin1Char('\t'));
            // Abbreviations ("ICE") count only as they are written.
            const QString &entry = fields.at(0);
            const QString word = entry.size() > 1 && entry == entry.toUpper() ? entry : entry.toLower();
            m_lexicon.insert(word, fields.at(1).trimmed());
            if (fields.size() > 2)
                m_spoken.insert(word, fields.at(2).trimmed());
        }
    }
}

namespace
{
/// Longest piece given to the voice at once (characters): what one takes
/// grows with its length, and it is not interrupted.
constexpr int MaxSentence = 200;

struct Rule {
    QRE pattern;
    QString spoken;
};
using Rules = QList<Rule>;

QRE re(const char *pattern, QRE::PatternOptions options = QRE::NoPatternOption)
{
    return QRE(QString::fromUtf8(pattern), options | QRE::UseUnicodePropertiesOption);
}

void apply(QString &t, const Rules &rules)
{
    for (const Rule &r : rules)
        t.replace(r.pattern, r.spoken);
}

/// Replaces every match with what f makes of it.
template<typename F>
void each(QString &t, const QRE &pattern, F f)
{
    QString out;
    qsizetype last = 0;
    for (auto it = pattern.globalMatch(t); it.hasNext();) {
        const auto m = it.next();
        out += QStringView(t).mid(last, m.capturedStart() - last) + f(m);
        last = m.capturedEnd();
    }
    if (last > 0)
        t = out + QStringView(t).mid(last);
}

/// German words of 0 to 99.
QString cardinal(int n)
{
    static const QStringList small = QStringLiteral("null eins zwei drei vier fünf sechs sieben acht neun zehn elf zwölf dreizehn vierzehn fünfzehn sechzehn "
                                                    "siebzehn achtzehn neunzehn").split(QLatin1Char(' '));
    static const QStringList tens = QStringLiteral("zwanzig dreißig vierzig fünfzig sechzig siebzig achtzig neunzig").split(QLatin1Char(' '));
    if (n < 20)
        return small.at(n);
    const QString ten = tens.at(n / 10 - 2);
    return n % 10 == 0 ? ten : (n % 10 == 1 ? QStringLiteral("ein") : small.at(n % 10)) + QStringLiteral("und") + ten;
}

/// German words of a number below a million. espeak speaks "45" as "fünf
/// undvierzig", which is heard as two numbers.
QString inWords(int n)
{
    QStringList words;
    const auto times = [](int k) { return k == 1 ? QStringLiteral("ein") : cardinal(k); };
    if (n >= 1000) {
        const int k = n / 1000;
        words << (k >= 100 ? times(k / 100) + QStringLiteral("hundert") : QString()) + (k % 100 || k < 100 ? times(k % 100) : QString()) + QStringLiteral("tausend");
        n %= 1000;
        if (n == 0)
            return words.first();
    }
    if (n >= 100) {
        words << times(n / 100) + QStringLiteral("hundert");
        n %= 100;
        if (n == 0)
            return words.join(QLatin1Char(' '));
    }
    return (words << cardinal(n)).join(QLatin1Char(' '));
}

/// German ordinal number with the ending of its article: "der erste", "am
/// ersten".
QString ordinal(int n, const QString &before)
{
    static const QRE nominative = re("^(der|die|das|jeder|jede|jedes)$", QRE::CaseInsensitiveOption);
    const QString stem = n == 1 ? QStringLiteral("ers") : n == 3 ? QStringLiteral("drit") : n == 7 ? QStringLiteral("sieb") : n == 8 ? QStringLiteral("ach") : cardinal(n) + (n >= 20 ? QStringLiteral("s") : QString());
    return stem + (nominative.match(before).hasMatch() ? QStringLiteral("te") : QStringLiteral("ten"));
}

/// Digits one by one, in groups.
QString digits(const QString &number, const QString &plus)
{
    static const QRE group = re("\\d+");
    QStringList groups;
    for (auto it = group.globalMatch(number); it.hasNext();) {
        QString g = it.next().captured();
        while (g.size() > 4) {
            groups << g.left(3);
            g.remove(0, 3);
        }
        groups << g;
    }
    for (QString &g : groups)
        g = QStringList(g.split(QString(), Qt::SkipEmptyParts)).join(QLatin1Char(' '));
    return (number.startsWith(QLatin1Char('+')) ? plus + QLatin1Char(' ') : QString()) + groups.join(QStringLiteral(", "));
}

/// Links, addresses and faces made of marks.
void common(QString &t, bool de)
{
    static const QRE link = re("\\b(https?://|www\\.)\\S*[^\\s.,!?;:)\\]]", QRE::CaseInsensitiveOption);
    static const QRE address = re("\\b[\\w.+-]+@[\\w-]+(\\.[\\w-]+)+");
    static const QRE domain = re("\\b(?:[\\w-]+\\.)+(?:de|com|org|net|eu|at|ch|io|info|app)\\b(/\\S*)?");
    static const QRE smiley = re("(?<=\\s|^)(?:[:;=8][-o^']?[()\\[\\]DPp/|\\\\*oO3]+|[xX]D+|<3+|\\^\\^|\\\\o/|[-._]_[-._])(?=\\s|$|[.,!?])");
    const auto name = [de](QString s) {
        s.replace(QLatin1Char('@'), de ? QStringLiteral(" ät ") : QStringLiteral(" at "));
        s.replace(QLatin1Char('.'), de ? QStringLiteral(" Punkt ") : QStringLiteral(" dot "));
        return s;
    };
    t.replace(link, de ? QStringLiteral("Link") : QStringLiteral("link"));
    each(t, address, [&](const QRegularExpressionMatch &m) { return name(m.captured()); });
    each(t, domain, [&](const QRegularExpressionMatch &m) { return m.captured(1).size() > 1 ? (de ? QStringLiteral("Link") : QStringLiteral("link")) : name(m.captured()); });
    t.replace(smiley, QStringLiteral(" "));
    // espeak names every single letter of these.
    static const QRE otherScript = re("(?:(?!\\p{Latin})\\p{L}\\p{M}*[\\s\\p{P}]*)+");
    t.replace(otherScript, de ? QStringLiteral("Text in anderer Schrift. ") : QStringLiteral("text in another script. "));
}

/// Emoji, formatting marks and other symbols are not read. An emoji
/// between two sentences is often the only mark there.
QString withoutSymbols(const QString &t)
{
    QString clean;
    bool pause = false;
    for (const char32_t c : t.toUcs4()) {
        const auto category = QChar::category(c);
        if (c == U'\n' || c == U'\r' || c == 0x2028 || c == 0x2029) {
            clean += QStringLiteral(". ");
        } else if (c == 0x2026) {
            clean += QLatin1Char('.');
        } else if (c >= 0x1F000 || (c >= 0x2190 && c <= 0x2BFF) || c == 0x203C || c == 0x2049 || c == 0x3030 || c == 0x303D) {
            clean += QLatin1Char(' ');
            pause = true;
            continue;
        } else if (category == QChar::Other_Format || c == 0x20E3 || (c >= 0xFE00 && c <= 0xFE0F)) {
            continue; // soft hyphens, joiners, variants of emoji, frames of digits
        } else if (QStringLiteral("*_~`#|<>\\{}[]•·").contains(QChar::fromUcs2(char16_t(c))) || category == QChar::Other_Control || category == QChar::Other_PrivateUse || c == 0xA9
                   || c == 0xAE || c == 0x2122) {
            clean += QLatin1Char(' ');
            continue;
        } else {
            if (pause && (QChar::isUpper(c) || QChar::isDigit(c))) {
                const QString before = clean.trimmed();
                if (!before.isEmpty() && before.back().isLetterOrNumber())
                    clean = before + QStringLiteral(", ");
            }
            clean += QString::fromUcs4(&c, 1);
        }
        if (!QChar::isSpace(c))
            pause = false;
    }
    return clean;
}

void german(QString &t)
{
    // Before numbers: a dot of an abbreviation is no end of a sentence.
    static const Rules words{
        {re("\\bMwSt\\b\\.?"), QStringLiteral("Mehrwertsteuer")},
        {re("\\bz\\.\\s?B\\."), QStringLiteral("zum Beispiel")},
        {re("\\bd\\.\\s?h\\."), QStringLiteral("das heißt")},
        {re("\\bu\\.\\s?a\\."), QStringLiteral("unter anderem")},
        {re("\\bo\\.\\s?ä\\."), QStringLiteral("oder ähnliches")},
        {re("\\b(usw|etc)\\.(?=\\s+\\p{Lu})"), QStringLiteral("und so weiter.")},
        {re("\\b(usw|etc)\\b\\.?"), QStringLiteral("und so weiter")},
        {re("\\bbzw\\b\\.?"), QStringLiteral("beziehungsweise")},
        {re("\\bca\\b\\.?"), QStringLiteral("zirka")},
        {re("\\bevtl\\b\\.?", QRE::CaseInsensitiveOption), QStringLiteral("eventuell")},
        {re("\\bggf\\b\\.?", QRE::CaseInsensitiveOption), QStringLiteral("gegebenenfalls")},
        {re("\\binkl\\b\\.?"), QStringLiteral("inklusive")},
        {re("\\bvll?t\\b\\.?"), QStringLiteral("vielleicht")},
        {re("\\bVll?t\\b\\.?"), QStringLiteral("Vielleicht")},
        {re("\\bDr\\."), QStringLiteral("Doktor")},
        {re("\\bProf\\."), QStringLiteral("Professor")},
        {re("\\bHr\\."), QStringLiteral("Herr")},
        {re("\\bFr\\.(?=\\s+\\p{Lu})"), QStringLiteral("Frau")},
        {re("\\bNr\\."), QStringLiteral("Nummer")},
        {re("\\bTel\\."), QStringLiteral("Telefon")},
        {re("\\bSt\\.(?=\\s*\\p{Lu})"), QStringLiteral("Sankt")},
        {re("(?<=\\w)str\\.(?=\\s|$|,)"), QStringLiteral("straße")},
        {re("\\bStr\\.(?=\\s|$|,)"), QStringLiteral("Straße")},
        {re("\\bM[fF]G\\b"), QStringLiteral("Mit freundlichen Grüßen")},
        {re("\\b(LG|lg)\\b"), QStringLiteral("Liebe Grüße")},
        {re("\\b(VG|vg)\\b"), QStringLiteral("Viele Grüße")},
        {re("\\b(HDL|hdl)\\b"), QStringLiteral("Hab dich lieb")},
        {re("\\s*&\\s*"), QStringLiteral(" und ")},
    };
    apply(t, words);

    // Times: "14:30", "14.30 Uhr", "13:00-15:00 Uhr"
    static const QRE timeRange = re("\\b(\\d{1,2}[:.]\\d{2})(?:\\s*Uhr)?\\s*[-–]\\s*(\\d{1,2}[:.]\\d{2}\\s*(?:Uhr|h)\\b)");
    static const QRE timeRange2 = re("\\b(\\d{1,2}:\\d{2})\\s*[-–]\\s*(\\d{1,2}:\\d{2})\\b");
    static const QRE time = re("(?<![\\d:.,])(?:([01]?\\d|2[0-4])[:.]([0-5]\\d)\\s*(?:Uhr|h)|([01]?\\d|2[0-4]):([0-5]\\d))\\b(?!:?\\d)");
    t.replace(timeRange, QStringLiteral("\\1 Uhr bis \\2"));
    t.replace(timeRange2, QStringLiteral("\\1 bis \\2"));
    each(t, time, [](const QRegularExpressionMatch &m) {
        const int g = m.captured(1).isEmpty() ? 3 : 1;
        const int minutes = m.captured(g + 1).toInt();
        const int hour = m.captured(g).toInt();
        return (hour == 1 ? QStringLiteral("ein") : QString::number(hour)) + QStringLiteral(" Uhr") + (minutes ? QStringLiteral(" %1").arg(minutes) : QString());
    });

    // Dates: "24.12.", "24.12.2026", "24. Dezember"
    static const QStringList months = QStringLiteral("Januar Februar März April Mai Juni Juli August September Oktober November Dezember").split(QLatin1Char(' '));
    static const QRE date = re("(?<![\\d.,])(?:\\b(\\p{L}+)(\\s+))?\\b(0?[1-9]|[12]\\d|3[01])\\.\\s?(0?[1-9]|1[0-2])\\.(\\d{4}|\\d{2}|\\s\\d{4})?(?![\\d.])");
    each(t, date, [](const QRegularExpressionMatch &m) {
        return m.captured(1) + m.captured(2) + ordinal(m.captured(3).toInt(), m.captured(1)) + QLatin1Char(' ') + months.at(m.captured(4).toInt() - 1)
            + (m.captured(5).isEmpty() ? QString() : QLatin1Char(' ') + m.captured(5).trimmed());
    });
    static const QRE counted = re("(?:\\b(\\p{L}+)(\\s+))?(?<![\\d.,])\\b(\\d{1,2})\\.(?=\\s+(\\p{L}+))");
    static const QRE article = re("^(der|die|das|dem|den|des|am|im|zum|zur|beim|vom|ab|bis|seit|jede[rsnm]?|ein|eine[rnm]?|unser\\w*|mein\\w*|dein\\w*)$", QRE::CaseInsensitiveOption);
    static const QRE month = re("^(Januar|Februar|März|April|Mai|Juni|Juli|August|September|Oktober|November|Dezember|Jan|Feb|Mrz|Apr|Jun|Jul|Aug|Sep|Sept|Okt|Nov|Dez)$");
    each(t, counted, [](const QRegularExpressionMatch &m) {
        const QString next = m.captured(4);
        if (!next.at(0).isLower() && !month.match(next).hasMatch() && !article.match(m.captured(1)).hasMatch())
            return m.captured();
        return m.captured(1) + m.captured(2) + ordinal(m.captured(3).toInt(), m.captured(1));
    });

    static const QRE countedLast = re("\\b(der|den|dem|am|zum|vom|beim)(\\s+)(\\d{1,2})\\.(?=[?!,;]|$)");
    each(t, countedLast, [](const QRegularExpressionMatch &m) { return m.captured(1) + m.captured(2) + ordinal(m.captured(3).toInt(), m.captured(1)); });

    // Money, units and other numbers
    static const Rules numbers{
        {re("€\\s*(\\d+(?:[.,]\\d+)*)"), QStringLiteral("\\1 €")},
        {re("(\\d),(?:00|-+)\\s*(?:€|EUR\\b|Euro\\b)"), QStringLiteral("\\1 Euro")},
        {re("(\\d),0?(\\d{1,2})\\s*(?:€|EUR\\b|Euro\\b)"), QStringLiteral("\\1 Euro \\2")},
        {re("\\s*(?:€|\\bEUR\\b)"), QStringLiteral(" Euro")},
        {re("(?<![\\d\\p{L}])[-−](?=\\d)"), QStringLiteral("minus ")},
        {re("°\\s*C?\\b|°"), QStringLiteral(" Grad ")},
        {re("(?<![\\d,.])1\\s*(?:min|Min)\\b\\.?"), QStringLiteral("eine Minute")},
        {re("(?<![\\d,.])1\\s*(?:h|Std)\\b\\.?"), QStringLiteral("eine Stunde")},
        {re("(\\d)\\s*(?:min|Min)\\b\\.?"), QStringLiteral("\\1 Minuten")},
        {re("(\\d)\\s*(?:h|Std)\\b\\.?"), QStringLiteral("\\1 Stunden")},
        {re("(\\d)\\s*%"), QStringLiteral("\\1 Prozent")},
        {re("(\\d)\\s*(?:km/h|kmh)\\b"), QStringLiteral("\\1 Kilometer pro Stunde")},
        {re("(\\d)\\s*km\\b"), QStringLiteral("\\1 Kilometer")},
        {re("(\\d)\\s*cm\\b"), QStringLiteral("\\1 Zentimeter")},
        {re("(\\d)\\s*mm\\b"), QStringLiteral("\\1 Millimeter")},
        {re("(\\d)\\s*m\\b"), QStringLiteral("\\1 Meter")},
        {re("(\\d)\\s*kg\\b"), QStringLiteral("\\1 Kilo")},
        {re("(\\d)\\s*g\\b"), QStringLiteral("\\1 Gramm")},
        {re("(\\d)\\s*l\\b"), QStringLiteral("\\1 Liter")},
        {re("(\\d)\\s*ml\\b"), QStringLiteral("\\1 Milliliter")},
        {re("(\\d)\\s*[x×](?=\\s)"), QStringLiteral("\\1 mal")},
        {re("(\\d)\\s+(?:1/2|½)"), QStringLiteral("\\1einhalb")},
        {re("(?<![\\d/])(?:1/2(?![\\d/])|½)(?=\\s*(?:Liter|Meter|Tag|Kilometer)\\b)"), QStringLiteral("ein halber")},
        {re("(?<![\\d/])(?:1/2(?![\\d/])|½)(?=\\s*(?:Stunde|Pizza|Flasche|Packung)\\b)"), QStringLiteral("eine halbe")},
        {re("(?<![\\d/])1/2(?![\\d/])|½"), QStringLiteral("einhalb")},
        {re("(?<![\\d/])1/4(?![\\d/])|¼"), QStringLiteral("ein Viertel")},
        {re("(?<![\\d/])3/4(?![\\d/])|¾"), QStringLiteral("drei Viertel")},
        {re("(?<![\\d:])(\\d{1,3}):(\\d{1,3})(?![\\d:])"), QStringLiteral("\\1 zu \\2")},
    };
    apply(t, numbers);
    static const QRE half = re("(?<!\\d)(\\d{1,2})einhalb");
    each(t, half, [](const QRegularExpressionMatch &m) {
        const int n = m.captured(1).toInt();
        return (n == 1 ? QStringLiteral("ein") : cardinal(n)) + QStringLiteral("einhalb");
    });
    static const QRE range = re("(?<![\\d.,-])([1-9]\\d{0,3})\\s?[-–]\\s?([1-9]\\d{0,3})(?![\\d-]|[.,]\\d)");
    each(t, range, [](const QRegularExpressionMatch &m) {
        return m.captured(1).toInt() < m.captured(2).toInt() ? m.captured(1) + QStringLiteral(" bis ") + m.captured(2) : m.captured();
    });
    static const QRE between = re("\\b([Zz]wischen \\d{1,4}(?: Uhr(?: \\d{1,2})?)?) bis ");
    t.replace(between, QStringLiteral("\\1 und "));
}

void english(QString &t)
{
    static const Rules rules{
        {re("\\be\\.\\s?g\\.,?"), QStringLiteral("for example")},
        {re("\\bi\\.\\s?e\\.,?"), QStringLiteral("that is")},
        {re("\\betc\\.(?=\\s+\\p{Lu})"), QStringLiteral("et cetera.")},
        {re("\\betc\\b\\.?"), QStringLiteral("et cetera")},
        {re("\\bapprox\\."), QStringLiteral("approximately")},
        {re("\\bvs\\b\\.?"), QStringLiteral("versus")},
        {re("\\bDr\\."), QStringLiteral("Doctor")},
        {re("\\bMr\\."), QStringLiteral("Mister")},
        {re("\\bMrs\\."), QStringLiteral("Missis")},
        {re("\\bMs\\."), QStringLiteral("Miss")},
        {re("(?<=\\p{Ll}\\s)St\\.(?!\\s*\\p{Lu}\\p{Ll}+\\s+(?:St|Rd|Ave)\\b)"), QStringLiteral("Street")},
        {re("\\bSt\\."), QStringLiteral("Saint")},
        {re("\\bRd\\."), QStringLiteral("Road")},
        {re("\\bAve\\."), QStringLiteral("Avenue")},
        {re("\\bbrb\\b", QRE::CaseInsensitiveOption), QStringLiteral("be right back")},
        {re("\\bbtw\\b", QRE::CaseInsensitiveOption), QStringLiteral("by the way")},
        {re("\\bomw\\b", QRE::CaseInsensitiveOption), QStringLiteral("on my way")},
        {re("\\s*&\\s*"), QStringLiteral(" and ")},
        {re("\\$\\s*1(?![\\d.,])"), QStringLiteral("1 dollar")},
        {re("\\$\\s*(\\d+(?:,\\d{3})*)\\.(\\d{2})(?!\\d)"), QStringLiteral("\\1 dollars \\2")},
        {re("\\$\\s*(\\d+(?:[.,]\\d+)*)"), QStringLiteral("\\1 dollars")},
        {re("€\\s*(\\d+(?:,\\d{3})*)\\.(\\d{2})(?!\\d)"), QStringLiteral("\\1 euros \\2")},
        {re("€\\s*(\\d+(?:[.,]\\d+)*)|(\\d)\\s*€"), QStringLiteral("\\1\\2 euros")},
        {re("£\\s*(\\d+(?:,\\d{3})*)\\.(\\d{2})(?!\\d)"), QStringLiteral("\\1 pounds \\2")},
        {re("£\\s*(\\d+(?:[.,]\\d+)*)"), QStringLiteral("\\1 pounds")},
        {re("(\\d)\\s*mph\\b"), QStringLiteral("\\1 miles per hour")},
        {re("(\\d)\\s*(?:km/h|kmh)\\b"), QStringLiteral("\\1 kilometers per hour")},
        {re("(\\d)\\s*km\\b"), QStringLiteral("\\1 kilometers")},
        {re("(\\d)\\s*mins?\\b\\.?"), QStringLiteral("\\1 minutes")},
        {re("(\\d)\\s*°\\s*C\\b"), QStringLiteral("\\1 degrees")},
        {re("(\\d)\\s*°\\s*F\\b"), QStringLiteral("\\1 degrees Fahrenheit")},
    };
    apply(t, rules);
}

/// Splits what is longer than MaxSentence at a mark or between words.
void addSentence(QStringList &out, QString s)
{
    static const QRE readable = re("[\\p{L}\\p{N}]");
    while (s.size() > MaxSentence) {
        qsizetype cut = -1;
        for (qsizetype i = MaxSentence - 1; i > MaxSentence / 3 && cut < 0; --i)
            if (s.at(i).isSpace() && QStringLiteral(",;:").contains(s.at(i - 1)))
                cut = i;
        if (cut < 0)
            cut = s.lastIndexOf(QLatin1Char(' '), MaxSentence - 1);
        if (cut <= 0)
            cut = MaxSentence;
        const QString part = s.left(cut).trimmed();
        if (readable.match(part).hasMatch())
            out << part;
        s = s.mid(cut).trimmed();
    }
    // Only marks are nothing to read.
    if (readable.match(s).hasMatch())
        out << s;
}
}

QStringList TextFrontend::sentences(const QString &text, const QString &language)
{
    const bool de = language == QLatin1String("de");
    static const QRE space = re("\\s+([.!?,;:])");
    static const QRE manyMarks = re("([.!?,])[.!?,]+");
    static const QRE list = re("(?:(?<=\\. )|^)[-–—+]\\s+");
    static const QRE phone = re("(?<![\\d.,:/])(?:\\+|0)\\d(?:[ /()-]{0,2}\\d){4,}(?!\\d|[.,:]\\d)");
    static const QRE code = re("(?<![\\d.,:/+])\\d{5,}(?<!000)(?!\\d|[.,:]\\d|\\s*(?:€|Euro|euros|km|Kilometer|kilometers|dollars)\\b)");
    static const QRE year = re("(?<![\\d.,])1[1-9]\\d\\d(?!\\d|[.,]\\d)");
    QString t = text;
    common(t, de);
    t = withoutSymbols(t).simplified();
    t.replace(space, QStringLiteral("\\1"));
    t.replace(manyMarks, QStringLiteral("\\1"));
    t.replace(list, QString());
    each(t, phone, [&](const QRegularExpressionMatch &m) { return digits(m.captured(), QStringLiteral("plus")); });
    each(t, code, [&](const QRegularExpressionMatch &m) { return digits(m.captured(), {}); });
    if (de) {
        german(t);
        each(t, year, [](const QRegularExpressionMatch &m) {
            const int n = m.captured().toInt();
            return cardinal(n / 100) + QStringLiteral("hundert") + (n % 100 ? QLatin1Char(' ') + cardinal(n % 100) : QString());
        });
        static const QRE one = re("(?<![\\d.,\\p{L}])1(?=\\s+(?:Euro|Grad|Kilometer|Meter|Liter|Kilo|Gramm|Prozent|Tag|Monat|Jahr|Mal|mal)\\b)");
        t.replace(one, QStringLiteral("ein"));
        static const QRE thousands = re("(?<![\\d.,\\p{L}])(\\d{1,3})\\.(\\d{3})(?![\\d.]|,\\d)");
        t.replace(thousands, QStringLiteral("\\1\\2"));
        static const QRE road = re("\\b(\\p{Lu}{1,3})(?=\\d)");
        t.replace(road, QStringLiteral("\\1 "));
        static const QRE decimal = re("(?<![\\d.,])(\\d{1,6}),(\\d{1,3})(?![\\d.,]\\d|\\d)");
        each(t, decimal, [](const QRegularExpressionMatch &m) { return inWords(m.captured(1).toInt()) + QStringLiteral(" Komma ") + digits(m.captured(2), {}); });
        static const QRE number = re("(?<![\\d.,])(?:0|[1-9]\\d{0,5})(?!\\d|[.,]\\d)(?!\\p{L})");
        each(t, number, [](const QRegularExpressionMatch &m) { return inWords(m.captured().toInt()); });
    } else {
        english(t);
    }
    t = t.simplified();
    t.replace(space, QStringLiteral("\\1"));

    // The dot after an initial is no end of a sentence.
    static const QRE initial = re("(?<![\\p{L}\\d.])(\\p{Lu})\\.(?=\\s+\\p{Lu})");
    t.replace(initial, QStringLiteral("\\1"));

    QStringList out;
    qsizetype start = 0;
    for (qsizetype i = 0; i < t.size(); ++i) {
        const QChar c = t.at(i);
        if (c != QLatin1Char('.') && c != QLatin1Char('!') && c != QLatin1Char('?'))
            continue;
        qsizetype next = i + 1;
        while (next < t.size() && QStringLiteral("\"”“’)").contains(t.at(next)))
            ++next;
        if (next < t.size() && !t.at(next).isSpace())
            continue;
        addSentence(out, t.mid(start, next - start).trimmed());
        start = next;
        i = next - 1;
    }
    const QString rest = t.mid(start).trimmed();
    if (!rest.isEmpty())
        addSentence(out, rest + QLatin1Char('.'));
    return out;
}

/// Looks words up in the word lists of the system (packages wngerman and
/// wamerican), if they are installed.
void TextFrontend::lookUp(const QStringList &words)
{
    QSet<QString> wanted;
    QSet<int> sizes;
    for (const QString &w : words) {
        if (!m_known.contains(w) && !m_lexicon.contains(w)) {
            wanted.insert(w);
            sizes.insert(int(w.toUtf8().size()));
            m_known.insert(w, 0);
        }
    }
    if (wanted.isEmpty())
        return;
    const char *const lists[] = {"/usr/share/dict/ngerman", "/usr/share/dict/american-english"};
    for (int i = 0; i < 2; ++i) {
        QFile f(QString::fromLatin1(lists[i]));
        if (!f.open(QIODevice::ReadOnly))
            continue;
        const qint64 size = f.size();
        const auto *data = reinterpret_cast<const char *>(f.map(0, size));
        if (!data)
            continue;
        for (qint64 a = 0; a < size;) {
            const auto *nl = static_cast<const char *>(memchr(data + a, '\n', size_t(size - a)));
            const qint64 b = nl ? nl - data : size;
            if (sizes.contains(int(b - a))) {
                const QString w = QString::fromUtf8(data + a, b - a).toLower();
                if (wanted.contains(w))
                    m_known[w] |= 1 << i;
            }
            a = b + 1;
        }
    }
}

TextFrontend::Tag TextFrontend::tag(const QString &word) const
{
    static const QSet<QString> function{
        QStringLiteral("mit"),   QStringLiteral("dem"),   QStringLiteral("den"),  QStringLiteral("der"),   QStringLiteral("die"),  QStringLiteral("das"),
        QStringLiteral("des"),   QStringLiteral("von"),   QStringLiteral("und"),  QStringLiteral("in"),    QStringLiteral("im"),   QStringLiteral("zum"),
        QStringLiteral("zur"),   QStringLiteral("auf"),   QStringLiteral("aus"),  QStringLiteral("an"),    QStringLiteral("am"),   QStringLiteral("bei"),
        QStringLiteral("für"),   QStringLiteral("um"),    QStringLiteral("ist"),  QStringLiteral("ein"),   QStringLiteral("eine"), QStringLiteral("einen"),
        QStringLiteral("einem"), QStringLiteral("einer"), QStringLiteral("nicht"), QStringLiteral("noch"), QStringLiteral("auch"), QStringLiteral("nach"),
        QStringLiteral("vor"),   QStringLiteral("über"),  QStringLiteral("unter"), QStringLiteral("wird"), QStringLiteral("wurde"), QStringLiteral("sind"),
        QStringLiteral("hat"),   QStringLiteral("haben"), QStringLiteral("bitte"), QStringLiteral("so"),   QStringLiteral("war"),  QStringLiteral("man"),
        QStringLiteral("was"),   QStringLiteral("wo"),    QStringLiteral("du"),   QStringLiteral("es"),    QStringLiteral("er"),   QStringLiteral("wir")};
    const QString own = m_lexicon.value(word);
    if (own == QLatin1String("en"))
        return English;
    if (own == QLatin1String("de"))
        return German;
    if (own == QLatin1String("base"))
        return Base;
    if (function.contains(word))
        return Function;
    switch (m_known.value(word)) {
    case 1:
        return German;
    case 2:
        return English;
    case 3:
        return Both;
    }
    static const QRE german(QStringLiteral("[äöüß]|(sch|tz|ung$|keit$|heit$|chen$)"));
    return german.match(word).hasMatch() ? German : Unknown;
}

QList<TextFrontend::Span> TextFrontend::spans(const QString &sentence, const QString &base)
{
    static const QRE token(QStringLiteral("[\\p{L}\\p{N}']+|[^\\p{L}\\p{N}']+"));
    static const QRE englishSpelling(QStringLiteral("(^sh|sh$|^wh|[ae]y$|ght)"));
    // An English sentence is read by the English voice as it is; German
    // names in it only need the lexicon.
    if (base != QLatin1String("de"))
        return {{base, sentence}};
    QStringList tokens;
    QList<int> words;
    QStringList lower;
    for (auto it = token.globalMatch(sentence); it.hasNext();) {
        const QString t = it.next().captured();
        if (t.at(0).isLetter() || t.at(0) == QLatin1Char('\'')) {
            words << int(tokens.size());
            lower << (m_lexicon.contains(t) ? t : t.toLower());
        }
        tokens << t;
    }
    lookUp(lower);
    enum { None = -1, De = 0, En = 1 };
    QList<int> language(words.size(), None);
    // "GPS", "PDF": letters, said as in the language of the sentence.
    const bool shouting = sentence.toUpper() == sentence;
    const auto letters = [&](int k) {
        const QString &t = tokens.at(words.at(k));
        return !shouting && t.size() > 1 && t.size() < 6 && t.toUpper() == t && !m_lexicon.contains(lower.at(k));
    };
    QList<Tag> tags;
    const auto separator = [&](int k) { return k > 0 ? QStringList(tokens.mid(words.at(k - 1) + 1, words.at(k) - words.at(k - 1) - 1)).join(QString()) : QStringLiteral(" "); };
    for (int k = 0; k < words.size(); ++k) {
        tags << (letters(k) ? Base : tag(lower.at(k)));
        switch (tags.last()) {
        case German:
        case Base:
            language[k] = De;
            break;
        case English:
            language[k] = En;
            break;
        case Function:
            // "Drive-in", "Check-in"
            language[k] = k > 0 && separator(k) == QLatin1String("-") && language.at(k - 1) == En ? En : De;
            break;
        default:
            break;
        }
    }
    for (int k = 0; k < words.size(); ++k) {
        if (language.at(k) != None)
            continue;
        const int previous = k > 0 ? language.at(k - 1) : None;
        int next = None;
        for (int n = k + 1; n < words.size() && next == None; ++n)
            next = language.at(n);
        const QString before = separator(k);
        if (tags.at(k) == Unknown) {
            const bool spelling = englishSpelling.match(lower.at(k)).hasMatch();
            // A name between English words, or English by its spelling;
            // only signs that German names and compounds do not have.
            language[k] = (previous == En && next == En) || spelling ? En : De;
        } else {
            // A word of both languages follows its neighbours.
            language[k] = previous == En && (next == En || before == QLatin1String("-") || (next == None && !before.contains(QLatin1Char(',')))) ? En : De;
        }
    }
    QList<Span> out;
    int k = 0;
    int current = De;
    QString text;
    for (int i = 0; i < tokens.size(); ++i) {
        if (k < words.size() && words.at(k) == i) {
            const int l = language.at(k);
            if (l != current && !text.trimmed().isEmpty()) {
                out << Span{current == De ? QStringLiteral("de") : QStringLiteral("en"), text};
                text.clear();
            }
            current = l;
            text += m_spoken.value(lower.at(k++), tokens.at(i));
        } else {
            text += tokens.at(i);
        }
    }
    if (!text.isEmpty())
        out << Span{current == De ? QStringLiteral("de") : QStringLiteral("en"), text};
    return out;
}

/// English sounds in those a German voice knows, as Germans say loan
/// words. native: sounds of espeak's German voice, which reads some words in
/// English by itself; what it writes for German stays.
static QString toGerman(QString ipa, bool native)
{
    using Map = QList<std::pair<QString, QString>>;
    static const Map onlyEnglish{
        {QStringLiteral("ɜː"), QStringLiteral("œː")}, {QStringLiteral("əʊ"), QStringLiteral("oː")}, {QStringLiteral("oʊ"), QStringLiteral("oː")},
        {QStringLiteral("eə"), QStringLiteral("ɛː")}, {QStringLiteral("ɪə"), QStringLiteral("iːɐ")}, {QStringLiteral("ʊə"), QStringLiteral("uːɐ")},
        {QStringLiteral("æ"), QStringLiteral("ɛ")},   {QStringLiteral("ð"), QStringLiteral("d")},   {QStringLiteral("ɒ"), QStringLiteral("ɔ")},
        {QStringLiteral("ɹ"), QStringLiteral("r")},   {QStringLiteral("ʌ"), QStringLiteral("a")},   {QStringLiteral("θ"), QStringLiteral("s")},
        {QStringLiteral("w"), QStringLiteral("v")},   {QStringLiteral("ʔ"), QString()},             {QStringLiteral("ɚ"), QStringLiteral("ɐ")},
        {QStringLiteral("ᵻ"), QStringLiteral("ɪ")}};
    static const Map english{{QStringLiteral("ɜ"), QStringLiteral("ɐ")}, {QStringLiteral("ɾ"), QStringLiteral("t")}};
    ipa = ipa.normalized(QString::NormalizationForm_C);
    for (const auto &[a, b] : onlyEnglish)
        ipa.replace(a, b);
    if (!native)
        for (const auto &[a, b] : english)
            ipa.replace(a, b);
    // The German voice swallows this sound after a consonant: "drei" is
    // heard as "ei", with the other r it is not.
    static const QRE cluster(QStringLiteral("(?<=[bdfɡkptvʃ])ɾ"));
    ipa.replace(cluster, QStringLiteral("r"));
    return ipa;
}

QString TextFrontend::phonemes(const QString &sentence, const QString &base, const QString &voice)
{
    static const QRE marks(QStringLiteral("[,;:.!?]+(?=[\\s\"”“’)]|$)|\\s[-–—]\\s|[()\"„“”]"));
    static const QHash<QString, QString> voices{{QStringLiteral("de"), QStringLiteral("de")}, {QStringLiteral("en"), QStringLiteral("en-gb-x-rp")}};
    QString out;
    const auto add = [&](const QString &text, const QString &language) {
        if (text.trimmed().isEmpty())
            return;
        QString ipa = Phonemes::ipa(language == base && !voice.isEmpty() ? voice : voices.value(language, language), text);
        if (ipa.isEmpty())
            return;
        if (base == QLatin1String("de"))
            ipa = toGerman(ipa, language == base);
        if (!out.isEmpty() && !out.endsWith(QLatin1Char(' ')))
            out += QLatin1Char(' ');
        out += ipa;
    };
    const auto pause = [&out](QChar mark) {
        if (!out.isEmpty() && !QStringLiteral(".!?,;:").contains(out.back()))
            out += mark;
    };
    const QList<Span> parts = spans(sentence, base);
    for (qsizetype i = 0; i < parts.size(); ++i) {
        const Span &span = parts.at(i);
        int start = 0;
        for (auto it = marks.globalMatch(span.text); it.hasNext();) {
            const auto m = it.next();
            add(span.text.mid(start, m.capturedStart() - start), span.language);
            start = int(m.capturedEnd());
            const QChar c = m.captured().trimmed().at(0);
            if (QStringLiteral(".!?,;:").contains(c))
                pause(c);
            else if (m.captured().size() == 3 || c == QLatin1Char('('))
                pause(QLatin1Char(','));
        }
        const QString rest = span.text.mid(start);
        add(rest, span.language);
        // espeak stresses the last word of what it is given; before a word
        // of the other language a "von" or "mit" is not the last.
        if (i + 1 < parts.size() && span.language == QLatin1String("de") && !rest.trimmed().isEmpty()) {
            const QString last = rest.simplified().section(QLatin1Char(' '), -1).toLower();
            if (tag(last) == Function) {
                const qsizetype word = out.lastIndexOf(QLatin1Char(' ')) + 1;
                QString ipa = out.mid(word);
                ipa.remove(QChar(0x02C8)).remove(QChar(0x02CC));
                out = out.left(word) + ipa;
            }
        }
    }
    return out;
}
