// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QDateTime>
#include <QHash>
#include <QList>
#include <QString>
#include <QStringList>

/// What the user taught the voice commands about the contacts: another
/// name for a person, and sentences that meant a person although they were
/// heard differently. Only text, kept in a file of the user; the car user
/// interface and the settings module share it.
class VoiceMemory
{
public:
    explicit VoiceMemory(const QString &file = defaultFile());
    static QString defaultFile();

    /// Reads the file again if it changed; true if it did.
    bool reload();

    QString nickname(const QString &name) const { return m_nicknames.value(name); }
    void setNickname(const QString &name, const QString &nickname);
    QStringList heard(const QString &name) const;
    /// Remembers that the sentence meant this person.
    void learn(const QString &name, const QString &sentence);
    void forget(const QString &name, const QString &sentence);
    /// Everybody something is known about.
    QStringList names() const;

    static constexpr int SentencesPerName = 5;
    static constexpr int Sentences = 200;

private:
    void load();
    void save();
    struct Heard {
        QString name;
        QString text;
    };
    QString m_file;
    QDateTime m_changed;
    QHash<QString, QString> m_nicknames;
    /// The newest last.
    QList<Heard> m_heard;
};
