// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "speechinput.h"
#include "voice.h"
#include "voicememory.h"

#include <QObject>
#include <QVariantList>

class ContactSource;
class Settings;

/// The voice commands on the phone, for practice: the conversation of the
/// car with the contacts of the phone and its microphone, but nothing is
/// called, sent or played. And what the user taught about the contacts.
class VoicePractice : public QObject
{
    Q_OBJECT
    Q_PROPERTY(Voice *voice READ voice CONSTANT)
    /// Names of the contacts with a number.
    Q_PROPERTY(QStringList contacts READ contacts NOTIFY contactsChanged)
    /// A contact to practise with: first and last name, and a common one.
    Q_PROPERTY(QString example READ example NOTIFY contactsChanged)
    /// What is known about contacts: name, nickname, heard (list).
    Q_PROPERTY(QVariantList taught READ taught NOTIFY taughtChanged)
    /// Contacts that are easily mistaken for each other: a, b.
    Q_PROPERTY(QVariantList similar READ similar NOTIFY similarChanged)
    /// The contact whose name is being said for learning, or "".
    Q_PROPERTY(QString teaching READ teaching NOTIFY teachingChanged)

public:
    explicit VoicePractice(Settings *settings, QObject *parent = nullptr);
    ~VoicePractice() override;

    Voice *voice() { return &m_voice; }
    QStringList contacts() const { return m_names; }
    QString example() const { return m_example; }
    QVariantList taught() const;
    QVariantList similar() const { return m_similar; }
    QString teaching() const { return m_teaching; }

    Q_INVOKABLE void setNickname(const QString &name, const QString &nickname);
    Q_INVOKABLE void forget(const QString &name, const QString &sentence);
    /// Listens once to "call <name>" and remembers how it is heard.
    Q_INVOKABLE void teach(const QString &name);
    Q_INVOKABLE void stop();
    /// Looks for contacts that sound alike (takes a moment).
    Q_INVOKABLE void compare();

Q_SIGNALS:
    void contactsChanged();
    void taughtChanged();
    void similarChanged();
    void teachingChanged();
    /// What was heard for the name; empty if nothing.
    void learned(const QString &name, const QString &sentence);

private:
    void read();

    SpeechInput m_input;
    /// Of its own: the conversation does not hear it.
    SpeechInput m_teacher;
    VoiceMemory m_memory;
    Voice m_voice;
    ContactSource *m_source;
    QStringList m_names;
    QString m_example;
    QVariantList m_similar;
    QString m_teaching;
    QString m_said;
    QThreadPool m_pool;
};
