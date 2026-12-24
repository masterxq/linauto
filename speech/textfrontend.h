// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QHash>
#include <QList>
#include <QString>
#include <QStringList>

/// Prepares text for a voice: what is not to be read goes, times and the
/// like are written as spoken, and words of the other language within a
/// sentence (German with English words) are read as in their language, with
/// the sounds the voice knows.
class TextFrontend
{
public:
    struct Span {
        QString language; // "de" or "en"
        QString text;
        bool operator==(const Span &) const = default;
    };

    /// lexicon: file with lines "word<TAB>de|en|base[<TAB>read as]".
    explicit TextFrontend(const QString &lexicon = {});

    /// Sentences of a text as read aloud: without emoji and formatting,
    /// links named, times, numbers and abbreviations in their spoken form.
    /// None is longer than a voice takes at once.
    static QStringList sentences(const QString &text, const QString &language);
    /// The parts of a sentence by language.
    QList<Span> spans(const QString &sentence, const QString &base);
    /// Sounds of a sentence for a voice of the language base, with the
    /// punctuation the voice uses for its melody. voice: the espeak voice
    /// the voice was trained with, default: the one of the language.
    QString phonemes(const QString &sentence, const QString &base, const QString &voice = {});

private:
    enum Tag { German, English, Base, Function, Both, Unknown };
    Tag tag(const QString &word) const;
    void lookUp(const QStringList &words);

    QHash<QString, QString> m_lexicon;
    /// Spelling that espeak reads right.
    QHash<QString, QString> m_spoken;
    /// Words of the lists of the system already looked up: bit 0 German,
    /// bit 1 English.
    QHash<QString, int> m_known;
};
