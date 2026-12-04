// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QString>

namespace PhoneNumber
{
/// Digits of `number`, with a leading + kept.
QString normalized(const QString &number);

/// Key for matching numbers written in national and international form:
/// the last nine digits (all digits of shorter numbers).
QString key(const QString &number);
}
