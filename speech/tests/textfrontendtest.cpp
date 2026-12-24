// SPDX-License-Identifier: GPL-3.0-or-later
#include "phonemes.h"
#include "textfrontend.h"

#include <QTest>

using namespace Qt::StringLiterals;

/// The texts as they are read, without a voice and without the word lists
/// of the system.
class TextFrontendTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void sentences_data()
    {
        QTest::addColumn<QString>("language");
        QTest::addColumn<QString>("text");
        QTest::addColumn<QStringList>("expected");
        const auto de = [](const char *name, const char *text, const QStringList &expected) {
            QTest::newRow(name) << QStringLiteral("de") << QString::fromUtf8(text) << expected;
        };
        const auto en = [](const char *name, const char *text, const QStringList &expected) {
            QTest::newRow(name) << QStringLiteral("en") << QString::fromUtf8(text) << expected;
        };
        de("empty", "", {});
        de("marks only", " ... !? \n", {});
        de("emoji only", "😀👍🏽 ❤️", {});
        de("no mark at the end", "Bin da", {u"Bin da."_s});
        de("many marks", "Kommst du???? Ja!!!", {u"Kommst du?"_s, u"Ja!"_s});
        de("lines", "Einkaufen:\n- Milch\n- Brot", {u"Einkaufen:."_s, u"Milch."_s, u"Brot."_s});
        de("emoji between sentences", "Bin da 😊 Bis dann 👋", {u"Bin da, Bis dann."_s});
        de("emoji before a mark", "Super 😀!", {u"Super!"_s});
        de("digits in frames", "1️⃣ Milch", {u"eins Milch."_s});
        de("smileys", "Ok :-) bis dann ;) <3", {u"Ok bis dann."_s});
        de("formatting", "*Bitte* _sofort_", {u"Bitte sofort."_s});
        de("link", "Schau: https://example.org/a?b=1&c=2.", {u"Schau: Link."_s});
        de("link without scheme", "Auf www.example.org, dort", {u"Auf Link, dort."_s});
        de("address", "An info@example.org bitte", {u"An info ät example Punkt org bitte."_s});
        de("other script", "Привет, как дела?", {u"Text in anderer Schrift."_s});
        de("time", "Um 14:30 Uhr", {u"Um vierzehn Uhr dreißig."_s});
        de("time with a dot", "Um 18.05 Uhr, nicht um 9:00", {u"Um achtzehn Uhr fünf, nicht um neun Uhr."_s});
        de("time span", "Von 13:00-15:00 Uhr", {u"Von dreizehn Uhr bis fünfzehn Uhr."_s});
        de("result", "Es steht 3:2", {u"Es steht drei zu zwei."_s});
        de("date", "Am 24.12. und am 1.1.2027", {u"Am vierundzwanzigsten Dezember und am ersten Januar zweitausend siebenundzwanzig."_s});
        de("date in the nominative", "Der 3. Mai", {u"Der dritte Mai."_s});
        de("number at the end of a sentence", "Kapitel 3. Danach Pause.", {u"Kapitel drei."_s, u"Danach Pause."_s});
        de("year", "Seit 1998", {u"Seit neunzehnhundert achtundneunzig."_s});
        de("money", "3,50 € und 1.250 Euro", {u"drei Euro fünfzig und eintausend zweihundert fünfzig Euro."_s});
        de("units", "-5 °C, 120 km/h, 1 h", {u"minus fünf Grad, einhundert zwanzig Kilometer pro Stunde, eine Stunde."_s});
        de("decimals", "21,5 Grad, 1 %", {u"einundzwanzig Komma fünf Grad, ein Prozent."_s});
        de("phone number", "0171 2345678", {u"null eins sieben eins, zwei drei vier, fünf sechs sieben acht."_s});
        de("code", "Code 482913", {u"Code vier acht zwei, neun eins drei."_s});
        de("road", "Auf der A7", {u"Auf der A sieben."_s});
        de("abbreviations", "Dr. Alt hat z.B. am Montag bzw. ca. 5 Min. Zeit", {u"Doktor Alt hat zum Beispiel am Montag beziehungsweise zirka fünf Minuten Zeit."_s});
        de("initials", "J. S. Bach", {u"J S Bach."_s});
        en("english time", "At 14:30.", {u"At 14:30."_s});
        en("english money", "$3.50 or €20", {u"3 dollars 50 or 20 euros."_s});
        en("english title", "Dr. Jones, Main St. 5", {u"Doctor Jones, Main Street 5."_s});
        en("english link", "See https://example.org/x now", {u"See link now."_s});
    }

    void sentences()
    {
        QFETCH(QString, language);
        QFETCH(QString, text);
        QFETCH(QStringList, expected);
        QCOMPARE(TextFrontend::sentences(text, language), expected);
    }

    void longText()
    {
        const auto check = [](const QString &text) {
            const QStringList list = TextFrontend::sentences(text, QStringLiteral("de"));
            QVERIFY(list.size() > 1);
            for (const QString &s : list)
                QVERIFY2(s.size() <= 201, qPrintable(s));
            QString all = list.join(QString());
            QCOMPARE(all.count(QLatin1Char('w')), text.count(QLatin1Char('w')));
        };
        check(QStringLiteral("wort ").repeated(400));
        check(QStringLiteral("eins, zwei, ").repeated(100));
        check(QString(900, QLatin1Char('w')));
    }

    void spans()
    {
        TextFrontend f(QStringLiteral(LINAUTO_LEXICON));
        const QString de = QStringLiteral("de");
        const QString en = QStringLiteral("en");
        QCOMPARE(f.spans(u"Das Meeting mit dem Team"_s, de),
                 (QList<TextFrontend::Span>{{de, u"Das "_s}, {en, u"Meeting "_s}, {de, u"mit dem "_s}, {en, u"Team"_s}}));
        // Letters, names and what is written the way it is read
        QCOMPARE(f.spans(u"Der ICE und Ruth"_s, de), (QList<TextFrontend::Span>{{de, u"Der I C E und Ruth"_s}}));
        QCOMPARE(f.spans(u"Im Homeoffice"_s, de), (QList<TextFrontend::Span>{{de, u"Im "_s}, {en, u"home office"_s}}));
        // German names look English to simple rules.
        QCOMPARE(f.spans(u"Von Kowalska"_s, de).size(), 1);
        QCOMPARE(f.spans(u"The Team"_s, en), (QList<TextFrontend::Span>{{en, u"The Team"_s}}));
    }

    void phonemes()
    {
        if (!Phonemes::available())
            QSKIP("no espeak-ng data");
        TextFrontend f(QStringLiteral(LINAUTO_LEXICON));
        const QString mixed = f.phonemes(u"Das Update, bitte!"_s, QStringLiteral("de"));
        QVERIFY2(mixed.contains(u"ˈapdeɪt,"_s), qPrintable(mixed));
        QVERIFY(mixed.endsWith(QLatin1Char('!')));
        QVERIFY(!f.phonemes(u"Um drei"_s, QStringLiteral("de")).contains(u"dɾ"_s));
        // The American voice has other sounds than the British one.
        QVERIFY(f.phonemes(u"go"_s, QStringLiteral("en"), QStringLiteral("en-us")).contains(u"oʊ"_s));
        QVERIFY(Phonemes::ipa(QStringLiteral("no-such-voice"), QStringLiteral("a")).isEmpty());
    }
};

QTEST_GUILESS_MAIN(TextFrontendTest)
#include "textfrontendtest.moc"
