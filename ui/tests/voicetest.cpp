// SPDX-License-Identifier: GPL-3.0-or-later
// The voice commands with sentences as the recogniser writes them, and the
// conversation with a recogniser that says what the test wants.
#include "speechinput.h"
#include "voice.h"

#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

class FakeInput : public SpeechInput
{
public:
    QStringList languages() const override { return m_languages; }
    void start(const QString &language, bool single, bool) override
    {
        m_active = true;
        ++starts;
        lastLanguage = language;
        lastSingle = single;
    }
    void stop() override { end({}); }
    void cancel() override { m_active = false; }
    void say(const QString &text)
    {
        QVERIFY(m_active);
        Q_EMIT final(text);
        end({});
    }
    void end(const QString &error)
    {
        if (!m_active)
            return;
        m_active = false;
        Q_EMIT finished(error);
    }
    QStringList m_languages{QStringLiteral("de")};
    int starts = 0;
    QString lastLanguage;
    bool lastSingle = false;
};

static QVariantMap contact(const QString &name, const QStringList &numbers)
{
    QVariantList n;
    for (const QString &s : numbers)
        n << QVariantMap{{QStringLiteral("number"), s}, {QStringLiteral("label"), QStringLiteral("Mobile")}};
    return {{QStringLiteral("title"), name}, {QStringLiteral("numbers"), n}};
}

static QVariantList people()
{
    return {contact(QStringLiteral("Ute Schneider"), {QStringLiteral("0301"), QStringLiteral("0302")}), contact(QStringLiteral("Ute Koch"), {QStringLiteral("0303")}),
            contact(QStringLiteral("Uwe Tischler"), {QStringLiteral("0304")}),                          contact(QStringLiteral("Thomas Müller"), {QStringLiteral("0305")}),
            contact(QStringLiteral("Anna Berger"), {QStringLiteral("0306")}),                           contact(QStringLiteral("Mama"), {QStringLiteral("0307")}),
            contact(QStringLiteral("Agnieszka Kowalczyk"), {QStringLiteral("0308")}),                   contact(QStringLiteral("Moritz Hoffmann"), {QStringLiteral("0309")})};
}

static std::shared_ptr<const NameIndex> index(const QString &language = QStringLiteral("de"))
{
    QList<NameIndex::Person> persons;
    for (const QVariant &c : people())
        persons << NameIndex::Person{c.toMap().value(QStringLiteral("title")).toString(), {}, {}, 0};
    return NameIndex::build(persons, language);
}

class VoiceTest : public QObject
{
    Q_OBJECT

private:
    QTemporaryDir m_dir;
    struct Talk {
        explicit Talk(const QString &file)
            : memory(file)
            , voice(&input, nullptr, &memory)
            , done(&voice, &Voice::done)
            , closed(&voice, &Voice::closed)
        {
            voice.setLanguage(QStringLiteral("de"));
            voice.setContacts(people());
        }
        QStringList titles() const
        {
            QStringList out;
            for (const QVariant &r : voice.rows())
                out << r.toMap().value(QStringLiteral("title")).toString();
            return out;
        }
        FakeInput input;
        VoiceMemory memory;
        Voice voice;
        QSignalSpy done;
        QSignalSpy closed;
    };
    int m_files = 0;
    QString file() { return m_dir.filePath(QStringLiteral("names%1.json").arg(++m_files)); }

private Q_SLOTS:
    void commands_data()
    {
        QTest::addColumn<QString>("language");
        QTest::addColumn<QString>("heard");
        QTest::addColumn<int>("kind");
        QTest::addColumn<QString>("text");
        const auto row = [](const char *language, const char *heard, int kind, const char *text = "") {
            QTest::newRow(heard) << QString::fromLatin1(language) << QString::fromUtf8(heard) << kind << QString::fromUtf8(text);
        };
        row("de", "Anrufen Ute .", VoiceCommand::Call, "Ute");
        row("de", "Hof Moritz Hoffmann an .", VoiceCommand::Call, "Moritz Hoffmann");
        row("de", "Einrufen Mamma .", VoiceCommand::Call, "Mama");
        row("de", "Anrufen Agnischka Kowaltschick .", VoiceCommand::Call, "Agnieszka Kowalczyk");
        row("de", "Anrufen .", VoiceCommand::Call);
        row("de", "Anrufen 0171 23 45", VoiceCommand::Call, "01712345");
        row("de", "Nachricht an Thomas Maller .", VoiceCommand::Message, "Thomas Müller");
        row("de", "Schreibe eine Nachricht an Anna Berger .", VoiceCommand::Message, "Anna Berger");
        row("de", "Leas vor .", VoiceCommand::Read);
        row("de", "Spiele Queen .", VoiceCommand::Play, "Queen");
        row("de", "Spiele das Album Abbey Road .", VoiceCommand::Play, "Abbey Road");
        row("de", "Spielerammstein .", VoiceCommand::Play, "rammstein");
        row("de", "Spiele Musik .", VoiceCommand::Resume);
        row("de", "Musik weiter .", VoiceCommand::Resume);
        row("de", "Passe .", VoiceCommand::Pause);
        row("de", "Nächstes Lied .", VoiceCommand::Next);
        row("de", "Vorheriger Titel", VoiceCommand::Previous);
        row("de", "Hilfe .", VoiceCommand::Help);
        row("de", "Wir hätten vorher anhalten sollen .", VoiceCommand::None);
        row("de", " . ", VoiceCommand::None);
        row("en", "Call Anna Berger.", VoiceCommand::Call, "Anna Berger");
        row("en", "Message to Anna.", VoiceCommand::Message, "Anna Berger");
        row("en", "Play Queen.", VoiceCommand::Play, "Queen");
        row("en", "Next song.", VoiceCommand::Next);
        row("en", "Read my messages.", VoiceCommand::Read);
    }
    void commands()
    {
        QFETCH(QString, language);
        QFETCH(QString, heard);
        QFETCH(int, kind);
        QFETCH(QString, text);
        const auto idx = index(language);
        const VoiceCommand c = VoiceCommands::parse(heard, language, idx.get());
        QCOMPARE(int(c.kind), kind);
        const bool persons = !c.hits.isEmpty();
        if (persons)
            QVERIFY2(idx->persons().at(c.hits.first().person).name.startsWith(text), qPrintable(idx->persons().at(c.hits.first().person).name));
        else
            QCOMPARE(c.text, text);
    }

