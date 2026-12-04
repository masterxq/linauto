// SPDX-License-Identifier: GPL-3.0-or-later
#include "phonenumber.h"

QString PhoneNumber::normalized(const QString &number)
{
    QString out;
    for (const QChar c : number) {
        if (c.isDigit())
            out += c;
        else if (c == QLatin1Char('+') && out.isEmpty())
            out += c;
    }
    return out;
}

QString PhoneNumber::key(const QString &number)
{
    QString digits;
    for (const QChar c : number)
        if (c.isDigit())
            digits += c;
    return digits.right(9);
}
