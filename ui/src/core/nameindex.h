// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QHash>
#include <QList>
#include <QString>
#include <QStringList>
#include <memory>

/// Finds the contact a recognised sentence means. The recogniser writes
/// names as it hears them ("Hof Moritz Hoffmann an"), so the whole sentence
/// is compared with "call <name>" for every contact, by its letters and by
/// its sounds; names of other languages are also tried as somebody who
/// writes by ear would write them. An index is made once for the contacts
/// and does not change after that: it can be used on any thread.
class NameIndex
{
public:
    enum Purpose { Call, Message };

    struct Person {
        QString name;
        /// Another name the user gave ("Mum").
        QString nickname;
        /// Sentences that meant this person before, as they were heard.
        QStringList heard;
        /// How often and how recently the person was called; decides
        /// between persons that fit equally well.
        double weight = 0;
    };
    struct Hit {
        int person = -1;
        /// 0 (nothing in common) to 1 (the same).
        double score = 0;
    };

    /// Takes a moment with many contacts (sounds of every name).
    static std::shared_ptr<const NameIndex> build(const QList<Person> &persons, const QString &language);

    /// All persons, the best first.
    QList<Hit> rank(const QString &heard, Purpose purpose) const;
    /// The same with the letters somebody spells for a person: initials or
    /// the beginning of the name, as letters or by a spelling alphabet.
    /// before: what earlier sentences said (its scores are added), or empty.
    QList<Hit> rankSpelled(const QString &heard, const QList<Hit> &before) const;
    /// Whether a sentence (without its command) looks spelled.
    bool spelled(const QString &heard) const;

    /// Persons that are easily mistaken for each other: pairs of indexes,
    /// the most alike first. Equal names are not reported.
    static QList<std::pair<int, int>> confusable(const QList<Person> &persons, const QString &language, int limit);

    const QList<Person> &persons() const { return m_persons; }

    /// Letters only, lower case, without accents of other languages.
    static QString letters(const QString &text);
    /// 1 minus the edit distance as part of the longer text.
    static double similarity(QStringView a, QStringView b);
    /// Similarity of two texts by letters and sounds.
    static double likeness(const QString &a, const QString &b, const QString &language);
    static QString sounds(const QString &text, const QString &language);

private:
    struct Form {
        int person;
        QString letters;
        QString sounds;
        /// Written by ear: a little less than the name itself.
        bool byEar;
    };
    QString m_language;
    QList<Person> m_persons;
    /// By purpose: the sentences for every way to write a person.
    QList<Form> m_forms[2];
    QList<QStringList> m_spellings;
    QList<QStringList> m_heard;
};
