// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "nameindex.h"

#include <QList>
#include <QString>
#include <QVariantMap>

/// What a sentence asks for.
struct VoiceCommand {
    enum Kind { None, Call, Message, Read, Play, Resume, Pause, Next, Previous, Help, Cancel };
    Kind kind = None;
    /// Play: what to look for. Call: a number that was said.
    QString text;
    /// Call and Message: the persons that may be meant, the best first;
    /// empty with an empty text if no name was said.
    QList<NameIndex::Hit> hits;
};

/// An answer to a list or a question.
struct VoiceChoice {
    enum Kind { None, Number, Yes, More, Again, Cancel, Send, Name };
    Kind kind = None;
    int number = 0;
    /// 1 for the exact word.
    double score = 0;
};

/// The voice commands of the car: a fixed set for each language, compared
/// with what was heard so that small mistakes of the recogniser do not
/// matter.
namespace VoiceCommands
{
/// The languages with commands.
QStringList languages();

/// index: the contacts, or null.
VoiceCommand parse(const QString &heard, const QString &language, const NameIndex *index);

/// An answer to a numbered list with this many rows; names: the texts of
/// the rows, if the user may also say one of them (Name).
VoiceChoice choice(const QString &heard, const QString &language, int rows, const QStringList &names);
/// An answer to "send?": Send, Again or Cancel.
VoiceChoice confirmation(const QString &heard, const QString &language);

/// The sentence as "call ...", for a name said on its own.
QString callSentence(const QString &name, const QString &language);
QString messageSentence(const QString &name, const QString &language);
/// The name without the words of the command.
QString withoutCommand(const QString &heard, const QString &language);

/// A sentence to try: kind "call", "message", "play", "pause", "number"
/// (a choice from a list), "letters" (of the name).
QString phrase(const QString &kind, const QString &name, const QString &language);

/// Commands to show: "say" in the language of the recogniser, "does".
QVariantList examples(const QString &language);
}
