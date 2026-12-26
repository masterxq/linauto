# Registration and activation

## Desktop entry

The host lists every desktop entry (XDG data directories, `applications/`) with these keys in
`[Desktop Entry]`:

```ini
X-Linauto-Car=template
X-Linauto-BusName=org.example.Podcasts.Car
X-Linauto-Api=1
X-Linauto-Categories=media;
X-Linauto-Icon=org.example.Podcasts-car
```

| Key | Meaning |
|---|---|
| `X-Linauto-Car` | `template`: the application implements org.linauto.CarApp1. `projection` shows the window of the application instead (fallback for applications without templates). |
| `X-Linauto-BusName` | well-known name on the session bus that owns `/org/linauto/CarApp` |
| `X-Linauto-Api` | major version of the interface (`1`). Entries naming another major version are listed as needing another version of linauto and never called. |
| `X-Linauto-Categories` | what the application is for, see below |
| `X-Linauto-Icon` | optional: an icon for the car, used instead of `Icon` wherever the car shows the application (its tile, its notifications). Same form as `Icon`: a name of the icon theme or an absolute path. |

`Name` (with its translations) and, without `X-Linauto-Icon`, `Icon` come from the same entry. `NoDisplay=true` keeps the entry out of
the launcher of the phone and does not hide it from the car.

The host talks only to names listed in desktop entries. Which entry an application has in the
notification settings (and so which visibility applies) is the notifyrc file whose `[Global]`
`DesktopEntry` names this desktop entry, and the desktop entry itself; the stricter setting applies.

## Categories

`X-Linauto-Categories` is a list of names separated by `;`. The host acts on them; unknown names are
ignored (`linauto-app-check` reports them).

| Category | Meaning for the host |
|---|---|
| `messaging` | The application shows conversations or messages of people. It is required for such applications: while "do not disturb" of the phone is on, the car does not offer the application at all (no tile, no screens, `Host1.Open` is ignored), and screens of it that are open close. |
| `media` | The application plays music, podcasts or radio. The media section of the car opens its root screen (the only such application, or the one the user chose) and starts it with that; "play" starts it again if it played last. It needs an MPRIS player whose `DesktopEntry` is this desktop entry, and `CanPlay` has to become true within 10 s after a start if it can go on with what it played. |
| `navigation` | The root screen is a `map`; it fills the map section and a tile of the start page ([../navigation-apps/map.md](../navigation-apps/map.md)). |
| `calling`, `poi`, `weather`, `iot`, `utility` | no effect yet |

The key also applies to `X-Linauto-Car=projection`: a projected messenger is not offered under "do not
disturb" either. An application with several purposes that names `messaging` is hidden as a whole.

A `messaging` application is also a messenger of the car: the user can make it the one the messages place
of the car opens, and it is offered beside the other messengers with the number of its notifications.

An application of both `media` and `messaging` counts as a messenger only.

## D-Bus activation

Install a service file so that the first call starts the application:

```ini
# /usr/share/dbus-1/services/org.example.Podcasts.Car.service
[D-BUS Service]
Name=org.example.Podcasts.Car
Exec=/usr/bin/podcasts --car-service
```

A `SystemdService=` line may name a systemd user unit instead.

## One process for phone and car

The data an application shows in the car is the data of its running instance. Rules:

1. If the application already runs, the same process owns the car bus name and answers.
2. Started for the car (`--car-service` or by activation), the application opens no window.
3. If the user then opens the application on the phone, the running process shows its window instead of
   starting a second instance (the pattern of `KDBusService` with `Unique`).
4. After `Goodbye` (the car is gone or the application was not used for 5 minutes), a process that was
   started only for the car quits after a short while (the examples wait 30 s).

The car bus name may be the main bus name of the application or a second name owned by the same process.

## Only the host may call

Screens can contain messages. An application answers org.linauto.CarApp1 only for the owner of
`org.linauto.Host` (check the sender of each call against `GetNameOwner("org.linauto.Host")`) and replies
`org.linauto.Error.Denied` to everybody else. `liblinauto-car` does this; development tools need the
application to be started with `LINAUTO_CAR_ANY_CALLER=1`.