    void choices()
    {
        const QStringList names{QStringLiteral("Anna Berger"), QStringLiteral("Uwe Koch"), QStringLiteral("Tim Braun")};
        const auto number = [&](const char *heard, const QStringList &n) { return VoiceCommands::choice(QString::fromUtf8(heard), QStringLiteral("de"), 3, n).number; };
        QCOMPARE(number("Zwei .", names), 2);
        QCOMPARE(number("Nummer drei .", names), 3);
        QCOMPARE(number("2.", names), 2);
        QCOMPARE(number("Heinz .", names), 1);
        // Not in the list.
        QCOMPARE(number("Fünf .", names), 0);
        // The name of a row counts more than a word that sounds like it.
        QCOMPARE(int(VoiceCommands::choice(QStringLiteral("Heinz ."), QStringLiteral("de"), 2, {QStringLiteral("Heinz Huber"), QStringLiteral("Uwe Koch")}).kind), int(VoiceChoice::Name));
        QCOMPARE(int(VoiceCommands::choice(QStringLiteral("Abbrechen ."), QStringLiteral("de"), 3, names).kind), int(VoiceChoice::Cancel));
        QCOMPARE(int(VoiceCommands::confirmation(QStringLiteral("Senden ."), QStringLiteral("de")).kind), int(VoiceChoice::Send));
        QCOMPARE(int(VoiceCommands::confirmation(QStringLiteral("Beenden ."), QStringLiteral("de")).kind == VoiceChoice::Send), 0);
    }

    void call()
    {
        Talk t(file());
        t.voice.setCalls({}, {QStringLiteral("0302")});
        t.voice.press();
        QCOMPARE(t.voice.mode(), QStringLiteral("command"));
        QVERIFY(t.voice.listening());
        t.input.say(QStringLiteral("Anrufen Ute Schneider ."));
        QTRY_COMPARE(t.voice.mode(), QStringLiteral("choose"));
        // Both numbers, the one used last first; and nothing is called yet.
        QCOMPARE(t.titles(), QStringList({QStringLiteral("Ute Schneider"), QStringLiteral("Ute Schneider")}));
        QCOMPARE(t.done.size(), 0);
        QTRY_VERIFY(t.voice.listening());
        t.input.say(QStringLiteral("Eins ."));
        QCOMPARE(t.done.size(), 1);
        QCOMPARE(t.done.first().at(0).toString(), QStringLiteral("call"));
        QCOMPARE(t.done.first().at(1).toMap().value(QStringLiteral("number")).toString(), QStringLiteral("0302"));
        QCOMPARE(t.voice.mode(), QString());
        QCOMPARE(t.closed.size(), 1);
        // Understood at once: nothing to learn.
        QVERIFY(t.memory.names().isEmpty());
    }

