// SPDX-License-Identifier: GPL-3.0-or-later
#include "phonenumber.h"

#include <QRegularExpression>

QString PhoneNumber::normalized(const QString &number)
{
    // What follows a pause is typed during the call, not dialled.
    static const QRegularExpression pause(QStringLiteral("[,;].*$"), QRegularExpression::DotMatchesEverythingOption);
    // "+49 (0)151": the zero is for calls within the country only. Italian
    // numbers keep it.
    static const QRegularExpression abroad(QStringLiteral("^\\s*(\\+|00)(?!\\s*39)"));
    static const QRegularExpression zero(QStringLiteral("\\(\\s*0\\s*\\)"));
    QString text = number;
    text.remove(pause);
    if (text.contains(abroad))
        text.remove(zero);
    QString out;
    for (const QChar c : std::as_const(text)) {
        if (c.isDigit())
            out += QChar(u'0' + c.digitValue());
        else if (c == QLatin1Char('+') && out.isEmpty())
            out += c;
    }
    return out;
}

bool PhoneNumber::isCode(const QString &number)
{
    return number.contains(QLatin1Char('*')) || number.contains(QLatin1Char('#'));
}

QString PhoneNumber::key(const QString &number)
{
    QString digits;
    for (const QChar c : number)
        if (c.isDigit())
            digits += c;
    return digits.right(9);
}
