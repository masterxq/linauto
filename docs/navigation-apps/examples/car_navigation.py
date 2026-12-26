#!/usr/bin/python3
# SPDX-License-Identifier: CC0-1.0
"""A minimal navigation application for linauto in Python (dbus-python).

Reads what the car measures and shows the next turn in its instrument
cluster. The route is the block of streets that `linauto-hu-sim --drive`
drives round; a real application plans one and compares it with the position.

    car_navigation.py [--seconds N] [--no-guide] [SENSOR[=MILLISECONDS]]...
"""
import argparse
import json
import select
import socket
import time

import dbus

NAME, PATH = 'org.linauto.Session', '/org/linauto/Session'

# The block: a right turn every 266 m, five of them, then the destination.
LEG = 250 + 10 * 3.1416 / 2
ROADS = ['Harbour Road', 'Mill Lane', 'Station Street', 'Garden Street', 'Harbour Road']


class Lines:
    """One JSON object per line over the socket linauto hands out."""

    def __init__(self, fd):
        self.socket = socket.socket(fileno=fd.take())
        self.rest = b''

    def fileno(self):
        return self.socket.fileno()

    def read(self):
        """The objects that arrived; None when linauto closed the connection."""
        data = self.socket.recv(65536)
        if not data:
            return None
        *lines, self.rest = (self.rest + data).split(b'\n')
        return [json.loads(line) for line in lines]

    def write(self, value):
        self.socket.sendall(json.dumps(value).encode() + b'\n')


def call(interface, method, *args):
    service = dbus.SessionBus().get_object(NAME, PATH, introspect=False)
    return Lines(service.get_dbus_method(method, interface)(*args))


def guidance(driven):
    """What the driver has to do next after so many metres."""
    leg = int(driven / LEG)
    left = LEG * (len(ROADS) + 1) - driven
    if left < 20:
        return None
    message = {'cmd': 'guidance', 'to_next_m': (leg + 1) * LEG - driven, 'remaining_m': left, 'remaining_s': left / 9, 'destination': 'Harbour'}
    if leg < len(ROADS):
        message['maneuver'] = {
            'type': 'turn_right', 'text': f'Turn right into {ROADS[leg]}', 'road': ROADS[leg],
            'lanes': [{'arrows': ['straight'], 'use': False}, {'arrows': ['straight', 'right'], 'use': True}],
        }
        if leg + 1 == len(ROADS):
            message['then'] = {'type': 'arrive', 'side': 'right'}
    else:
        message['maneuver'] = {'type': 'arrive', 'side': 'right', 'text': 'Destination on the right'}
    if leg:
        message['road'] = ROADS[leg - 1]
    return message


class Application:
    def __init__(self, sensors, guides):
        self.sensors, self.guides = sensors, guides
        self.values, self.guide = None, None
        self.driven, self.before = 0.0, None
        self.counts, self.told = {}, 0

    def connect(self):
        """False while linauto does not run."""
        try:
            self.values = call('org.linauto.Vehicle1', 'Subscribe', dbus.Dictionary(self.sensors, signature='su'))
            return True
        except dbus.DBusException as e:
            print('linauto:', e.get_dbus_name(), flush=True)
            return False

    def value(self, v):
        sensor = v['sensor']
        self.counts[sensor] = self.counts.get(sensor, 0) + 1
        if self.counts[sensor] == 1 or sensor in ('gear', 'parking_brake', 'lights', 'night', 'driving_status'):
            print('value', json.dumps(v), flush=True)
        if sensor == 'speed':
            # The way driven, from the times of the values, not from now.
            if self.before:
                self.driven += v['speed'] * (v['monotonic_us'] - self.before) / 1e6
            self.before = v['monotonic_us']
            if self.guides and time.monotonic() - self.told > 0.5:
                self.told = time.monotonic()
                self.tell(guidance(self.driven))

    def tell(self, message):
        if message is None:
            print(f'arrived after {self.driven:.0f} m', flush=True)
            self.guides, self.guide = False, None  # closing the socket ends the guidance
            return
        if not self.guide:
            self.guide = call('org.linauto.Navigation1', 'Guide')
        self.guide.write(message)

    def run(self, seconds):
        end = time.monotonic() + seconds
        while (left := end - time.monotonic()) > 0:
            if not self.values and not self.connect():
                time.sleep(min(2, left))
                continue
            for lines in select.select([x for x in (self.values, self.guide) if x], [], [], left)[0]:
                messages = lines.read()
                if messages is None:
                    if lines is self.guide:
                        self.guide = None
                    else:  # linauto ended or started anew
                        self.values = self.before = None
                    continue
                for m in messages:
                    if m['event'] == 'value':
                        self.value(m)
                    else:
                        print('guide' if lines is self.guide else 'values', json.dumps(m), flush=True)
                        if m['event'] == 'stopped':  # another application or the car guides
                            self.guides = False
        print('values:', ', '.join(f'{k} {n}' for k, n in sorted(self.counts.items())), f'; driven {self.driven:.0f} m', flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument('--seconds', type=float, default=1e9)
    p.add_argument('--no-guide', action='store_true')
    p.add_argument('sensor', nargs='*', default=['location', 'speed=200', 'rotation', 'gear', 'parking_brake', 'lights', 'night'])
    a = p.parse_args()
    sensors = {name: int(ms or 0) for name, _, ms in (s.partition('=') for s in a.sensor)}
    try:
        Application(sensors, not a.no_guide).run(a.seconds)
    except KeyboardInterrupt:
        pass


if __name__ == '__main__':
    main()