    void firstNameAndInitials()
    {
        Talk t(file());
        t.voice.setCalls({{QStringLiteral("Ute Koch"), 3}}, {});
        t.voice.press();
        t.input.say(QStringLiteral("Anrufen Ute ."));
        QTRY_COMPARE(t.voice.mode(), QStringLiteral("choose"));
        // The one called more often first.
        QCOMPARE(t.titles().mid(0, 2), QStringList({QStringLiteral("Ute Koch"), QStringLiteral("Ute Schneider")}));
        // A number that was not understood changes nothing.
        const QStringList before = t.titles();
        t.input.say(QStringLiteral("Deich ."));
        QTRY_VERIFY(t.voice.listening());
        QCOMPARE(t.titles(), before);
        // Letters narrow it down.
        t.input.say(QStringLiteral("U S ."));
        QTRY_COMPARE(t.titles().value(0), QStringLiteral("Ute Schneider"));
        QCOMPARE(t.voice.mode(), QStringLiteral("choose"));
        t.voice.close();
        // Initials alone.
        t.voice.press();
        t.input.say(QStringLiteral("Anrufen U T ."));
        QTRY_COMPARE(t.voice.mode(), QStringLiteral("choose"));
        QVERIFY(t.titles().contains(QStringLiteral("Uwe Tischler")));
        QVERIFY(t.titles().contains(QStringLiteral("Ute Koch")));
    }

    void missingName()
    {
        Talk t(file());
        t.voice.press();
        t.input.say(QStringLiteral("Anrufen ."));
        QTRY_VERIFY(t.voice.listening());
        QCOMPARE(t.voice.mode(), QStringLiteral("command"));
        t.input.say(QStringLiteral("Mama ."));
        QTRY_COMPARE(t.voice.mode(), QStringLiteral("choose"));
        QCOMPARE(t.titles().value(0), QStringLiteral("Mama"));
    }

    void learns()
    {
        const QString path = file();
        Talk t(path);
        t.voice.press();
        t.input.say(QStringLiteral("Anrufen Tanger Burger ."));
        QTRY_COMPARE(t.voice.mode(), QStringLiteral("choose"));
        const int row = int(t.titles().indexOf(QStringLiteral("Anna Berger"))) + 1;
        QVERIFY(row > 0);
        t.voice.choose(row);
        QCOMPARE(t.memory.heard(QStringLiteral("Anna Berger")), QStringList{QStringLiteral("Anrufen Tanger Burger .")});
        t.voice.press();
        t.input.say(QStringLiteral("Anrufen Tanger Burger ."));
        QTRY_COMPARE(t.voice.mode(), QStringLiteral("choose"));
        // First, but still asked for.
        QCOMPARE(t.titles().first(), QStringLiteral("Anna Berger"));
        QCOMPARE(t.done.size(), 1);
        // Another program sees it, and can delete it.
        VoiceMemory other(path);
        QCOMPARE(other.names(), QStringList{QStringLiteral("Anna Berger")});
        other.forget(QStringLiteral("Anna Berger"), QStringLiteral("Anrufen Tanger Burger ."));
        QVERIFY(VoiceMemory(path).names().isEmpty());
    }

    void nickname()
    {
        Talk t(file());
        t.memory.setNickname(QStringLiteral("Agnieszka Kowalczyk"), QStringLiteral("Chefin"));
        t.voice.setContacts({});
        t.voice.setContacts(people());
        t.voice.press();
        t.input.say(QStringLiteral("Ruf Chefin an ."));
        QTRY_COMPARE(t.voice.mode(), QStringLiteral("choose"));
        QCOMPARE(t.titles().first(), QStringLiteral("Agnieszka Kowalczyk"));
    }

    void message()
    {
        Talk t(file());
        t.voice.press();
        t.input.say(QStringLiteral("Nachricht an Thomas Müller ."));
        QTRY_COMPARE(t.voice.mode(), QStringLiteral("choose"));
        t.input.say(QStringLiteral("Ja ."));
        QCOMPARE(t.voice.mode(), QStringLiteral("dictate"));
        QVERIFY(!t.input.lastSingle);
        t.input.say(QStringLiteral("Ich komme später."));
        QCOMPARE(t.voice.mode(), QStringLiteral("confirm"));
        QCOMPARE(t.voice.heard(), QStringLiteral("Ich komme später."));
        QCOMPARE(t.done.size(), 0);
        // An answer does not take the place of the message.
        Q_EMIT t.input.partial(QStringLiteral("Abich."));
        QCOMPARE(t.voice.heard(), QStringLiteral("Ich komme später."));
        // Neither silence nor something else sends it.
        t.input.end({});
        QCOMPARE(t.voice.mode(), QStringLiteral("confirm"));
        t.voice.press();
        t.input.say(QStringLiteral("Beenden ."));
        QCOMPARE(t.done.size(), 0);
        t.input.say(QStringLiteral("Nochmal ."));
        QCOMPARE(t.voice.mode(), QStringLiteral("dictate"));
        t.input.say(QStringLiteral("Bin gleich da."));
        t.input.say(QStringLiteral("Senden ."));
        QCOMPARE(t.done.size(), 1);
        const QVariantMap d = t.done.first().at(1).toMap();
        QCOMPARE(t.done.first().at(0).toString(), QStringLiteral("message"));
        QCOMPARE(d.value(QStringLiteral("number")).toString(), QStringLiteral("0305"));
        QCOMPARE(d.value(QStringLiteral("text")).toString(), QStringLiteral("Bin gleich da."));
    }

