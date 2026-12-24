// SPDX-License-Identifier: GPL-3.0-or-later
#include "voice.h"

#include "phonenumber.h"
#include "speechinput.h"
#include "speechoutput.h"

#include <KLocalizedString>
#include <QLocale>
#include <QRegularExpression>
#include <algorithm>

/// Below this the best person is only a guess ("did you mean").
static constexpr double SureScore = 0.75;
/// Persons this much worse than the best are not offered; less if the best
/// one is clear.
static constexpr double Spread = 0.2;
static constexpr double ClearSpread = 0.12;
static constexpr double ClearScore = 0.9;
static constexpr int MaxPersons = 20;
/// Passengers or a radio talk on: after so many answers that were none the
/// microphone stays closed until it is asked for.
static constexpr int MaxMisses = 3;

Voice::Voice(SpeechInput *input, SpeechOutput *output, VoiceMemory *memory, QObject *parent)
    : QObject(parent)
    , m_input(input)
    , m_output(output)
    , m_memory(memory)
{
    m_pool.setMaxThreadCount(1);
    connect(m_input, &SpeechInput::level, this, [this](double level) {
        m_level = level;
        Q_EMIT levelChanged();
    });
    connect(m_input, &SpeechInput::partial, this, [this](const QString &text) {
        // The message to be sent stays on the screen.
        if (m_purpose == ForAnswer)
            return;
        // Empty: it was only a noise.
        m_heard = (m_finals + QStringList{text}).join(u' ').trimmed();
        Q_EMIT changed();
    });
    connect(m_input, &SpeechInput::final, this, &Voice::onFinal);
    connect(m_input, &SpeechInput::finishing, this, [this] {
        m_listening = false;
        m_thinking = true;
        Q_EMIT changed();
    });
    connect(m_input, &SpeechInput::finished, this, &Voice::onFinished);
    // A list without an answer does not stay for ever.
    m_idle.setSingleShot(true);
    m_idle.setInterval(30000);
    connect(&m_idle, &QTimer::timeout, this, &Voice::close);
    m_close.setSingleShot(true);
    connect(&m_close, &QTimer::timeout, this, &Voice::close);
    refresh();
}

Voice::~Voice()
{
    m_input->disconnect(this);
    m_pool.clear();
    m_pool.waitForDone();
}

void Voice::setLanguage(const QString &language)
{
    m_wanted = language;
    refresh();
}

void Voice::refresh()
{
    // The models are packages that come and go.
    const QStringList models = m_input->languages();
    QString language = m_wanted.isEmpty() ? QLocale::system().name().left(2) : m_wanted.left(2);
    if (!models.contains(language) || !VoiceCommands::languages().contains(language)) {
        language.clear();
        for (const QString &l : VoiceCommands::languages())
            if (language.isEmpty() && models.contains(l))
                language = l;
    }
    if (language == m_language && m_available == !language.isEmpty())
        return;
    if (language != m_language)
        m_index.reset();
    m_language = language;
    m_available = !language.isEmpty();
    Q_EMIT availableChanged();
}

QVariantList Voice::examples() const
{
    return VoiceCommands::examples(m_language);
}

QVariantList Voice::rows() const
{
    QVariantList out;
    for (const QVariant &row : m_rows.mid(m_page * RowsPerPage, RowsPerPage)) {
        QVariantMap m = row.toMap();
        m.insert(QStringLiteral("number"), out.size() + 1);
        out << m;
    }
    return out;
}

void Voice::setContacts(const QVariantList &contacts)
{
    // A list on the screen refers to the contacts it was made from.
    if (!m_mode.isEmpty()) {
        m_nextContacts = contacts;
        m_contactsChanged = true;
        return;
    }
    m_contactsChanged = false;
    m_nextContacts.clear();
    if (contacts == m_contacts)
        return;
    m_contacts = contacts;
    m_index.reset();
}

void Voice::setCalls(const QHash<QString, double> &weights, const QStringList &lastNumbers)
{
    if (weights != m_weights && m_mode.isEmpty())
        m_index.reset();
    m_weights = weights;
    m_lastNumbers.clear();
    for (const QString &n : lastNumbers)
        m_lastNumbers << PhoneNumber::key(n);
}

void Voice::work(std::function<void()> job)
{
    m_pool.start(std::move(job));
}

