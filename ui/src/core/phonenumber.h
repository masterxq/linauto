// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QString>

namespace PhoneNumber
{
/// `number` as it is dialled: its digits, with a leading + kept.
QString normalized(const QString &number);

/// Whether this is a code for the network or the phone ("*100#"), not a
/// number to call.
bool isCode(const QString &number);

/// Key for matching numbers written in national and international form:
/// the last nine digits (all digits of shorter numbers).
QString key(const QString &number);
}
