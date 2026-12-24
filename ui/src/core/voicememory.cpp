// SPDX-License-Identifier: GPL-3.0-or-later
#include "voicememory.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSaveFile>
#include <QStandardPaths>

VoiceMemory::VoiceMemory(const QString &file)
    : m_file(file)
{
    reload();
}

QString VoiceMemory::defaultFile()
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + QStringLiteral("/linauto/names.json");
}

bool VoiceMemory::reload()
{
    const QDateTime changed = QFileInfo(m_file).lastModified();
    if (changed == m_changed)
        return false;
    load();
    m_changed = changed;
    return true;
}

void VoiceMemory::load()
{
    m_nicknames.clear();
    m_heard.clear();
    QFile f(m_file);
    if (!f.open(QIODevice::ReadOnly))
        return;
    const QJsonObject o = QJsonDocument::fromJson(f.readAll()).object();
    const QJsonObject nicknames = o.value(QLatin1String("nicknames")).toObject();
    for (auto it = nicknames.begin(); it != nicknames.end(); ++it)
        if (!it.value().toString().isEmpty())
            m_nicknames.insert(it.key(), it.value().toString());
    for (const QJsonValue &v : o.value(QLatin1String("heard")).toArray())
        m_heard << Heard{v[QLatin1String("name")].toString(), v[QLatin1String("text")].toString()};
}

void VoiceMemory::save()
{
    QJsonObject nicknames;
    for (auto it = m_nicknames.cbegin(); it != m_nicknames.cend(); ++it)
        nicknames.insert(it.key(), it.value());
    QJsonArray heard;
    for (const Heard &h : std::as_const(m_heard))
        heard << QJsonObject{{QStringLiteral("name"), h.name}, {QStringLiteral("text"), h.text}};
    QDir().mkpath(QFileInfo(m_file).path());
    QSaveFile f(m_file);
    if (!f.open(QIODevice::WriteOnly))
        return;
    // Names of contacts: only for the user.
    f.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner);
    f.write(QJsonDocument(QJsonObject{{QStringLiteral("nicknames"), nicknames}, {QStringLiteral("heard"), heard}}).toJson());
    f.commit();
    m_changed = QFileInfo(m_file).lastModified();
}

void VoiceMemory::setNickname(const QString &name, const QString &nickname)
{
    reload();
    const QString n = nickname.simplified();
    if (n.isEmpty())
        m_nicknames.remove(name);
    else
        m_nicknames.insert(name, n);
    save();
}

QStringList VoiceMemory::heard(const QString &name) const
{
    QStringList out;
    for (const Heard &h : m_heard)
        if (h.name == name)
            out << h.text;
    return out;
}

void VoiceMemory::learn(const QString &name, const QString &sentence)
{
    reload();
    const QString text = sentence.simplified();
    if (name.isEmpty() || text.isEmpty())
        return;
    // A sentence means one person: the last one it was used for.
    m_heard.removeIf([&](const Heard &h) { return h.text.compare(text, Qt::CaseInsensitive) == 0; });
    m_heard << Heard{name, text};
    int n = 0;
    for (auto it = m_heard.end(); it != m_heard.begin();) {
        --it;
        if (it->name == name && ++n > SentencesPerName)
            it = m_heard.erase(it);
    }
    while (m_heard.size() > Sentences)
        m_heard.removeFirst();
    save();
}

void VoiceMemory::forget(const QString &name, const QString &sentence)
{
    reload();
    m_heard.removeIf([&](const Heard &h) { return h.name == name && h.text == sentence; });
    save();
}

QStringList VoiceMemory::names() const
{
    QStringList out = m_nicknames.keys();
    for (const Heard &h : m_heard)
        if (!out.contains(h.name))
            out << h.name;
    out.sort(Qt::CaseInsensitive);
    return out;
}