void Voice::prepareIndex()
{
    if (m_memory && m_memory->reload())
        m_index.reset();
    if (m_index)
        return;
    QList<NameIndex::Person> persons;
    for (const QVariant &c : std::as_const(m_contacts)) {
        const QString name = c.toMap().value(QStringLiteral("title")).toString();
        persons << NameIndex::Person{name, m_memory ? m_memory->nickname(name) : QString(), m_memory ? m_memory->heard(name) : QStringList(), m_weights.value(name)};
    }
    // The sentence waits for it: both run on the one thread, in order.
    work([this, persons, language = m_language, contacts = m_contacts] {
        const auto index = NameIndex::build(persons, language);
        QMetaObject::invokeMethod(this, [this, index, contacts, language] {
            if (contacts == m_contacts && language == m_language)
                m_index = index;
        });
    });
}

void Voice::set(const QString &mode, const QString &title)
{
    ++m_step;
    m_misses = 0;
    m_mode = mode;
    m_title = title;
    m_close.stop();
    m_idle.stop();
    Q_EMIT changed();
}

void Voice::open()
{
    if (m_mode.isEmpty())
        Q_EMIT opened();
    m_rows.clear();
    m_page = 0;
    m_hits.clear();
    m_heard.clear();
    m_text.clear();
    m_receiver.clear();
    m_receiverTitle.clear();
    m_confirm = true;
}

void Voice::reset()
{
    open();
    set({}, {});
    if (m_contactsChanged)
        setContacts(m_nextContacts);
}

void Voice::press()
{
    if (m_listening) {
        m_input->stop();
        return;
    }
    if (m_thinking || m_mode == QLatin1String("busy"))
        return;
    m_misses = 0;
    if (m_mode == QLatin1String("choose"))
        return listen(ForChoice);
    if (m_mode == QLatin1String("confirm"))
        return listen(ForAnswer);
    if (m_mode == QLatin1String("dictate"))
        return listen(ForText);
    refresh();
    if (!m_available)
        return;
    open();
    set(QStringLiteral("command"), i18nc("@title voice command", "What shall I do?"));
    prepareIndex();
    listen(ForCommand);
}

void Voice::dictate(const QString &title, bool confirm)
{
    refresh();
    if (!m_available)
        return;
    stopListening();
    open();
    m_receiverTitle = title;
    m_confirm = confirm;
    set(QStringLiteral("dictate"), title);
    listen(ForText);
}

void Voice::showHelp()
{
    stopListening();
    open();
    set(QStringLiteral("help"), i18nc("@title", "Voice commands"));
    m_idle.start();
}

void Voice::notice(const QString &title, const QString &text)
{
    stopListening();
    if (m_mode.isEmpty())
        open();
    m_rows.clear();
    m_heard = text;
    set(QStringLiteral("notice"), title);
    m_close.start(5000);
}

void Voice::close()
{
    if (m_mode.isEmpty())
        return;
    stopListening();
    if (m_output)
        m_output->stop();
    reset();
    Q_EMIT closed();
}

void Voice::stopListening()
{
    ++m_step;
    m_input->cancel();
    m_listening = false;
    m_thinking = false;
    m_level = 0;
}

void Voice::listen(Purpose purpose)
{
    stopListening();
    m_purpose = purpose;
    m_finals.clear();
    if (purpose != ForAnswer)
        m_heard.clear();
    m_idle.stop();
    m_close.stop();
    m_listening = true;
    Q_EMIT changed();
    // The sound has to be over before the recording.
    if (m_output && m_output->installed()) {
        m_output->stop();
        m_output->chime(QStringLiteral("listen"), [this, step = m_step] {
            if (step == m_step)
                startInput();
        });
    } else {
        startInput();
    }
}

void Voice::listenAgain(Purpose purpose)
{
    if (++m_misses < MaxMisses)
        return listen(purpose);
    m_heard.clear();
    m_idle.start();
    Q_EMIT changed();
}

void Voice::startInput()
{
    // A list and a question take one word. Numbers as digits: for
    // telephone numbers and dictated texts.
    m_input->start(m_language, m_purpose != ForText, m_purpose != ForAnswer);
}

void Voice::onFinal(const QString &text)
{
    if (!text.trimmed().isEmpty())
        m_finals << text.trimmed();
    if (m_purpose != ForAnswer)
        m_heard = m_finals.join(u' ');
    Q_EMIT changed();
}

