// SPDX-License-Identifier: GPL-3.0-or-later
#include "callhistory.h"
#include "contacts.h"
#include "phonenumber.h"
#include "sms.h"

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
                               {QStringLiteral("startedAt"), qlonglong(1796400000)},
                               {QStringLiteral("duration"), 0}};
        CallRecord r = DialerCallHistory::fromDBus(QVariantList{dict});
        QCOMPARE(r.number, QStringLiteral("+4915100000001"));
        QVERIFY(r.incoming);
        QVERIFY(r.missed);
        // Fields as in the interface description
        const QVariantList fields{QStringLiteral("1"), QStringLiteral("tel"), QString(), QString(), QStringLiteral("0301234567"),
                                  QVariantList{2}, QVariantList{7}, QVariantList{4}, 0, qlonglong(1796400000), 75};
        r = DialerCallHistory::fromDBus(fields);
        QCOMPARE(r.number, QStringLiteral("0301234567"));
        QVERIFY(!r.incoming);
        QVERIFY(!r.missed);
        QCOMPARE(r.duration, 75);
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
