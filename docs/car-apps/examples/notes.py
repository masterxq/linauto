#!/usr/bin/python3
# SPDX-License-Identifier: CC0-1.0
"""A minimal application with org.linauto.CarApp1 in Python (dbus-python, GLib).

Offers a list of notes, a page per note and an action that adds one. Install
the desktop entry and the D-Bus service file next to it (see
docs/car-apps/registration.md) or run it by hand while linauto-ui runs.
"""
import os
import time

import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

BUS_NAME = 'org.example.CarNotes'
PATH = '/org/linauto/CarApp'
IFACE = 'org.linauto.CarApp1'
HOST = 'org.linauto.Host'

NOTES = [
    {'id': '1', 'title': 'Shopping', 'text': 'Bread, milk, apples', 'time': time.time() - 3600},
    {'id': '2', 'title': 'Garage', 'text': 'Tyres on Friday at 9', 'time': time.time() - 86400},
]


def sv(value):
    """Python values as D-Bus values for a{sv}: maps as a{sv}, lists of maps as aa{sv}."""
    if isinstance(value, dict):
        return dbus.Dictionary({k: sv(x) for k, x in value.items()}, signature='sv')
    if isinstance(value, list):
        if value and isinstance(value[0], dict):
            return dbus.Array([sv(x) for x in value], signature='a{sv}')
        return dbus.Array(value, signature='s')
    return value


class Denied(dbus.DBusException):
    _dbus_error_name = 'org.linauto.Error.Denied'


class NotFound(dbus.DBusException):
    _dbus_error_name = 'org.linauto.Error.NotFound'


class CarApp(dbus.service.Object):
    def __init__(self, bus):
        super().__init__(bus, PATH)
        self.bus = bus
        self.locale = 'en'
        self.quit_timer = None

    def check(self, sender):
        # Screens can hold private data: answer only the car user interface.
        try:
            owner = self.bus.get_name_owner(HOST)
        except dbus.DBusException:
            owner = None
        if sender != owner and os.environ.get('LINAUTO_CAR_ANY_CALLER') != '1':
            raise Denied('only the owner of org.linauto.Host may call this')

    def t(self, en, de):
        return de if self.locale.startswith('de') else en

    @dbus.service.method(IFACE, in_signature='a{sv}', out_signature='a{sv}', sender_keyword='sender')
    def Hello(self, host, sender=None):
        self.check(sender)
        self.locale = str(host.get('locale', 'en'))
        if self.quit_timer:
            GLib.source_remove(self.quit_timer)
            self.quit_timer = None
        return sv({'api': dbus.UInt32(0), 'root': '/'})

    @dbus.service.method(IFACE, in_signature='sa{sv}', out_signature='a{sv}', sender_keyword='sender')
    def GetScreen(self, path, context, sender=None):
        self.check(sender)
        self.locale = str(context.get('locale', self.locale))
        if path == '/':
            rows = [{'id': n['id'], 'title': n['title'], 'text': [n['text']],
                     'time': dbus.Int64(int(n['time'] * 1000)), 'push': '/note/' + n['id'],
                     'image': {'id': 'note:' + n['id'], 'rev': dbus.UInt32(1), 'kind': 'icon'},
                     # The title stays at "only the sender", the text is content.
                     'privacy': {'sender': n['title']}} for n in NOTES]
            return sv({'type': 'list', 'title': self.t('Notes', 'Notizen'), 'rows': rows,
                       'empty': self.t('No notes', 'Keine Notizen'),
                       'actions': [{'id': 'add', 'title': self.t('Add', 'Neu'), 'icon': 'list-add',
                                    'input': {'field': 'new', 'prompt': self.t('New note', 'Neue Notiz'), 'confirm': False}}]})
        if path.startswith('/note/'):
            for n in NOTES:
                if path == '/note/' + n['id']:
                    return sv({'type': 'pane', 'title': n['title'],
                               'rows': [{'title': self.t('Note', 'Notiz'), 'text': n['text']}],
                               'privacy': {'sender': n['title']},
                               'actions': [{'id': 'delete', 'title': self.t('Delete', 'Löschen'),
                                            'icon': 'edit-delete', 'style': 'destructive'}]})
        raise NotFound(path)

    @dbus.service.method(IFACE, in_signature='sssu', out_signature='aa{sv}', sender_keyword='sender')
    def GetItems(self, path, list_name, offset, count, sender=None):
        self.check(sender)
        raise NotFound(list_name)

    @dbus.service.method(IFACE, in_signature='ssa{sv}', out_signature='a{sv}', sender_keyword='sender')
    def Activate(self, path, action, args, sender=None):
        self.check(sender)
        if action == 'delete' and path.startswith('/note/'):
            NOTES[:] = [n for n in NOTES if '/note/' + n['id'] != path]
            self.Invalidated(['/'])
            return sv({'pop': dbus.UInt32(1), 'toast': self.t('Deleted', 'Gelöscht')})
        raise NotFound(action)

    @dbus.service.method(IFACE, in_signature='sss', out_signature='a{sv}', sender_keyword='sender')
    def SubmitText(self, path, field, text, sender=None):
        self.check(sender)
        if field == 'new':
            NOTES.insert(0, {'id': str(int(time.time() * 1000)), 'title': text[:40], 'text': text, 'time': time.time()})
            return sv({'invalidate': ['/'], 'toast': self.t('Saved', 'Gespeichert')})
        raise NotFound(field)

    @dbus.service.method(IFACE, in_signature='su', out_signature='sh', sender_keyword='sender')
    def GetImage(self, image_id, size, sender=None):
        self.check(sender)
        # SVG text in a memfd: read by the host from offset 0.
        svg = ('<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">'
               '<rect width="64" height="64" rx="12" fill="#f6c343"/>'
               '<path d="M16 20h32M16 32h32M16 44h20" stroke="#5b4a12" stroke-width="5"/></svg>').encode()
        fd = os.memfd_create('note-icon')
        os.write(fd, svg)
        reply = dbus.types.UnixFd(fd)
        os.close(fd)
        return 'image/svg+xml', reply

    @dbus.service.method(IFACE, in_signature='s', out_signature='s', sender_keyword='sender')
    def ResolveConversation(self, conversation_id, sender=None):
        self.check(sender)
        raise NotFound(conversation_id)

    @dbus.service.method(IFACE, in_signature='s', out_signature='', sender_keyword='sender')
    def ScreenClosed(self, path, sender=None):
        pass

    @dbus.service.method(IFACE, in_signature='', out_signature='', sender_keyword='sender')
    def Goodbye(self, sender=None):
        # Started for the car only: quit a while after the host left.
        self.quit_timer = GLib.timeout_add_seconds(30, loop.quit)

    @dbus.service.signal(IFACE, signature='as')
    def Invalidated(self, paths):
        pass

    @dbus.service.method('org.freedesktop.DBus.Properties', in_signature='ss', out_signature='v')
    def Get(self, interface, name):
        if interface == IFACE and name == 'ApiVersion':
            return dbus.UInt32(0)
        raise dbus.DBusException('org.freedesktop.DBus.Error.UnknownProperty')

    @dbus.service.method('org.freedesktop.DBus.Properties', in_signature='s', out_signature='a{sv}')
    def GetAll(self, interface):
        return {'ApiVersion': dbus.UInt32(0)} if interface == IFACE else {}


if __name__ == '__main__':
    dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
    session = dbus.SessionBus()
    name = dbus.service.BusName(BUS_NAME, session)
    app = CarApp(session)
    loop = GLib.MainLoop()
    loop.run()
