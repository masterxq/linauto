// SPDX-License-Identifier: GPL-3.0-or-later
#include "phonemes.h"

#include <QMutex>

#include <espeak-ng/speak_lib.h>

namespace
{
// espeak-ng keeps one voice for the process.
QMutex mutex;
QByteArray currentVoice;

bool initialised()
{
    static const bool ok = espeak_Initialize(AUDIO_OUTPUT_RETRIEVAL, 0, nullptr, espeakINITIALIZE_DONT_EXIT) > 0;
    return ok;
}
}

bool Phonemes::available()
{
    QMutexLocker lock(&mutex);
    return initialised();
}

QString Phonemes::ipa(const QString &voice, const QString &text)
{
    QMutexLocker lock(&mutex);
    if (!initialised())
        return {};
    const QByteArray name = voice.toUtf8();
    if (name != currentVoice) {
        if (espeak_SetVoiceByName(name.constData()) != EE_OK)
            return {};
        currentVoice = name;
    }
    const QByteArray utf8 = text.toUtf8();
    const void *p = utf8.constData();
    QString out;
    // One clause per call.
    while (p) {
        const char *ph = espeak_TextToPhonemes(&p, espeakCHARS_UTF8, espeakPHONEMES_IPA);
        if (!ph || !*ph)
            continue;
        if (!out.isEmpty())
            out += QLatin1Char(' ');
        out += QString::fromUtf8(ph).trimmed();
    }
    // Marks around words espeak reads in another language: "(en)".
    for (int a = out.indexOf(QLatin1Char('(')); a >= 0; a = out.indexOf(QLatin1Char('('), a)) {
        const int b = out.indexOf(QLatin1Char(')'), a);
        if (b < 0)
            break;
        out.remove(a, b - a + 1);
    }
    return out.simplified();
}
