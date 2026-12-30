// SPDX-License-Identifier: GPL-3.0-or-later
#include "callhistory.h"
#include "contacts.h"
#include "phonenumber.h"
#include "sims.h"
#include "sms.h"
#include "vitals.h"

#include <QTest>

class SourcesTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void numberKeys()
    {
        QCOMPARE(PhoneNumber::key(QStringLiteral("+49 151 12345678")), PhoneNumber::key(QStringLiteral("015112345678")));
        QCOMPARE(PhoneNumber::key(QStringLiteral("22222")), QStringLiteral("22222"));
        QCOMPARE(PhoneNumber::normalized(QStringLiteral("+49 (151) 123-45")), QStringLiteral("+4915112345"));
        const auto dialled = [](const char16_t *number) { return PhoneNumber::normalized(QString::fromUtf16(number)); };
        QCOMPARE(dialled(u"+49 (0)151 12345"), QStringLiteral("+4915112345"));
        QCOMPARE(dialled(u"+49(0) 151/12345"), QStringLiteral("+4915112345"));
        QCOMPARE(dialled(u"0049 (0) 151 12345"), QStringLiteral("004915112345"));
        QCOMPARE(dialled(u"+39 (0)6 12345"), QStringLiteral("+390612345"));
        QCOMPARE(dialled(u"(0) 151 12345"), QStringLiteral("015112345"));
        QCOMPARE(dialled(u"(030) 1234567"), QStringLiteral("0301234567"));
        QCOMPARE(dialled(u"030 1234567,,42"), QStringLiteral("0301234567"));
        QCOMPARE(dialled(u"\u0660\u0661\u0662"), QStringLiteral("012"));
        QCOMPARE(dialled(u"110"), QStringLiteral("110"));
        QVERIFY(PhoneNumber::isCode(QStringLiteral("*100#")));
        QVERIFY(!PhoneNumber::isCode(QStringLiteral("+49 (0)151 12345")));
    }

    void spacebarMaps()
    {
        const QDateTime t = QDateTime(QDate(2026, 12, 4), QTime(14, 2));
        const SmsChat c = SpacebarSms::chatFromMap({{QStringLiteral("phoneNumberList"), QStringLiteral("+4915100000001~+4915100000002")},
                                                     {QStringLiteral("unreadMessages"), QStringLiteral("2")},
                                                     {QStringLiteral("lastMessage"), QStringLiteral("Hallo")},
                                                     {QStringLiteral("lastDateTime"), t.toString()},
                                                     {QStringLiteral("lastSentByMe"), QStringLiteral("0")}});
        QCOMPARE(c.numbers.size(), 2);
        QCOMPARE(c.unread, 2);
        QCOMPARE(c.lastTime, t);
        QVERIFY(!c.lastSentByMe);
        const SmsMessage m = SpacebarSms::messageFromMap({{QStringLiteral("id"), QStringLiteral("abc")},
                                                          {QStringLiteral("text"), QStringLiteral("Bin unterwegs")},
                                                          {QStringLiteral("datetime"), t.toString()},
                                                          {QStringLiteral("sentByMe"), QStringLiteral("1")},
                                                          {QStringLiteral("deliveryStatus"), QStringLiteral("4")}});
        QVERIFY(m.sentByMe);
        QCOMPARE(m.state, 4);
        QCOMPARE(m.time, t);
    }

    void dialerRecords()
    {
        // Structure with a dictionary, as the telephony service sends it
        const QVariantMap dict{{QStringLiteral("communicationWith"), QStringLiteral("+4915100000001")},
                               {QStringLiteral("direction"), 1},
                               {QStringLiteral("account"), QStringLiteral("8900")},
                               {QStringLiteral("startedAt"), qlonglong(1796400000)},
                               {QStringLiteral("duration"), 0}};
        CallRecord r = DialerCallHistory::fromDBus(QVariantList{dict});
        QCOMPARE(r.number, QStringLiteral("+4915100000001"));
        QVERIFY(r.incoming);
        QVERIFY(r.missed);
        QVERIFY(!r.unanswered);
        QCOMPARE(r.sim, QStringLiteral("8900"));
        // Fields as in the interface description
        const QVariantList fields{QStringLiteral("1"), QStringLiteral("tel"), QString(), QStringLiteral("8901"), QStringLiteral("0301234567"),
                                  QVariantList{2}, QVariantList{7}, QVariantList{4}, 0, qlonglong(1796400000), 75};
        r = DialerCallHistory::fromDBus(fields);
        QCOMPARE(r.number, QStringLiteral("0301234567"));
        QVERIFY(!r.incoming);
        QVERIFY(!r.missed);
        QCOMPARE(r.duration, 75);
        QCOMPARE(r.sim, QStringLiteral("8901"));
        QVERIFY(!r.unanswered);
        // Outgoing without a conversation: not reached, not missed
        QVariantMap failed = dict;
        failed.insert(QStringLiteral("direction"), 2);
        r = DialerCallHistory::fromDBus(QVariantList{failed});
        QVERIFY(r.unanswered);
        QVERIFY(!r.missed);
    }

    void receptionOfTheSims()
    {
        const auto sim = [](int slot, int state, int signal, uint technologies, bool card = true) {
            Sim s;
            s.modem = QStringLiteral("/modem/%1").arg(slot);
            s.slot = slot;
            s.card = card;
            s.state = state;
            s.signal = signal;
            s.technologies = technologies;
            return s;
        };
        constexpr uint Lte = 1u << 14, Nr = 1u << 15;
        Sims sims;
        // No SIM; a modem for emergency calls alone is none.
        QVERIFY(Vitals::shownSims(sims).isEmpty());
        sims.set({sim(1, 8, 70, Lte, false)});
        QVERIFY(Vitals::shownSims(sims).isEmpty());
        // One SIM
        sims.set({sim(1, 11, 70, Lte)});
        QVariantList shown = Vitals::shownSims(sims);
        QCOMPARE(shown.size(), 1);
        QCOMPARE(shown.first().toMap().value(QStringLiteral("signal")).toInt(), 70);
        QCOMPARE(shown.first().toMap().value(QStringLiteral("network")).toString(), QStringLiteral("4G"));
        // Two in the order of the slots; only the data connection is named.
        sims.set({sim(2, 11, 60, Lte | Nr), sim(1, 8, 80, Lte)});
        shown = Vitals::shownSims(sims);
        QCOMPARE(shown.size(), 2);
        QCOMPARE(shown.first().toMap().value(QStringLiteral("signal")).toInt(), 80);
        QCOMPARE(shown.first().toMap().value(QStringLiteral("network")).toString(), QString());
        QCOMPARE(shown.last().toMap().value(QStringLiteral("network")).toString(), QStringLiteral("5G"));
        // Without a network there is no reception.
        sims.updateReception(QStringLiteral("/modem/1"), {{QStringLiteral("State"), 6}});
        QCOMPARE(Vitals::shownSims(sims).first().toMap().value(QStringLiteral("signal")).toInt(), 0);
        // More than two are not supported.
        sims.set({sim(1, 8, 10, Lte), sim(2, 8, 20, Lte), sim(3, 8, 30, Lte)});
        QCOMPARE(Vitals::shownSims(sims).size(), 2);
        QCOMPARE(Vitals::networkName(1u << 9), QStringLiteral("3G"));
        QCOMPARE(Vitals::networkName(1u << 4), QStringLiteral("2G"));
        QCOMPARE(Vitals::networkName(0), QString());
    }

    void replySims()
    {
        const QDateTime t = QDateTime::currentDateTime();
        const auto message = [&t](int minute, bool mine, const char *sim) {
            SmsMessage m;
            m.time = t.addSecs(60 * minute);
            m.sentByMe = mine;
            m.sim = QString::fromLatin1(sim);
            return m;
        };
        const QStringList sims{QStringLiteral("one"), QStringLiteral("two")};
        const QList<SmsMessage> messages{message(1, false, "one"), message(2, false, "two"), message(3, true, "one"), message(4, false, "")};
        QCOMPARE(replySim(messages, sims), QStringLiteral("two"));
        // The SIM is not in the phone any more: the default one.
        QCOMPARE(replySim(messages, {QStringLiteral("one"), QStringLiteral("three")}), QString());
        QCOMPARE(replySim({}, sims), QString());
    }

    void vcards()
    {
        const QByteArray data = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Anna Berger\r\nTEL;TYPE=cell:+49 151\r\n 00000001\r\nTEL;TYPE=work:030 1234\r\nEND:VCARD\r\n"
                                "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:b\r\nFN:Ben Schulz\r\nTEL:tel:+4915100000002\r\nEND:VCARD\r\n";
        const QList<Contact> list = VCardDirContacts::parse(data);
        QCOMPARE(list.size(), 2);
        QCOMPARE(list[0].name, QStringLiteral("Anna Berger"));
        QCOMPARE(list[0].numbers, (QStringList{QStringLiteral("+49 15100000001"), QStringLiteral("030 1234")}));
        QCOMPARE(list[0].labels.first(), QStringLiteral("cell"));
        QCOMPARE(list[1].numbers.first(), QStringLiteral("+4915100000002"));
        QCOMPARE(list[1].id, QStringLiteral("b"));
    }
};

QTEST_GUILESS_MAIN(SourcesTest)
#include "sourcestest.moc"
