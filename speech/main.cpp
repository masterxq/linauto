// SPDX-License-Identifier: GPL-3.0-or-later
// linauto-speech: reads texts aloud in the car (org.linauto.Speech1).

#include "speechservice.h"

#include <QCommandLineParser>
#include <QCoreApplication>
#include <QFile>
#include <QStandardPaths>

/// Writes speech to a WAV file instead of a loudspeaker (checks).
static int toFile(const QString &file, const QString &language, const QString &text)
{
    TextFrontend frontend(QStandardPaths::locate(QStandardPaths::GenericDataLocation, QStringLiteral("linauto/speech/lexicon.tsv")));
    VoiceModel voice;
    QString error;
    if (!voice.load(SpeechService::voiceFile(language), &error)) {
        qCritical("%s", qPrintable(error));
        return 1;
    }
    QByteArray pcm;
    QString before;
    for (const QString &s : TextFrontend::sentences(text, language)) {
        const QString ph = frontend.phonemes(s, language, voice.espeakVoice());
        printf("%s\n", qPrintable(ph));
        if (!pcm.isEmpty())
            pcm += voice.pause(before);
        pcm += voice.speak(ph, 1);
        before = ph;
    }
    QFile f(file);
    if (!f.open(QIODevice::WriteOnly))
        return 1;
    const auto u32 = [](quint32 v) { return QByteArray(reinterpret_cast<const char *>(&v), 4); };
    const auto rate = quint32(voice.sampleRate());
    f.write("RIFF" + u32(36 + quint32(pcm.size())) + "WAVEfmt " + u32(16) + QByteArray::fromHex("01000100") + u32(rate) + u32(rate * 2)
            + QByteArray::fromHex("02001000") + "data" + u32(quint32(pcm.size())) + pcm);
    return 0;
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("linauto-speech"));
    QCommandLineParser parser;
    parser.addHelpOption();
    QCommandLineOption fileOpt(QStringLiteral("file"), QStringLiteral("Write the speech for the text argument to a WAV file and quit"), QStringLiteral("wav"));
    QCommandLineOption languageOpt(QStringLiteral("language"), QStringLiteral("Language for --file"), QStringLiteral("code"), QStringLiteral("de"));
    parser.addOptions({fileOpt, languageOpt});
    parser.addPositionalArgument(QStringLiteral("text"), QStringLiteral("Text for --file"));
    parser.process(app);
    if (parser.isSet(fileOpt))
        return toFile(parser.value(fileOpt), parser.value(languageOpt), parser.positionalArguments().join(QLatin1Char(' ')));
    SpeechService service;
    if (!service.registerService()) {
        qCritical("org.linauto.Speech is already taken on the session bus");
        return 1;
    }
    return app.exec();
}