void Voice::onFinished(const QString &error)
{
    const QString sentence = m_finals.join(u' ');
    m_listening = false;
    m_thinking = false;
    m_level = 0;
    if (!error.isEmpty() && sentence.isEmpty()) {
        qWarning("speech recognition: %s", qPrintable(error));
        return notice(error == QLatin1String("busy") ? i18nc("@info", "The microphone is in use") : i18nc("@info", "Speech recognition does not work"));
    }
    if (sentence.isEmpty()) {
        // Lists and questions stay and can be tapped.
        if (m_purpose == ForCommand || m_purpose == ForName || (m_purpose == ForText && m_text.isEmpty()))
            return notice(i18nc("@info", "Nothing was heard"));
        m_idle.start();
        Q_EMIT changed();
        return;
    }
    switch (m_purpose) {
    case ForCommand:
        understand(sentence);
        break;
    case ForName: {
        // The name on its own; or a whole command after all.
        const QString name = VoiceCommands::withoutCommand(sentence, m_language);
        understand(NameIndex::letters(name) != NameIndex::letters(sentence) ? sentence
                   : m_listKind == VoiceCommand::Message                   ? VoiceCommands::messageSentence(name, m_language)
                                                                            : VoiceCommands::callSentence(name, m_language));
        break;
    }
    case ForText:
        m_text = sentence;
        confirmText();
        break;
    case ForChoice:
    case ForAnswer:
        answered(sentence);
        break;
    }
}

void Voice::understand(const QString &sentence)
{
    m_thinking = true;
    Q_EMIT changed();
    // Queued behind the index if that is still being made; this thread
    // then has it already.
    work([this, sentence, step = m_step] {
        QMetaObject::invokeMethod(this, [this, sentence, step] {
            if (step != m_step)
                return;
            work([this, sentence, step, index = m_index, language = m_language] {
                const VoiceCommand command = VoiceCommands::parse(sentence, language, index.get());
                QMetaObject::invokeMethod(this, [this, command, sentence, step] {
                    if (step != m_step)
                        return;
                    m_thinking = false;
                    handle(command, sentence);
                });
            });
        });
    });
}

void Voice::handle(const VoiceCommand &command, const QString &sentence)
{
    static const QHash<int, QString> names{{VoiceCommand::Call, QStringLiteral("call")},     {VoiceCommand::Message, QStringLiteral("message")}, {VoiceCommand::Read, QStringLiteral("read")},
                                           {VoiceCommand::Play, QStringLiteral("play")},     {VoiceCommand::Resume, QStringLiteral("resume")},   {VoiceCommand::Pause, QStringLiteral("pause")},
                                           {VoiceCommand::Next, QStringLiteral("next")},     {VoiceCommand::Previous, QStringLiteral("previous")}, {VoiceCommand::Help, QStringLiteral("help")},
                                           {VoiceCommand::Cancel, QStringLiteral("cancel")}};
    const QString name = names.value(command.kind);
    Q_EMIT understood(name, sentence);
    m_heard = sentence;
    switch (command.kind) {
    case VoiceCommand::None:
        set(QStringLiteral("help"), i18nc("@title", "Not understood"));
        m_idle.start();
        if (m_output && m_output->installed())
            m_output->chime(QStringLiteral("error"));
        break;
    case VoiceCommand::Help:
        showHelp();
        break;
    case VoiceCommand::Cancel:
        close();
        break;
    case VoiceCommand::Call:
    case VoiceCommand::Message:
        m_listKind = command.kind;
        if (!command.text.isEmpty()) {
            m_hits.clear();
            m_page = 0;
            m_unclear = false;
            QString title = command.text;
            for (const QVariant &c : std::as_const(m_contacts))
                for (const QVariant &n : c.toMap().value(QStringLiteral("numbers")).toList())
                    if (PhoneNumber::key(n.toMap().value(QStringLiteral("number")).toString()) == PhoneNumber::key(command.text))
                        title = c.toMap().value(QStringLiteral("title")).toString();
            m_rows = {QVariantMap{{QStringLiteral("title"), title},
                                  {QStringLiteral("subtitle"), title == command.text ? QString() : command.text},
                                  {QStringLiteral("icon"), QStringLiteral("call-start")},
                                  {QStringLiteral("value"), command.text}}};
            set(QStringLiteral("choose"), i18nc("@title", "Call this number?"));
            listen(ForChoice);
        } else if (command.hits.isEmpty() && !m_contacts.isEmpty()) {
            set(QStringLiteral("command"), command.kind == VoiceCommand::Call ? i18nc("@title voice command without a name", "Call whom?") : i18nc("@title voice command without a name", "Message to whom?"));
            m_heard.clear();
            listen(ForName);
        } else {
            showPersons(command.hits, sentence);
        }
        break;
    case VoiceCommand::Play:
        set(QStringLiteral("busy"), i18nc("@title", "Searching for “%1”", command.text));
        m_close.start(20000);
        Q_EMIT done(name, {{QStringLiteral("text"), command.text}});
        break;
    default:
        finish(name);
    }
}

