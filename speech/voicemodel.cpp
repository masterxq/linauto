// SPDX-License-Identifier: GPL-3.0-or-later
#include "voicemodel.h"

#include <QFile>
#include <QHash>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSet>

#include <onnxruntime_cxx_api.h>

#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <iostream>
#include <memory>
#include <streambuf>
#include <vector>

namespace
{
/// The operators of ONNX are registered twice where ONNX Runtime uses the
/// ONNX library of the system, and that library writes several hundred lines
/// about it to std::cerr when the first model is loaded. They mean nothing
/// and would fill the journal. Errors come as exceptions.
class QuietErrors : std::streambuf
{
public:
    QuietErrors()
        : m_before(std::cerr.rdbuf(this))
    {
    }
    ~QuietErrors() override
    {
        std::cerr.rdbuf(m_before);
    }

private:
    int overflow(int c) override
    {
        return traits_type::not_eof(c);
    }
    std::streambuf *m_before;
};

/// The gain that brings the loud parts of a sentence to the same level as
/// those of every other one (RMS -17 dBFS); the voices vary by about 9 dB.
float level(const float *samples, size_t n, size_t frame)
{
    std::vector<float> power;
    for (size_t i = 0; i + frame <= n; i += frame) {
        float sum = 0;
        for (size_t k = i; k < i + frame; ++k)
            sum += samples[k] * samples[k];
        power.push_back(sum / float(frame));
    }
    if (power.empty())
        return 1;
    const float quiet = *std::max_element(power.begin(), power.end()) / 1000;
    double sum = 0;
    int loud = 0;
    for (const float p : power) {
        if (p > quiet) {
            sum += p;
            ++loud;
        }
    }
    return loud == 0 ? 1.0f : std::min(0.14f / float(std::sqrt(sum / loud)), 8.0f);
}

/// Bends peaks instead of cutting them.
float limited(float v)
{
    constexpr float knee = 0.7f;
    const float a = std::abs(v);
    return a <= knee ? v : std::copysign(knee + (0.95f - knee) * std::tanh((a - knee) / (0.95f - knee)), v);
}
}

struct VoiceModel::Private {
    Ort::Env env{ORT_LOGGING_LEVEL_ERROR, "voice"};
    Ort::RunOptions run;
    std::atomic<bool> cancelled{false};
    std::unique_ptr<Ort::Session> session;
    QHash<QString, QList<int64_t>> ids;
    QSet<QString> clusters;
    QString espeakVoice;
    int sampleRate = 22050;
    float noise = 0;
    float length = 1.0f;
    float noiseW = 0;
};

VoiceModel::VoiceModel()
    : d(std::make_unique<Private>())
{
}

VoiceModel::~VoiceModel() = default;

int VoiceModel::sampleRate() const
{
    return d->sampleRate;
}

QString VoiceModel::espeakVoice() const
{
    return d->espeakVoice;
}

void VoiceModel::cancel()
{
    d->cancelled = true;
    d->run.SetTerminate();
}

void VoiceModel::resume()
{
    d->run.UnsetTerminate();
    d->cancelled = false;
}

bool VoiceModel::load(const QString &file, QString *error)
{
    // The memory of a voice before is free before the next one is loaded.
    d->session.reset();
    d->ids.clear();
    d->clusters.clear();
    QFile f(file + QStringLiteral(".onnx.json"));
    if (!f.open(QIODevice::ReadOnly)) {
        *error = QStringLiteral("no voice at ") + file;
        return false;
    }
    const QJsonObject o = QJsonDocument::fromJson(f.readAll()).object();
    const QJsonObject map = o.value(QStringLiteral("phoneme_id_map")).toObject();
    for (auto it = map.begin(); it != map.end(); ++it) {
        QList<int64_t> list;
        for (const auto &v : it.value().toArray())
            list << v.toInt();
        d->ids.insert(it.key(), list);
    }
    for (const auto &c : o.value(QStringLiteral("vowel_clusters")).toArray()) {
        QString s;
        for (const auto &v : c.toArray())
            s += v.toString();
        d->clusters.insert(s);
    }
    d->sampleRate = o.value(QStringLiteral("audio")).toObject().value(QStringLiteral("sample_rate")).toInt(22050);
    d->espeakVoice = o.value(QStringLiteral("espeak")).toObject().value(QStringLiteral("voice")).toString();
    const QJsonObject inference = o.value(QStringLiteral("inference")).toObject();
    d->noise = float(inference.value(QStringLiteral("noise_scale")).toDouble(0.667));
    d->length = float(inference.value(QStringLiteral("length_scale")).toDouble(1.0));
    d->noiseW = float(inference.value(QStringLiteral("noise_w")).toDouble(0.8));
    if (o.value(QStringLiteral("num_speakers")).toInt(1) != 1 || d->ids.isEmpty()) {
        *error = QStringLiteral("unsupported voice");
        return false;
    }
    try {
        const QuietErrors quiet;
        Ort::SessionOptions options;
        // The two big cores of a phone; more threads only add little ones.
        options.SetIntraOpNumThreads(2);
        options.SetInterOpNumThreads(1);
        options.DisableMemPattern();
        d->session = std::make_unique<Ort::Session>(d->env, QFile::encodeName(file + QStringLiteral(".onnx")).constData(), options);
    } catch (const Ort::Exception &e) {
        *error = QString::fromUtf8(e.what());
        return false;
    }
    return true;
}

