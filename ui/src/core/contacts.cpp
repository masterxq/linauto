// SPDX-License-Identifier: GPL-3.0-or-later
#include "contacts.h"

#include <KPeople/PersonsModel>
#include <KPeopleBackend/AbstractContact>
#include <QDir>
#include <QFile>
#include <QTimer>
#include <QUrl>

static QImage scaledPhoto(const QImage &image)
{
    if (image.isNull())
        return {};
    return image.scaled(160, 160, Qt::KeepAspectRatioByExpanding, Qt::SmoothTransformation);
}

KPeopleContacts::KPeopleContacts(QObject *parent)
    : ContactSource(parent)
    , m_debounce(new QTimer(this))
{
    m_debounce->setSingleShot(true);
    m_debounce->setInterval(200);
    connect(m_debounce, &QTimer::timeout, this, &KPeopleContacts::read);
}

void KPeopleContacts::setActive(bool active)
{
    if (active == (m_model != nullptr))
        return;
    if (!active) {
        delete m_model;
        m_model = nullptr;
        m_debounce->stop();
        m_contacts.clear();
        Q_EMIT changed();
        return;
    }
    m_model = new KPeople::PersonsModel(this);
    auto later = [this] { m_debounce->start(); };
    connect(m_model, &KPeople::PersonsModel::modelInitialized, this, later);
    connect(m_model, &QAbstractItemModel::rowsInserted, this, later);
    connect(m_model, &QAbstractItemModel::rowsRemoved, this, later);
    connect(m_model, &QAbstractItemModel::dataChanged, this, later);
    connect(m_model, &QAbstractItemModel::modelReset, this, later);
    m_debounce->start();
}

void KPeopleContacts::read()
{
    if (!m_model)
        return;
    QList<Contact> list;
    const int rows = m_model->rowCount();
    list.reserve(rows);
    for (int i = 0; i < rows; ++i) {
        const QModelIndex idx = m_model->index(i, 0);
        Contact c;
        c.id = idx.data(KPeople::PersonsModel::PersonUriRole).toString();
        c.name = idx.data(KPeople::PersonsModel::FormattedNameRole).toString();
        const auto person = idx.data(KPeople::PersonsModel::PersonVCardRole).value<KPeople::AbstractContact::Ptr>();
        if (person) {
            const QVariant numbers = person->customProperty(KPeople::AbstractContact::AllPhoneNumbersProperty);
            for (const QVariant &n : numbers.toList())
                if (!n.toString().isEmpty())
                    c.numbers << n.toString();
            if (c.numbers.isEmpty()) {
                const QString n = person->customProperty(KPeople::AbstractContact::PhoneNumberProperty).toString();
                if (!n.isEmpty())
                    c.numbers << n;
            }
            const QVariant pic = person->customProperty(KPeople::AbstractContact::PictureProperty);
            if (pic.metaType() == QMetaType::fromType<QImage>())
                c.photo = scaledPhoto(pic.value<QImage>());
            else if (pic.metaType() == QMetaType::fromType<QUrl>() && pic.toUrl().isLocalFile())
                c.photo = scaledPhoto(QImage(pic.toUrl().toLocalFile()));
            else if (pic.metaType() == QMetaType::fromType<QByteArray>())
                c.photo = scaledPhoto(QImage::fromData(pic.toByteArray()));
        }
        for (int k = 0; k < c.numbers.size(); ++k)
            c.labels << QString();
        if (!c.name.isEmpty())
            list << c;
    }
    m_contacts = list;
    Q_EMIT changed();
}

VCardDirContacts::VCardDirContacts(const QString &dir, QObject *parent)
    : ContactSource(parent)
    , m_dir(dir)
{
}

void VCardDirContacts::setActive(bool active)
{
    m_contacts.clear();
    if (active) {
        const QDir dir(m_dir);
        for (const QString &f : dir.entryList({QStringLiteral("*.vcf")}, QDir::Files, QDir::Name)) {
            QFile file(dir.filePath(f));
            if (file.open(QIODevice::ReadOnly))
                m_contacts << parse(file.readAll());
        }
        for (int i = 0; i < m_contacts.size(); ++i)
            if (m_contacts[i].id.isEmpty())
                m_contacts[i].id = QStringLiteral("vcard:%1").arg(i);
    }
    Q_EMIT changed();
}

// Minimal vCard 3/4 reader: FN, UID, TEL with TYPE, PHOTO as base64.
QList<Contact> VCardDirContacts::parse(const QByteArray &data)
{
    QList<Contact> out;
    QStringList lines;
    for (const QString &raw : QString::fromUtf8(data).split(QLatin1Char('\n'))) {
        QString l = raw;
        if (l.endsWith(QLatin1Char('\r')))
            l.chop(1);
        if ((l.startsWith(QLatin1Char(' ')) || l.startsWith(QLatin1Char('\t'))) && !lines.isEmpty())
            lines.last() += l.mid(1);
        else
            lines << l;
    }
    Contact c;
    for (const QString &l : std::as_const(lines)) {
        const int colon = l.indexOf(QLatin1Char(':'));
        if (colon < 0)
            continue;
        const QStringList head = l.left(colon).split(QLatin1Char(';'));
        const QString name = head.first().toUpper();
        const QString value = l.mid(colon + 1);
        if (name == QLatin1String("BEGIN")) {
            c = Contact();
        } else if (name == QLatin1String("END")) {
            if (!c.name.isEmpty())
                out << c;
        } else if (name == QLatin1String("FN")) {
            c.name = value;
        } else if (name == QLatin1String("UID")) {
            c.id = value;
        } else if (name == QLatin1String("TEL")) {
            QString type;
            for (const QString &p : head.mid(1))
                if (p.toUpper().startsWith(QLatin1String("TYPE=")))
                    type = p.mid(5).toLower();
            c.numbers << (value.startsWith(QLatin1String("tel:")) ? value.mid(4) : value);
            c.labels << type;
        } else if (name == QLatin1String("PHOTO")) {
            const int comma = value.indexOf(QLatin1Char(','));
            const QString b64 = value.startsWith(QLatin1String("data:")) && comma > 0 ? value.mid(comma + 1) : value;
            c.photo = scaledPhoto(QImage::fromData(QByteArray::fromBase64(b64.toLatin1())));
        }
    }
    return out;
}