    void dictation()
    {
        Talk t(file());
        t.voice.dictate(QStringLiteral("Anna"), true);
        t.input.say(QStringLiteral("Alles klar."));
        QCOMPARE(t.voice.mode(), QStringLiteral("confirm"));
        t.voice.send();
        QCOMPARE(t.done.takeFirst().at(0).toString(), QStringLiteral("dictated"));
        t.voice.dictate(QStringLiteral("Search"), false);
        t.input.say(QStringLiteral("Queen"));
        QCOMPARE(t.done.first().at(1).toMap().value(QStringLiteral("text")).toString(), QStringLiteral("Queen"));
        QCOMPARE(t.voice.mode(), QString());
    }

    void music()
    {
        Talk t(file());
        t.voice.press();
        t.input.say(QStringLiteral("Spiele Queen ."));
        QTRY_COMPARE(t.done.size(), 1);
        QCOMPARE(t.voice.mode(), QStringLiteral("busy"));
        QVariantList rows;
        for (int i = 0; i < 7; ++i)
            rows << QVariantMap{{QStringLiteral("title"), QStringLiteral("Song %1").arg(i)}};
        t.voice.offer(QStringLiteral("Results"), rows);
        QCOMPARE(t.voice.rows().size(), 5);
        t.input.say(QStringLiteral("Weiter ."));
        QCOMPARE(t.titles(), QStringList({QStringLiteral("Song 5"), QStringLiteral("Song 6")}));
        t.input.say(QStringLiteral("Zwei ."));
        QCOMPARE(t.done.last().at(0).toString(), QStringLiteral("chosen"));
        QCOMPARE(t.done.last().at(1).toMap().value(QStringLiteral("index")).toInt(), 6);
    }

    void chatter()
    {
        // Passengers that talk on do not keep the microphone open.
        Talk t(file());
        t.voice.press();
        t.input.say(QStringLiteral("Anrufen Ute ."));
        QTRY_COMPARE(t.voice.mode(), QStringLiteral("choose"));
        const QStringList before = t.titles();
        for (int i = 0; i < 3; ++i) {
            QTRY_VERIFY(t.voice.listening());
            t.input.say(QStringLiteral("Deich ."));
        }
        QTest::qWait(300);
        QVERIFY(!t.voice.listening());
        QCOMPARE(t.titles(), before);
        // The list stays, and the button listens again.
        t.voice.press();
        QVERIFY(t.voice.listening());
        t.input.say(QStringLiteral("Eins ."));
        QCOMPARE(t.done.size(), 1);
    }

    void failures()
    {
        Talk t(file());
        t.voice.press();
        t.input.end(QStringLiteral("no microphone"));
        QCOMPARE(t.voice.mode(), QStringLiteral("notice"));
        t.voice.close();
        t.voice.press();
        t.input.end({});
        QCOMPARE(t.voice.mode(), QStringLiteral("notice"));
        t.voice.close();
        // Closed while the sentence is worked on: nothing comes after it.
        t.voice.press();
        t.input.say(QStringLiteral("Pause ."));
        t.voice.close();
        QTest::qWait(300);
        QCOMPARE(t.done.size(), 0);
        QCOMPARE(t.voice.mode(), QString());
        // Contacts that change under a list do not change what it means.
        t.voice.press();
        t.input.say(QStringLiteral("Anrufen Mama ."));
        QTRY_COMPARE(t.voice.mode(), QStringLiteral("choose"));
        t.voice.setContacts({});
        t.voice.choose(1);
        QCOMPARE(t.done.first().at(1).toMap().value(QStringLiteral("number")).toString(), QStringLiteral("0307"));
        // Without a model there are no voice commands.
        t.input.m_languages.clear();
        t.voice.setLanguage(QStringLiteral("de"));
        QVERIFY(!t.voice.available());
        t.voice.press();
        QCOMPARE(t.voice.mode(), QString());
    }
};

QTEST_GUILESS_MAIN(VoiceTest)
#include "voicetest.moc"