void Voice::showPersons(const QList<NameIndex::Hit> &hits, const QString &sentence)
{
    if (hits.isEmpty()) {
        notice(i18nc("@info", "There are no contacts"));
        return;
    }
    const double best = hits.first().score;
    m_hits = hits;
    m_rows.clear();
    m_page = 0;
    m_sentence = sentence;
    m_unclear = best < SureScore;
    int persons = 0;
    for (const NameIndex::Hit &h : hits) {
        if (h.score < best - (best >= ClearScore ? ClearSpread : Spread) || ++persons > MaxPersons)
            break;
        const QVariantMap c = m_contacts.value(h.person).toMap();
        QVariantList numbers = c.value(QStringLiteral("numbers")).toList();
        // The number used last stands first.
        const auto used = [this](const QVariant &n) {
            const int i = int(m_lastNumbers.indexOf(PhoneNumber::key(n.toMap().value(QStringLiteral("number")).toString())));
            return i < 0 ? int(m_lastNumbers.size()) : i;
        };
        std::stable_sort(numbers.begin(), numbers.end(), [&](const QVariant &a, const QVariant &b) { return used(a) < used(b); });
        // All numbers of the person meant, one of the others: the list has
        // to stay short.
        const bool clear = persons == 1 && (hits.size() == 1 || hits.at(1).score < best - 0.1);
        for (const QVariant &n : clear ? numbers : numbers.mid(0, 1)) {
            const QVariantMap number = n.toMap();
            const QString label = number.value(QStringLiteral("label")).toString();
            const QString nickname = m_memory ? m_memory->nickname(c.value(QStringLiteral("title")).toString()) : QString();
            m_rows << QVariantMap{{QStringLiteral("title"), c.value(QStringLiteral("title"))},
                                  {QStringLiteral("subtitle"), QStringList{nickname, label.isEmpty() || numbers.size() > 1 ? label + (label.isEmpty() ? QString() : QStringLiteral(" · ")) + number.value(QStringLiteral("number")).toString() : label}.filter(QRegularExpression(QStringLiteral("."))).join(QStringLiteral(" · "))},
                                  {QStringLiteral("photo"), c.value(QStringLiteral("photo"))},
                                  {QStringLiteral("initials"), c.value(QStringLiteral("initials"))},
                                  {QStringLiteral("colour"), c.value(QStringLiteral("colour"))},
                                  {QStringLiteral("value"), number.value(QStringLiteral("number"))}};
        }
    }
    const bool message = m_listKind == VoiceCommand::Message;
    set(QStringLiteral("choose"), m_unclear ? i18nc("@title a list of contacts follows", "Did you mean:") : message ? i18nc("@title a list of contacts follows", "Message to:") : i18nc("@title a list of contacts follows", "Call:"));
    listen(ForChoice);
}

void Voice::offer(const QString &title, const QVariantList &rows)
{
    if (m_mode != QLatin1String("busy"))
        return;
    if (rows.isEmpty())
        return notice(i18nc("@info", "Nothing found"), m_heard);
    m_listKind = VoiceCommand::Play;
    m_hits.clear();
    m_rows = rows;
    m_page = 0;
    m_unclear = false;
    set(QStringLiteral("choose"), title);
    listen(ForChoice);
}

void Voice::answered(const QString &sentence)
{
    if (m_purpose == ForAnswer) {
        switch (VoiceCommands::confirmation(sentence, m_language).kind) {
        case VoiceChoice::Send:
            return send();
        case VoiceChoice::Again:
            return again();
        case VoiceChoice::Cancel:
            return close();
        default:
            return listenAgain(ForAnswer);
        }
    }
    const QVariantList shown = rows();
    QStringList names;
    if (!m_hits.isEmpty())
        for (const QVariant &r : shown)
            names << r.toMap().value(QStringLiteral("title")).toString();
    const VoiceChoice c = VoiceCommands::choice(sentence, m_language, int(shown.size()), names);
    switch (c.kind) {
    case VoiceChoice::Number:
        return choose(c.number);
    case VoiceChoice::Yes:
        // Of several it is not clear which one.
        if (shown.size() == 1)
            return choose(1);
        break;
    case VoiceChoice::More:
        return nextPage();
    case VoiceChoice::Again:
        return again();
    case VoiceChoice::Cancel:
        return close();
    case VoiceChoice::Name:
        return refine(sentence);
    default:
        break;
    }
    listenAgain(ForChoice);
}

