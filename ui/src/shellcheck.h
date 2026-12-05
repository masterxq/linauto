// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

class QObject;

/// Responsiveness check of the car compositor: the descriptor named by
/// LINAUTO_SHELL_FD is one end of a SOCK_SEQPACKET socket pair. "h" says
/// once that this shell answers; every "p" of the compositor is answered
/// with "p" from the main loop. A shell that leaves a "p" unanswered for
/// long is killed and started again.
namespace ShellCheck
{
/// Takes the descriptor out of the environment (applications started from
/// here do not inherit it) and sends "h". Call first in main().
void hello();
/// Answers checks from the event loop of the calling thread.
void answer(QObject *parent);
}
