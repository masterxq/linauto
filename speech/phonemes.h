// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QString>

/// Text to the sounds espeak-ng writes for it (IPA). Used by the speech
/// output and to compare names by their sound. Safe to call from any thread.
namespace Phonemes
{
/// False if espeak-ng or its data is missing.
bool available();
/// The sounds of text without punctuation, read as the language of the
/// espeak voice ("de", "en-gb-x-rp", "tr", ...). Empty if there is no such
/// voice.
QString ipa(const QString &voice, const QString &text);
}
