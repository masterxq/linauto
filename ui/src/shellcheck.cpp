// SPDX-License-Identifier: GPL-3.0-or-later
#include "shellcheck.h"

#include <QObject>
#include <QSocketNotifier>
#include <QtGlobal>

#include <cerrno>
#include <fcntl.h>
#include <sys/socket.h>
#include <unistd.h>

static int s_fd = -1;

void ShellCheck::hello()
{
    bool ok = false;
    const int fd = qEnvironmentVariableIntValue("LINAUTO_SHELL_FD", &ok);
    qunsetenv("LINAUTO_SHELL_FD");
    if (!ok || fd < 3)
        return;
    int type = 0;
    socklen_t len = sizeof(type);
    if (getsockopt(fd, SOL_SOCKET, SO_TYPE, &type, &len) != 0 || type != SOCK_SEQPACKET)
        return;
    fcntl(fd, F_SETFD, FD_CLOEXEC);
    if (send(fd, "h", 1, MSG_NOSIGNAL) == 1)
        s_fd = fd;
}

void ShellCheck::answer(QObject *parent)
{
    if (s_fd < 0)
        return;
    auto *notifier = new QSocketNotifier(s_fd, QSocketNotifier::Read, parent);
    QObject::connect(notifier, &QSocketNotifier::activated, notifier, [notifier] {
        char buf[16];
        const ssize_t n = recv(s_fd, buf, sizeof(buf), MSG_DONTWAIT);
        if (n == 0 || (n < 0 && errno != EAGAIN && errno != EINTR)) {
            // The compositor is gone.
            notifier->setEnabled(false);
            return;
        }
        for (ssize_t i = 0; i < n; ++i)
            if (buf[i] == 'p')
                send(s_fd, "p", 1, MSG_NOSIGNAL | MSG_DONTWAIT);
    });
}
