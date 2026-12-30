// SPDX-License-Identifier: GPL-3.0-or-later
// Calls from the car through a ModemManager made up here, on a private bus
// that stands in for the system bus.
#include "dbustypes.h"
#include "telephony.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusVirtualObject>
#include <QSignalSpy>
#include <QTest>

static const QString MM = QStringLiteral("org.freedesktop.ModemManager1");
static const QString Root = QStringLiteral("/org/freedesktop/ModemManager1");
static const QString Modem = Root + QStringLiteral("/Modem/0");
static const QString CallPath = Root + QStringLiteral("/Call/0");
static const QString CallIface = MM + QStringLiteral(".Call");

class FakeModemManager : public QDBusVirtualObject
{
public:
    QString introspect(const QString &) const override { return {}; }

    bool handleMessage(const QDBusMessage &m, const QDBusConnection &bus) override
    {
        const QString what = m.member();
        if (what == QLatin1String("GetManagedObjects")) {
            ManagedObjects all;
            all[QDBusObjectPath(Modem)] = {{MM + QStringLiteral(".Modem"), {}}, {MM + QStringLiteral(".Modem.Voice"), {}}};
            return bus.send(m.createReply(QVariant::fromValue(all)));
        }
        if (what == QLatin1String("ListCalls"))
            return bus.send(m.createReply(QVariant::fromValue(QList<QDBusObjectPath>())));
        if (what == QLatin1String("CreateCall")) {
            if (refuse)
                return bus.send(m.createErrorReply(MM + QStringLiteral(".Error.Core.Failed"), QStringLiteral("no")));
            auto added = QDBusMessage::createSignal(Modem, MM + QStringLiteral(".Modem.Voice"), QStringLiteral("CallAdded"));
            added << QVariant::fromValue(QDBusObjectPath(CallPath));
            bus.send(added);
            // A telephony service that starts every call may be first.
            if (startedByOthers)
                start(bus);
            return bus.send(m.createReply(QVariant::fromValue(QDBusObjectPath(CallPath))));
        }
        if (what == QLatin1String("Start")) {
            ++starts;
            if (state != Telephony::None)
                return bus.send(m.createErrorReply(MM + QStringLiteral(".Error.Core.Failed"), QStringLiteral("not in unknown state")));
            start(bus);
            return bus.send(m.createReply());
        }
        if (what == QLatin1String("GetAll") && m.path() == CallPath)
            return bus.send(m.createReply(QVariantMap{{QStringLiteral("State"), state}, {QStringLiteral("Direction"), 2}, {QStringLiteral("Number"), QStringLiteral("0301234567")}}));
        return false;
    }

    void start(const QDBusConnection &bus)
    {
        ++dialled;
        state = Telephony::Dialing;
        auto changed = QDBusMessage::createSignal(CallPath, QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("PropertiesChanged"));
        changed << CallIface << QVariantMap{{QStringLiteral("State"), state}} << QStringList();
        bus.send(changed);
    }

    bool refuse = false;
    bool startedByOthers = false;
    int state = Telephony::None;
    int starts = 0;
    int dialled = 0;
};

class TelephonyTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void initTestCase()
    {
        const QByteArray bus = qgetenv("DBUS_SESSION_BUS_ADDRESS");
        if (bus.isEmpty() || qgetenv("DBUS_SYSTEM_BUS_ADDRESS") != bus)
            QSKIP("no private bus");
        DBusTypes::registerTypes();
    }

    void init()
    {
        m_bus = std::make_unique<QDBusConnection>(QDBusConnection::connectToBus(QDBusConnection::SessionBus, QStringLiteral("mm")));
        m_mm = std::make_unique<FakeModemManager>();
        QVERIFY(m_bus->registerVirtualObject(Root, m_mm.get(), QDBusConnection::SubPath));
        QVERIFY(m_bus->registerService(MM));
        m_telephony = std::make_unique<Telephony>();
        m_telephony->setActive(true);
        QTRY_VERIFY(m_telephony->available());
    }

    void cleanup()
    {
        m_telephony.reset();
        m_bus->unregisterService(MM);
        m_bus->unregisterObject(Root, QDBusConnection::UnregisterTree);
        m_bus.reset();
        QDBusConnection::disconnectFromBus(QStringLiteral("mm"));
        m_mm.reset();
    }

    void aCallIsStartedAtOnce()
    {
        QSignalSpy failed(m_telephony.get(), &Telephony::callFailed);
        m_telephony->dial(QStringLiteral("0301234567"));
        QTRY_COMPARE_WITH_TIMEOUT(m_telephony->callState(), int(Telephony::Dialing), 1000);
        QCOMPARE(m_mm->starts, 1);
        QCOMPARE(m_mm->dialled, 1);
        QVERIFY(failed.isEmpty());
    }

    void aCallAnotherServiceStartedIsDialledOnce()
    {
        m_mm->startedByOthers = true;
        QSignalSpy failed(m_telephony.get(), &Telephony::callFailed);
        m_telephony->dial(QStringLiteral("0301234567"));
        QTRY_COMPARE_WITH_TIMEOUT(m_mm->starts, 1, 1000);
        QTest::qWait(100);
        QCOMPARE(m_mm->dialled, 1);
        QCOMPARE(m_telephony->callState(), int(Telephony::Dialing));
        QVERIFY(failed.isEmpty());
    }

    void aRefusedCallIsReported()
    {
        m_mm->refuse = true;
        QSignalSpy failed(m_telephony.get(), &Telephony::callFailed);
        m_telephony->dial(QStringLiteral("0301234567"));
        QTRY_COMPARE_WITH_TIMEOUT(failed.size(), 1, 1000);
        QCOMPARE(m_mm->starts, 0);
    }

private:
    std::unique_ptr<QDBusConnection> m_bus;
    std::unique_ptr<FakeModemManager> m_mm;
    std::unique_ptr<Telephony> m_telephony;
};

int main(int argc, char **argv)
{
    // Never the real system bus: a call would be dialled.
    qputenv("DBUS_SYSTEM_BUS_ADDRESS", qgetenv("DBUS_SESSION_BUS_ADDRESS"));
    QCoreApplication app(argc, argv);
    TelephonyTest test;
    return QTest::qExec(&test, argc, argv);
}
#include "telephonytest.moc"
