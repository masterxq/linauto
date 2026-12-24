// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QByteArray>
#include <QString>
#include <memory>

/// A voice in the format of Piper (VITS as ONNX with a description in
/// JSON), run with ONNX Runtime.
class VoiceModel
{
public:
    VoiceModel();
    ~VoiceModel();

    /// Loads <file>.onnx and <file>.onnx.json in place of the voice before.
    bool load(const QString &file, QString *error);
    int sampleRate() const;
    /// The espeak voice whose sounds the voice was trained with.
    QString espeakVoice() const;
    /// Speech for the sounds of a sentence: mono, 16 bits. speed 1 is the
    /// natural speed of the voice. All sentences have the same loudness, and
    /// no silence before and after.
    QByteArray speak(const QString &phonemes, double speed);
    /// The silence between a sentence and the next.
    QByteArray pause(const QString &phonemesBefore) const;
    /// Ends a speak() that runs on another thread; it and those after it
    /// return nothing until resume().
    void cancel();
    void resume();

private:
    struct Private;
    std::unique_ptr<Private> d;
};
