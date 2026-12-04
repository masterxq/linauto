// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QImage>
#include <QList>
#include <QObject>
#include <QStringList>

class QTimer;
namespace KPeople
{
class PersonsModel;
}

struct Contact {
    QString id;
    QString name;
    QStringList numbers;
    /// vCard type of each number ("cell", "work", ...), may be empty.
    QStringList labels;
    QImage photo;
};

/// Source of the contacts shown in the car. The data stays with its owner
/// (an address book service or store); a source only reads it, and only
/// while it is active (a car is connected).
class ContactSource : public QObject
{
    Q_OBJECT

public:
    using QObject::QObject;
    virtual void setActive(bool active) = 0;
    virtual QList<Contact> contacts() const = 0;

Q_SIGNALS:
    void changed();
};

/// Contacts through KPeople: the address books of its data source plugins
/// (kpeoplevcard, contactstore, ...), read in this process.
class KPeopleContacts : public ContactSource
{
    Q_OBJECT

public:
    explicit KPeopleContacts(QObject *parent = nullptr);
    void setActive(bool active) override;
    QList<Contact> contacts() const override { return m_contacts; }

private:
    void read();

    KPeople::PersonsModel *m_model = nullptr;
    QTimer *m_debounce;
    QList<Contact> m_contacts;
};

/// Contacts from the vCard files of a directory (simulator and tests).
class VCardDirContacts : public ContactSource
{
    Q_OBJECT

public:
    VCardDirContacts(const QString &dir, QObject *parent = nullptr);
    void setActive(bool active) override;
    QList<Contact> contacts() const override { return m_contacts; }

    static QList<Contact> parse(const QByteArray &data);

private:
    QString m_dir;
    QList<Contact> m_contacts;
};