void Voice::refine(const QString &sentence)
{
    // Another command, a name, or letters: what was heard before still
    // counts.
    m_thinking = true;
    Q_EMIT changed();
    work([this, sentence, step = m_step, index = m_index, language = m_language, before = m_hits, message = m_listKind == VoiceCommand::Message] {
        QList<NameIndex::Hit> hits;
        // A number that was not understood is not a name.
        double fits = 0;
        if (index && !index->persons().isEmpty()) {
            const QString name = VoiceCommands::withoutCommand(sentence, language);
            const bool whole = NameIndex::letters(name) != NameIndex::letters(sentence);
            if (index->spelled(name)) {
                hits = index->rankSpelled(name, {});
                fits = hits.first().score;
                if (!whole)
                    hits = index->rankSpelled(name, before);
            } else {
                hits = index->rank(whole && !message ? sentence : VoiceCommands::callSentence(name, language), NameIndex::Call);
                fits = hits.first().score;
                if (!whole) {
                    QHash<int, double> prior;
                    for (const NameIndex::Hit &h : before)
                        prior.insert(h.person, h.score);
                    for (NameIndex::Hit &h : hits)
                        h.score = (2 * h.score + prior.value(h.person)) / 3;
                    std::stable_sort(hits.begin(), hits.end(), [](const NameIndex::Hit &a, const NameIndex::Hit &b) { return a.score > b.score; });
                }
            }
        }
        QMetaObject::invokeMethod(this, [this, hits, fits, step] {
            if (step != m_step)
                return;
            m_thinking = false;
            if (hits.isEmpty() || fits < SureScore)
                return listenAgain(ForChoice);
            // Only the first sentence is worth learning.
            const QString first = m_sentence;
            const bool unclear = m_unclear;
            showPersons(hits, first);
            m_unclear = unclear;
        });
    });
}

void Voice::choose(int number)
{
    const QVariantList shown = rows();
    if (m_mode != QLatin1String("choose") || number < 1 || number > shown.size())
        return;
    const QVariantMap row = shown.at(number - 1).toMap();
    const QString title = row.value(QStringLiteral("title")).toString();
    if (m_listKind == VoiceCommand::Play)
        return finish(QStringLiteral("chosen"), {{QStringLiteral("index"), m_page * RowsPerPage + number - 1}, {QStringLiteral("title"), title}});
    if (m_unclear && m_memory && !m_sentence.isEmpty()) {
        m_memory->learn(title, m_sentence);
        m_index.reset();
    }
    const QVariantMap receiver{{QStringLiteral("number"), row.value(QStringLiteral("value"))}, {QStringLiteral("title"), title}};
    if (m_listKind == VoiceCommand::Call)
        return finish(QStringLiteral("call"), receiver);
    open();
    m_receiver = receiver;
    m_receiverTitle = title;
    set(QStringLiteral("dictate"), i18nc("@title", "Message to %1", title));
    listen(ForText);
}

void Voice::nextPage()
{
    if (m_mode != QLatin1String("choose"))
        return;
    m_page = more() ? m_page + 1 : 0;
    m_misses = 0;
    listen(ForChoice);
}

void Voice::again()
{
    if (m_mode == QLatin1String("confirm")) {
        m_text.clear();
        set(QStringLiteral("dictate"), m_receiver.isEmpty() ? m_receiverTitle : i18nc("@title", "Message to %1", m_receiverTitle));
        return listen(ForText);
    }
    stopListening();
    m_mode = m_mode.isEmpty() ? m_mode : QStringLiteral("help");
    press();
}

void Voice::confirmText()
{
    if (!m_confirm)
        return finish(QStringLiteral("dictated"), {{QStringLiteral("text"), m_text}});
    m_heard = m_text;
    set(QStringLiteral("confirm"), i18nc("@title", "Send to %1?", m_receiverTitle));
    if (m_readBack && m_output && m_output->languages().contains(m_language))
        m_output->say(m_text, m_language, [this, step = m_step] {
            if (step == m_step)
                listen(ForAnswer);
        });
    else
        listen(ForAnswer);
}

void Voice::send()
{
    if (m_mode != QLatin1String("confirm"))
        return;
    QVariantMap details = m_receiver;
    details.insert(QStringLiteral("text"), m_text);
    finish(m_receiver.isEmpty() ? QStringLiteral("dictated") : QStringLiteral("message"), details);
}

void Voice::finish(const QString &what, const QVariantMap &details)
{
    stopListening();
    if (m_output)
        m_output->stop();
    reset();
    // The wish first: closing gives back what was changed for listening.
    Q_EMIT done(what, details);
    if (m_mode.isEmpty())
        Q_EMIT closed();
}
