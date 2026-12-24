// SPDX-License-Identifier: GPL-3.0-or-later
#include "voicepractice.h"

#include "contacts.h"
#include "host.h"
#include "settings.h"

#include <QHash>

VoicePractice::VoicePractice(Settings *settings, QObject *parent)
    : QObject(parent)
    , m_voice(&m_input, nullptr, &m_memory)
    , m_source(new KPeopleContacts(this))
{
    m_pool.setMaxThreadCount(1);
    m_voice.setLanguage(settings->language());
    connect(settings, &Settings::changed, this, [this, settings] { m_voice.setLanguage(settings->language()); });
    connect(m_source, &ContactSource::changed, this, &VoicePractice::read);
    connect(&m_voice, &Voice::closed, this, &VoicePractice::taughtChanged);
    connect(&m_teacher, &SpeechInput::final, this, [this](const QString &text) { m_said = text; });
    connect(&m_teacher, &SpeechInput::finished, this, [this] {
        const QString name = m_teaching;
        m_teaching.clear();
        Q_EMIT teachingChanged();
        if (!m_said.trimmed().isEmpty()) {
            m_memory.learn(name, m_said);
            m_voice.forgetIndex();
            Q_EMIT taughtChanged();
        }
        Q_EMIT learned(name, m_said);
    });
    m_source->setActive(true);
}

VoicePractice::~VoicePractice()
{
    m_pool.clear();
    m_pool.waitForDone();
}

void VoicePractice::read()
{
    const QVariantList list = Host::contactList(m_source->contacts());
    m_voice.setContacts(list);
    m_names.clear();
    QHash<QString, int> first;
    for (const QVariant &c : list) {
        const QString name = c.toMap().value(QStringLiteral("title")).toString();
        m_names << name;
        ++first[name.section(u' ', 0, 0)];
    }
    m_names.removeDuplicates();
    // Best somebody who shares the first name with another one: then the
    // list shows what it is for.
    m_example.clear();
    int best = 0;
    for (const QString &name : std::as_const(m_names)) {
        const int score = name.count(u' ') == 1 ? 1 + first.value(name.section(u' ', 0, 0)) : 0;
        if (score > best) {
            best = score;
            m_example = name;
        }
    }
    if (m_example.isEmpty())
        m_example = m_names.value(0);
    Q_EMIT contactsChanged();
}

QVariantList VoicePractice::taught() const
{
    QVariantList out;
    for (const QString &name : m_memory.names())
        out << QVariantMap{{QStringLiteral("name"), name}, {QStringLiteral("nickname"), m_memory.nickname(name)}, {QStringLiteral("heard"), m_memory.heard(name)}};
    return out;
}

void VoicePractice::setNickname(const QString &name, const QString &nickname)
{
    if (name.isEmpty())
        return;
    m_memory.setNickname(name, nickname);
    m_voice.forgetIndex();
    Q_EMIT taughtChanged();
}

void VoicePractice::forget(const QString &name, const QString &sentence)
{
    m_memory.forget(name, sentence);
    m_voice.forgetIndex();
    Q_EMIT taughtChanged();
}

void VoicePractice::teach(const QString &name)
{
    if (name.isEmpty() || !m_voice.available())
        return;
    m_voice.close();
    m_teacher.cancel();
    m_said.clear();
    m_teaching = name;
    Q_EMIT teachingChanged();
    m_teacher.start(m_voice.language(), true, true);
}

void VoicePractice::stop()
{
    m_voice.close();
    m_teacher.cancel();
    if (!m_teaching.isEmpty()) {
        m_teaching.clear();
        Q_EMIT teachingChanged();
    }
}

void VoicePractice::compare()
{
    QList<NameIndex::Person> persons;
    for (const QString &name : std::as_const(m_names))
        persons << NameIndex::Person{name, m_memory.nickname(name), {}, 0};
    m_pool.start([this, persons, language = m_voice.language()] {
        QVariantList out;
        for (const auto &[a, b] : NameIndex::confusable(persons, language, 12))
            out << QVariantMap{{QStringLiteral("a"), persons.at(a).name}, {QStringLiteral("b"), persons.at(b).name}};
        QMetaObject::invokeMethod(this, [this, out] {
            m_similar = out;
            Q_EMIT similarChanged();
        });
    });
}
