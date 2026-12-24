// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "nameindex.h"
#include "voicecommands.h"
#include "voicememory.h"

#include <QObject>
#include <QStringList>
#include <QThreadPool>
#include <QTimer>
#include <QVariantList>
#include <functional>
#include <memory>

class SpeechInput;
class SpeechOutput;

/// The conversation of the voice commands: listens after a press of the
/// button, understands the sentence, offers numbered lists and asks before
/// anything that reaches other people. It decides nothing about the rest
/// of the car: what the user wants comes as done(). The settings module
/// uses the same conversation for practice, where done() has no effect.
class Voice : public QObject
{
    Q_OBJECT
    /// Speech can be recognised.
    Q_PROPERTY(bool available READ available NOTIFY availableChanged)
    /// Language of the recogniser and the commands.
    Q_PROPERTY(QString language READ language NOTIFY availableChanged)
    /// "" (closed), "command", "choose" (a numbered list), "dictate",
    /// "confirm" (send the text?), "busy" (looking something up), "notice"
    /// (says something and closes by itself), "help".
    Q_PROPERTY(QString mode READ mode NOTIFY changed)
    /// The microphone is open.
    Q_PROPERTY(bool listening READ listening NOTIFY changed)
    /// The sentence is being recognised.
    Q_PROPERTY(bool thinking READ thinking NOTIFY changed)
    /// Loudness of the voice, 0 to 1.
    Q_PROPERTY(double level READ level NOTIFY levelChanged)
    Q_PROPERTY(QString title READ title NOTIFY changed)
    /// What was heard so far, or the dictated text.
    Q_PROPERTY(QString heard READ heard NOTIFY changed)
    /// The page of the list: number, title, subtitle, photo, initials,
    /// colour, icon.
    Q_PROPERTY(QVariantList rows READ rows NOTIFY changed)
    /// There is a next page ("more").
    Q_PROPERTY(bool more READ more NOTIFY changed)
    /// Commands to show: say, does.
    Q_PROPERTY(QVariantList examples READ examples NOTIFY availableChanged)

public:
    /// output: null for a conversation without sounds.
    Voice(SpeechInput *input, SpeechOutput *output, VoiceMemory *memory, QObject *parent = nullptr);
    ~Voice() override;

    bool available() const { return m_available; }
    QString language() const { return m_language; }
    QString mode() const { return m_mode; }
    bool listening() const { return m_listening; }
    bool thinking() const { return m_thinking; }
    double level() const { return m_level; }
    QString title() const { return m_title; }
    QString heard() const { return m_heard; }
    QVariantList rows() const;
    bool more() const { return (m_page + 1) * RowsPerPage < m_rows.size(); }
    QVariantList examples() const;

    static constexpr int RowsPerPage = 5;

    /// Language wanted; the recogniser's own if it does not have it.
    void setLanguage(const QString &language);
    /// Dictated text is read back before it is sent.
    void setReadBack(bool on) { m_readBack = on; }
    /// The contacts as Host::contacts, with how often each name was called
    /// and the numbers called last (newest first). Their index is made when
    /// it is needed first.
    void setContacts(const QVariantList &contacts);
    void setCalls(const QHash<QString, double> &weights, const QStringList &lastNumbers);
    /// Something changed in the memory: the contacts are prepared anew.
    void forgetIndex() { m_index.reset(); }
    /// Seconds a list or question stays without an answer.
    void setPatience(int seconds) { m_idle.setInterval(seconds * 1000); }

    /// The button: listens for a command; while listening, ends the
    /// sentence; with a list or question on the screen, listens for the
    /// answer.
    Q_INVOKABLE void press();
    Q_INVOKABLE void close();
    /// Dictates a text for title (a person or a field); it comes as
    /// done("dictated"). confirm: shown and asked for first.
    Q_INVOKABLE void dictate(const QString &title, bool confirm);
    Q_INVOKABLE void showHelp();
    /// A sentence to try (VoiceCommands::phrase).
    Q_INVOKABLE QString phrase(const QString &kind, const QString &name) const { return VoiceCommands::phrase(kind, name, m_language); }
    /// Row of the shown page, from 1.
    Q_INVOKABLE void choose(int number);
    Q_INVOKABLE void nextPage();
    /// Listens for the command or the text anew.
    Q_INVOKABLE void again();
    /// Sends the dictated text.
    Q_INVOKABLE void send();

    /// Results of what done("play") asked for: rows with title, subtitle,
    /// icon; the choice comes as done("chosen") with "index". Empty: says
    /// that nothing was found.
    void offer(const QString &title, const QVariantList &rows);
    /// Shows a short text and closes after a moment.
    void notice(const QString &title, const QString &text = {});

Q_SIGNALS:
    void availableChanged();
    void changed();
    void levelChanged();
    /// The conversation begins, before the first sound.
    void opened();
    void closed();
    /// What the user wants:
    /// "call" (number, title), "message" (number, title, text), "dictated"
    /// (text), "read", "play" (text; answered with offer()), "chosen"
    /// (index), "resume", "pause", "next", "previous".
    void done(const QString &what, const QVariantMap &details);
    /// A sentence was understood as a command ("" if not): for practice.
    void understood(const QString &what, const QString &heard);

private:
    /// What the next sentence is for.
    enum Purpose { ForCommand, ForName, ForChoice, ForText, ForAnswer };
    struct Persons {
        QVariantList contacts;
        std::shared_ptr<const NameIndex> index;
    };
    void refresh();
    void open();
    void reset();
    void set(const QString &mode, const QString &title);
    void listen(Purpose purpose);
    void startInput();
    void stopListening();
    void listenAgain(Purpose purpose);
    void onFinal(const QString &text);
    void onFinished(const QString &error);
    void work(std::function<void()> job);
    void prepareIndex();
    void understand(const QString &sentence);
    void handle(const VoiceCommand &command, const QString &sentence);
    void showPersons(const QList<NameIndex::Hit> &hits, const QString &sentence);
    void answered(const QString &sentence);
    void refine(const QString &sentence);
    void confirmText();
    void finish(const QString &what, const QVariantMap &details = {});

    SpeechInput *m_input;
    SpeechOutput *m_output;
    VoiceMemory *m_memory;
    /// One thread: the sounds of words are made one after the other.
    QThreadPool m_pool;
    QTimer m_idle;
    QTimer m_close;

    bool m_available = false;
    QString m_wanted;
    QString m_language;
    QString m_mode;
    bool m_listening = false;
    /// Answers in a row that were none.
    int m_misses = 0;
    bool m_thinking = false;
    double m_level = 0;
    QString m_title;
    QString m_heard;
    /// Grows with every step: results of older ones are dropped.
    int m_step = 0;
    Purpose m_purpose = ForCommand;
    QStringList m_finals;

    QVariantList m_contacts;
    QVariantList m_nextContacts;
    bool m_contactsChanged = false;
    std::shared_ptr<const NameIndex> m_index;
    QHash<QString, double> m_weights;
    QStringList m_lastNumbers;

    /// The list: what it is for, its rows and the persons it was made from.
    VoiceCommand::Kind m_listKind = VoiceCommand::None;
    QVariantList m_rows;
    int m_page = 0;
    QList<NameIndex::Hit> m_hits;
    /// The sentence that led to the list, to learn from if it was unclear.
    QString m_sentence;
    bool m_unclear = false;

    /// Where the dictated text goes: number and title, or empty for the
    /// caller of dictate().
    QVariantMap m_receiver;
    QString m_receiverTitle;
    bool m_confirm = true;
    bool m_readBack = true;
    QString m_text;
};