QByteArray VoiceModel::pause(const QString &phonemesBefore) const
{
    const bool end = phonemesBefore.endsWith(QLatin1Char('.')) || phonemesBefore.endsWith(QLatin1Char('!')) || phonemesBefore.endsWith(QLatin1Char('?'));
    return QByteArray(2 * (d->sampleRate * (end ? 320 : 120) / 1000), '\0');
}

QByteArray VoiceModel::speak(const QString &phonemes, double speed)
{
    if (!d->session)
        return {};
    // As the voice was trained: start, a pad after every sound, end.
    std::vector<int64_t> input;
    const auto add = [&](const QString &symbol) {
        const auto it = d->ids.constFind(symbol);
        if (it == d->ids.cend())
            return;
        input.insert(input.end(), it->cbegin(), it->cend());
        input.push_back(0);
    };
    add(QStringLiteral("^"));
    const QString text = phonemes.normalized(QString::NormalizationForm_D);
    for (int i = 0; i < text.size(); ++i) {
        const QString pair = text.mid(i, 2);
        if (pair.size() == 2 && d->clusters.contains(pair) && d->ids.contains(pair)) {
            add(pair);
            ++i;
        } else {
            add(text.mid(i, 1));
        }
    }
    const auto end = d->ids.value(QStringLiteral("$"));
    input.insert(input.end(), end.cbegin(), end.cend());

    try {
        const auto memory = Ort::MemoryInfo::CreateCpu(OrtArenaAllocator, OrtMemTypeDefault);
        const std::array<int64_t, 2> shape{1, int64_t(input.size())};
        std::array<int64_t, 1> size{int64_t(input.size())};
        const std::array<int64_t, 1> one{1};
        std::array<float, 3> scales{d->noise, d->length / float(std::clamp(speed, 0.5, 2.0)), d->noiseW};
        const std::array<int64_t, 1> three{3};
        std::array<Ort::Value, 3> in{Ort::Value::CreateTensor<int64_t>(memory, input.data(), input.size(), shape.data(), shape.size()),
                                     Ort::Value::CreateTensor<int64_t>(memory, size.data(), 1, one.data(), one.size()),
                                     Ort::Value::CreateTensor<float>(memory, scales.data(), 3, three.data(), three.size())};
        const std::array<const char *, 3> names{"input", "input_lengths", "scales"};
        const std::array<const char *, 1> outputs{"output"};
        auto out = d->session->Run(d->run, names.data(), in.data(), in.size(), outputs.data(), outputs.size());
        const size_t n = out[0].GetTensorTypeAndShapeInfo().GetElementCount();
        const float *samples = out[0].GetTensorData<float>();
        const float gain = level(samples, n, size_t(d->sampleRate / 50));
        // Without the silence around, but with 40 ms for soft sounds.
        const float quiet = 0.003f / gain;
        const size_t margin = size_t(d->sampleRate / 25);
        size_t from = 0;
        size_t to = n;
        while (from < to && std::abs(samples[from]) < quiet)
            ++from;
        while (to > from && std::abs(samples[to - 1]) < quiet)
            --to;
        from -= std::min(from, margin);
        to = std::min(n, to + margin);
        const size_t fade = size_t(d->sampleRate / 200);
        QByteArray pcm(qsizetype((to - from) * 2), Qt::Uninitialized);
        auto *p = reinterpret_cast<int16_t *>(pcm.data());
        for (size_t i = from; i < to; ++i) {
            const float edge = std::min(1.0f, float(std::min(i - from, to - 1 - i)) / float(fade));
            p[i - from] = int16_t(32767.0f * edge * limited(samples[i] * gain));
        }
        return pcm;
    } catch (const Ort::Exception &e) {
        // The way a cancelled run ends, too.
        if (!d->cancelled)
            qWarning("speech failed: %s", e.what());
        return {};
    }
}
