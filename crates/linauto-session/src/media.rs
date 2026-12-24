//! The music of the car: which player the media keys and the buttons of
//! the car user interface act on, starting the music application that
//! played last, and what is remembered of it.
//!
//! One place decides, because the keys of the car also work without the
//! user interface. Players are followed only while a car is connected.
//! Nothing is started in advance: what played last is kept in a file, and
//! its application is started when somebody asks for music.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use tokio::sync::{mpsc, watch};
use zbus::object_server::SignalEmitter;

use zbus::{interface, Connection, OwnedVariant, Variant};

use crate::bus::{State, OBJECT_PATH};
use crate::config;
use crate::mpris;

/// A player that is no music application (a browser) counts as the current
/// one only after playing for this long: a short sound does not replace
/// the music.
const ADOPT_AFTER: Duration = Duration::from_secs(10);
/// "Play" within this time after the car connected does not start an
/// application: some cars send it by themselves.
const NO_START: Duration = Duration::from_secs(10);
/// An application that was started has this long until it can play.
const START_LIMIT: Duration = Duration::from_secs(10);
/// One that runs and still cannot play after this has nothing to play.
const LOAD_LIMIT: Duration = Duration::from_secs(4);
/// Playing on by itself (if chosen) waits until the outputs of the car are
/// there.
const RESUME_AFTER: Duration = Duration::from_secs(2);
/// Largest cover picture that is kept.
const MAX_COVER: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    PlayPause,
    Play,
    Pause,
    Next,
    Previous,
}

pub enum Command {
    Key(Action),
    /// The music application with this desktop entry was chosen in the car.
    Select(String),
    /// The player with this bus name was chosen in the car.
    Choose(String),
}

/// An application of the category "media" that the session bus can start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicApp {
    pub id: String,
    pub bus_name: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Track {
    title: String,
    artist: String,
    album: String,
    art: String,
}

#[derive(Debug, Clone, Default)]
struct Player {
    owner: String,
    /// Desktop entry, or empty.
    app: String,
    identity: String,
    playing: bool,
    can_play: bool,
    since: Option<Instant>,
    track: Track,
}

/// What played last; kept in a file.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Last {
    app: String,
    name: String,
    title: String,
    artist: String,
    album: String,
    /// Copy of the cover, or empty.
    art: String,
}

struct Starting {
    app: MusicApp,
    until: Instant,
    /// Its player is there; `until` is then the limit for loading.
    loading: bool,
}

/// What a key or button does.
#[derive(Debug, PartialEq, Eq)]
enum Do {
    Nothing,
    Call(String, Action),
    Start(MusicApp),
    /// The user has to choose: the car shows the media section.
    Show,
    CancelStart,
}

/// The decision, without the bus.
#[derive(Default)]
struct Core {
    players: BTreeMap<String, Player>,
    current: Option<String>,
    last: Last,
    /// URL of the cover of `last`, as the player gave it.
    art: String,
    starting: Option<Starting>,
    connected: Option<Instant>,
    apps: Vec<MusicApp>,
    /// Desktop entry of the chosen music application, or empty.
    standard: String,
}

impl Core {
    fn app(&self, id: &str) -> Option<&MusicApp> {
        self.apps.iter().find(|a| a.id == id)
    }

    /// The music application that is started if nothing else is known: the
    /// chosen one, or the only one.
    fn standard(&self) -> Option<&MusicApp> {
        self.app(&self.standard).or(if self.apps.len() == 1 { self.apps.first() } else { None })
    }

    /// The player heard now: the current one, else the one that started last.
    fn playing(&self) -> Option<&String> {
        if let Some(c) = self.current.as_ref().filter(|c| self.players.get(*c).is_some_and(|p| p.playing)) {
            return Some(c);
        }
        self.players.iter().filter(|(_, p)| p.playing).max_by_key(|(_, p)| p.since).map(|(n, _)| n)
    }

    /// The player the car shows.
    fn shown(&self) -> Option<&String> {
        self.current.as_ref().filter(|c| self.players.contains_key(*c)).or_else(|| self.playing())
    }

    fn decide(&self, action: Action, now: Instant) -> Do {
        let playing = self.playing();
        match action {
            Action::Next | Action::Previous => match playing.or(self.current.as_ref().filter(|c| self.players.contains_key(*c))) {
                Some(p) => Do::Call(p.clone(), action),
                None => Do::Nothing,
            },
            Action::Pause | Action::PlayPause if self.starting.is_some() => Do::CancelStart,
            Action::Pause => playing.map_or(Do::Nothing, |p| Do::Call(p.clone(), Action::Pause)),
            Action::PlayPause => playing.map_or_else(|| self.play(), |p| Do::Call(p.clone(), Action::Pause)),
            Action::Play if playing.is_some() || self.starting.is_some() => Do::Nothing,
            Action::Play => match self.play() {
                Do::Start(_) | Do::Show if self.connected.is_none_or(|c| now.duration_since(c) < NO_START) => Do::Nothing,
                d => d,
            },
        }
    }

    /// Nothing plays: what "play" means then.
    fn play(&self) -> Do {
        let current = self.current.as_ref().and_then(|c| self.players.get_key_value(c));
        if let Some((name, p)) = current {
            return match self.app(&p.app) {
                // Still loading, or nothing to play.
                Some(app) if !p.can_play => Do::Start(app.clone()),
                _ => Do::Call(name.clone(), Action::Play),
            };
        }
        if let Some(app) = self.app(&self.last.app) {
            return Do::Start(app.clone());
        }
        if let Some(app) = self.standard() {
            return Do::Start(app.clone());
        }
        match self.players.iter().find(|(_, p)| p.can_play) {
            Some((name, _)) => Do::Call(name.clone(), Action::Play),
            None => Do::Show,
        }
    }

    /// Makes the player that has earned it the current one; returns when to
    /// look again.
    fn adopt(&mut self, now: Instant) -> Option<Instant> {
        if self.current.as_ref().is_some_and(|c| !self.players.contains_key(c)) {
            self.current = None;
        }
        let mut again = None;
        let mut best: Option<(&String, Instant)> = None;
        for (name, p) in self.players.iter().filter(|(_, p)| p.playing) {
            let Some(since) = p.since else { continue };
            let due = if self.apps.iter().any(|a| a.id == p.app) { since } else { since + ADOPT_AFTER };
            if due > now {
                again = Some(again.map_or(due, |a: Instant| a.min(due)));
            } else if best.is_none_or(|(_, s)| since > s) {
                best = Some((name, since));
            }
        }
        // One that plays on is not replaced by one that started before it.
        if let Some((name, _)) = best {
            self.current = Some(name.clone());
        }
        again
    }

    /// Takes over what the current player plays; true if that is news.
    fn remember(&mut self) -> bool {
        let Some(p) = self.current.as_ref().and_then(|c| self.players.get(c)).filter(|p| p.playing && !p.track.title.is_empty()) else { return false };
        let name = self.app(&p.app).map(|a| a.name.clone()).unwrap_or_else(|| p.identity.clone());
        let l = &self.last;
        if (&l.app, &l.name, &l.title, &l.artist, &l.album) == (&p.app, &name, &p.track.title, &p.track.artist, &p.track.album) && self.art == p.track.art {
            return false;
        }
        let t = p.track.clone();
        self.art = t.art;
        self.last = Last { app: p.app.clone(), name, title: t.title, artist: t.artist, album: t.album, art: String::new() };
        true
    }

    fn select(&mut self, id: &str) {
        // Looking into another library does not take the music away.
        if self.playing().is_some() {
            return;
        }
        let Some(app) = self.app(id).cloned() else { return };
        self.current = self.players.iter().find(|(_, p)| p.app == id).map(|(n, _)| n.clone());
        if self.last.app != id {
            self.last = Last { app: app.id, name: app.name, ..Last::default() };
        }
    }
}

/// State of org.linauto.Media1.
#[derive(Debug, Clone, Default, PartialEq)]
struct Shown {
    player: String,
    starting: String,
    last: Last,
}

struct MediaIface {
    shown: Shown,
    commands: mpsc::UnboundedSender<Command>,
}

impl MediaIface {
    fn key(&self, a: Action) {
        let _ = self.commands.send(Command::Key(a));
    }
}

#[interface(name = "org.linauto.Media1")]
impl MediaIface {
    /// Bus name of the player the media keys act on; empty if none runs.
    #[zbus(property)]
    fn player(&self) -> String {
        self.shown.player.clone()
    }

    /// Desktop entry of the music application that is being started.
    #[zbus(property)]
    fn starting(&self) -> String {
        self.shown.starting.clone()
    }

    /// What played last, also while no player runs: app, name, title,
    /// artist, album, art (a file).
    #[zbus(property)]
    fn last(&self) -> HashMap<String, String> {
        let l = &self.shown.last;
        [("app", &l.app), ("name", &l.name), ("title", &l.title), ("artist", &l.artist), ("album", &l.album), ("art", &l.art)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    fn play_pause(&self) {
        self.key(Action::PlayPause);
    }
    fn play(&self) {
        self.key(Action::Play);
    }
    fn pause(&self) {
        self.key(Action::Pause);
    }
    fn next(&self) {
        self.key(Action::Next);
    }
    fn previous(&self) {
        self.key(Action::Previous);
    }
    /// The music application with this desktop entry was chosen in the car.
    fn select(&self, app: String) {
        let _ = self.commands.send(Command::Select(app));
    }
    /// The player with this bus name was chosen in the car.
    fn choose(&self, player: String) {
        let _ = self.commands.send(Command::Choose(player));
    }

    /// "Play" without anything to play: the user has to choose.
    #[zbus(signal)]
    async fn show_media(e: &SignalEmitter<'_>) -> zbus::Result<()>;
    /// The application did not get ready to play in time.
    #[zbus(signal)]
    async fn start_failed(e: &SignalEmitter<'_>, app: &str, name: &str) -> zbus::Result<()>;
}

/// Starts the service; the media keys of the car go to the returned sender.
pub fn start(conn: Connection, state: watch::Receiver<State>) -> mpsc::UnboundedSender<Command> {
    let (tx, rx) = mpsc::unbounded_channel();
    let commands = tx.clone();
    tokio::spawn(async move {
        if let Err(e) = run(conn, state, commands, rx).await {
            log::warn!("media keys do not work: {e}");
        }
    });
    tx
}

async fn run(conn: Connection, mut state: watch::Receiver<State>, commands: mpsc::UnboundedSender<Command>, mut rx: mpsc::UnboundedReceiver<Command>) -> zbus::Result<()> {
    let dir = config::state_dir();
    let mut core = Core { last: load(&dir), ..Core::default() };
    let shown = Shown { last: core.last.clone(), ..Shown::default() };
    conn.object_server().at(OBJECT_PATH, MediaIface { shown, commands }).await?;
    loop {
        // A press without a car is not kept for the next one.
        while !state.borrow_and_update().connected {
            tokio::select! {
                r = state.changed() => if r.is_err() { return Ok(()) },
                c = rx.recv() => if c.is_none() { return Ok(()) },
            }
        }
        if let Err(e) = drive(&conn, &mut state, &mut rx, &mut core, &dir).await {
            log::warn!("media: {e}");
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        core.players.clear();
        core.current = None;
        core.starting = None;
        core.connected = None;
        publish(&conn, &core).await;
    }
}

/// Follows the players until the car is gone.
async fn drive(conn: &Connection, state: &mut watch::Receiver<State>, rx: &mut mpsc::UnboundedReceiver<Command>, core: &mut Core, dir: &Path) -> zbus::Result<()> {
    let now = Instant::now();
    core.connected = Some(now);
    core.apps = tokio::task::spawn_blocking(music_apps).await.unwrap_or_default();
    let choice = config::MediaChoice::load();
    core.standard = choice.player;
    let mut resume = choice.resume.then_some(now + RESUME_AFTER);

    let dbus = zbus::fdo::DBusProxy::new(conn).await?;
    let mut names = dbus.receive_name_owner_changed().await?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus.Properties")
        .member("PropertiesChanged")
        .path(mpris::PATH)
        .build()?;
    let mut changes = zbus::MessageStream::for_match_rule(rule, conn, std::num::NonZero::new(64)).await?;
    for name in mpris::players(conn).await {
        if let Some(p) = read_player(conn, &name).await {
            core.players.insert(name, p);
        }
    }
    loop {
        let now = Instant::now();
        let again = core.adopt(now);
        if core.remember() {
            let (d, last, art) = (dir.to_path_buf(), core.last.clone(), core.art.clone());
            core.last = tokio::task::spawn_blocking(move || save(&d, last, &art)).await.unwrap_or_else(|_| core.last.clone());
        }
        started(conn, core, now).await;
        publish(conn, core).await;
        if resume.is_some_and(|r| r <= now) {
            resume = None;
            // Only what played before; the car does not start by itself
            // something that was never heard.
            if core.playing().is_none() && !core.last.title.is_empty() {
                let d = core.play();
                if d != Do::Show {
                    log::info!("music plays on in the car");
                    act(conn, core, d).await;
                    continue;
                }
            }
        }
        let next = [again, resume, core.starting.as_ref().map(|s| s.until)].into_iter().flatten().min();
        tokio::select! {
            r = state.changed() => {
                if r.is_err() || !state.borrow_and_update().connected {
                    return Ok(());
                }
            }
            c = rx.recv() => {
                resume = None;
                match c {
                    Some(Command::Key(a)) => {
                        // The settings page may have changed the choice.
                        core.standard = config::MediaChoice::load().player;
                        let d = core.decide(a, Instant::now());
                        log::info!("media key {a:?}: {d:?}");
                        act(conn, core, d).await;
                    }
                    Some(Command::Select(app)) => core.select(&app),
                    Some(Command::Choose(p)) => {
                        if core.players.contains_key(&p) && core.playing().is_none_or(|n| *n == p) {
                            core.current = Some(p);
                        } else if core.players.contains_key(&p) {
                            // Another one plays: the chosen one takes over.
                            if let Some(n) = core.playing().cloned() {
                                mpris::send(conn, &n, Action::Pause).await;
                                if let Some(o) = core.players.get_mut(&n) {
                                    o.playing = false;
                                }
                            }
                            mpris::send(conn, &p, Action::Play).await;
                            core.current = Some(p);
                        }
                    }
                    None => return Ok(()),
                }
            }
            Some(n) = names.next() => {
                if let Ok(a) = n.args() {
                    let name = a.name().to_string();
                    if name.starts_with(mpris::PREFIX) {
                        core.players.remove(&name);
                        if a.new_owner().is_some() {
                            if let Some(p) = read_player(conn, &name).await {
                                core.players.insert(name, p);
                            }
                        }
                    }
                }
            }
            Some(m) = changes.next() => {
                let Ok(m) = m else { continue };
                let owner = m.header().sender().map(|s| s.to_string()).unwrap_or_default();
                let Ok((_, props, _)) = m.body().deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>() else { continue };
                for p in core.players.values_mut().filter(|p| p.owner == owner) {
                    apply(p, &props);
                }
            }
            _ = tokio::time::sleep_until(next.unwrap_or_else(Instant::now).into()), if next.is_some() => {}
        }
    }
}

async fn act(conn: &Connection, core: &mut Core, d: Do) {
    match d {
        Do::Nothing => {}
        Do::Call(name, a) => {
            if a == Action::Play {
                core.current = Some(name.clone());
            }
            mpris::send(conn, &name, a).await;
        }
        Do::CancelStart => core.starting = None,
        Do::Show => emit(conn, None).await,
        Do::Start(app) => {
            log::info!("starting {}", app.id);
            core.starting = Some(Starting { app: app.clone(), until: Instant::now() + START_LIMIT, loading: false });
            let conn = conn.clone();
            tokio::spawn(async move {
                let Ok(dbus) = zbus::fdo::DBusProxy::new(&conn).await else { return };
                let Ok(name) = zbus::names::WellKnownName::try_from(app.bus_name.as_str()) else { return };
                if let Err(e) = dbus.start_service_by_name(name, 0).await {
                    log::warn!("starting {}: {e}", app.id);
                }
            });
        }
    }
}

/// Plays once the application that was started can, or gives up.
async fn started(conn: &Connection, core: &mut Core, now: Instant) {
    let Some(s) = &mut core.starting else { return };
    let player = core.players.iter().find(|(_, p)| p.app == s.app.id).map(|(n, p)| (n.clone(), p.can_play, p.playing));
    if player.is_some() && !s.loading {
        s.loading = true;
        s.until = s.until.min(now + LOAD_LIMIT);
    }
    match player {
        Some((_, _, true)) => core.starting = None,
        Some((name, true, _)) => {
            core.starting = None;
            core.current = Some(name.clone());
            mpris::send(conn, &name, Action::Play).await;
        }
        _ if s.until <= now => {
            let app = s.app.clone();
            core.starting = None;
            if player.is_some() {
                // It runs and has nothing to play: the user chooses.
                log::info!("{} has nothing to play", app.id);
                emit(conn, None).await;
            } else {
                log::warn!("{} did not start in time", app.id);
                emit(conn, Some(&app)).await;
            }
        }
        _ => {}
    }
}

async fn emit(conn: &Connection, failed: Option<&MusicApp>) {
    let Ok(e) = SignalEmitter::new(conn, OBJECT_PATH) else { return };
    let r = match failed {
        Some(a) => MediaIface::start_failed(&e, &a.id, &a.name).await,
        None => MediaIface::show_media(&e).await,
    };
    if let Err(e) = r {
        log::debug!("media signal: {e}");
    }
}

async fn publish(conn: &Connection, core: &Core) {
    let new = Shown {
        player: core.shown().cloned().unwrap_or_default(),
        starting: core.starting.as_ref().map(|s| s.app.id.clone()).unwrap_or_default(),
        last: core.last.clone(),
    };
    let Ok(iref) = conn.object_server().interface::<_, MediaIface>(OBJECT_PATH).await else { return };
    let old = {
        let mut i = iref.get_mut().await;
        if i.shown == new {
            return;
        }
        std::mem::replace(&mut i.shown, new.clone())
    };
    let i = iref.get().await;
    let e = iref.signal_emitter();
    if old.last != new.last {
        let _ = i.last_changed(e).await;
    }
    if old.starting != new.starting {
        let _ = i.starting_changed(e).await;
    }
    if old.player != new.player {
        let _ = i.player_changed(e).await;
    }
}

async fn read_player(conn: &Connection, name: &str) -> Option<Player> {
    let (owner, props) = mpris::read(conn, name).await?;
    let mut p = Player { owner, ..Player::default() };
    apply(&mut p, &props);
    Some(p)
}

fn text(v: &Variant) -> String {
    match v {
        Variant::Variant(v) => text(v),
        Variant::Str(s) => s.to_string(),
        Variant::Array(a) => a.iter().map(text).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}

fn track(v: &Variant) -> Track {
    let mut t = Track::default();
    if let Variant::Dict(d) = v {
        for (k, v) in d.iter() {
            match text(k).as_str() {
                "xesam:title" => t.title = text(v),
                "xesam:artist" => t.artist = text(v),
                "xesam:album" => t.album = text(v),
                "mpris:artUrl" => t.art = text(v),
                _ => {}
            }
        }
    }
    t
}

fn apply(p: &mut Player, props: &HashMap<String, OwnedVariant>) {
    for (k, v) in props {
        match k.as_str() {
            "DesktopEntry" => p.app = text(v).trim_end_matches(".desktop").to_string(),
            "Identity" => p.identity = text(v),
            "CanPlay" => p.can_play = matches!(**v, Variant::Bool(true)),
            "PlaybackStatus" => {
                let playing = text(v) == "Playing";
                if playing && !p.playing {
                    p.since = Some(Instant::now());
                }
                p.playing = playing;
            }
            "Metadata" => p.track = track(v),
            _ => {}
        }
    }
}

fn load(dir: &Path) -> Last {
    std::fs::read_to_string(dir.join("media.toml")).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

/// Keeps what plays, with a copy of its cover: that of the player may be
/// gone by the next time.
fn save(dir: &Path, mut last: Last, art: &str) -> Last {
    if let Some(from) = local_file(art) {
        let copy = dir.join(format!("cover-{:016x}", crate::bus::fnv1a(art)));
        let usable = std::fs::metadata(&from).is_ok_and(|m| m.is_file() && m.len() <= MAX_COVER);
        if usable && std::fs::create_dir_all(dir).is_ok() && std::fs::copy(&from, &copy).is_ok() {
            for old in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if old.file_name().to_string_lossy().starts_with("cover-") && old.path() != copy {
                    let _ = std::fs::remove_file(old.path());
                }
            }
            last.art = copy.to_string_lossy().into_owned();
        }
    }
    let r = std::fs::create_dir_all(dir).and_then(|_| {
        let new = dir.join("media.toml.new");
        std::fs::write(&new, toml::to_string(&last).unwrap_or_default())?;
        std::fs::rename(new, dir.join("media.toml"))
    });
    if let Err(e) = r {
        log::warn!("keeping what played: {e}");
    }
    last
}

/// The path of a file URL.
fn local_file(url: &str) -> Option<PathBuf> {
    let path = url.strip_prefix("file://")?;
    let path = if path.starts_with('/') { path } else { path.strip_prefix("localhost")? };
    let mut out = Vec::with_capacity(path.len());
    let b = path.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// The music applications of the XDG data directories.
fn music_apps() -> Vec<MusicApp> {
    let mut dirs = vec![config::data_home()];
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(system.split(':').map(PathBuf::from));
    let mut apps = BTreeMap::new();
    for dir in dirs {
        for e in std::fs::read_dir(dir.join("applications")).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            let Some(id) = file.strip_suffix(".desktop") else { continue };
            // The first directory wins, also with an entry that is not for
            // the car.
            apps.entry(id.to_string()).or_insert_with(|| std::fs::read_to_string(e.path()).ok().and_then(|t| music_app(id, &t)));
        }
    }
    apps.into_values().flatten().collect()
}

fn music_app(id: &str, text: &str) -> Option<MusicApp> {
    if !text.contains("X-Linauto-Car=template") {
        return None;
    }
    let mut keys = HashMap::new();
    let mut ours = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            ours = line == "[Desktop Entry]";
        } else if let Some((k, v)) = line.split_once('=').filter(|_| ours) {
            keys.insert(k.trim(), v.trim());
        }
    }
    let get = |k| keys.get(k).copied().unwrap_or_default();
    let ok = get("X-Linauto-Car") == "template" && get("X-Linauto-Api").split('.').next() == Some("1") && get("X-Linauto-Categories").split(';').any(|c| c.trim() == "media");
    let bus_name = get("X-Linauto-BusName");
    (ok && zbus::names::WellKnownName::try_from(bus_name).is_ok()).then(|| MusicApp {
        id: id.to_string(),
        bus_name: bus_name.to_string(),
        name: if get("Name").is_empty() { id.to_string() } else { get("Name").to_string() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BROWSER: &str = "org.mpris.MediaPlayer2.browser";
    const MUSIC: &str = "org.mpris.MediaPlayer2.music";

    fn app(id: &str) -> MusicApp {
        MusicApp { id: id.into(), bus_name: id.into(), name: id.into() }
    }
    fn player(app: &str, since: Option<Instant>) -> Player {
        let track = Track { title: "t".into(), ..Track::default() };
        Player { app: app.into(), playing: since.is_some(), can_play: true, since, track, ..Player::default() }
    }
    fn core(now: Instant) -> Core {
        Core { apps: vec![app("a.music"), app("b.radio")], connected: Some(now - Duration::from_secs(60)), ..Core::default() }
    }

    #[test]
    fn nothing_ever_played() {
        let now = Instant::now();
        let mut c = core(now);
        assert_eq!(c.decide(Action::PlayPause, now), Do::Show);
        assert_eq!(c.decide(Action::Play, now), Do::Show);
        assert_eq!(c.decide(Action::Pause, now), Do::Nothing);
        assert_eq!(c.decide(Action::Next, now), Do::Nothing);
        c.standard = "b.radio".into();
        assert_eq!(c.decide(Action::Play, now), Do::Start(app("b.radio")));
        // The only one needs no choice.
        c.standard.clear();
        c.apps.pop();
        assert_eq!(c.decide(Action::Play, now), Do::Start(app("a.music")));
    }

    #[test]
    fn what_played_last_goes_on() {
        let now = Instant::now();
        let mut c = core(now);
        c.last.app = "a.music".into();
        c.standard = "b.radio".into();
        assert_eq!(c.decide(Action::PlayPause, now), Do::Start(app("a.music")));
        // A browser tab that is gone cannot be started: the chosen one.
        c.last.app = "browser".into();
        assert_eq!(c.decide(Action::PlayPause, now), Do::Start(app("b.radio")));
        // It runs and is paused.
        c.players.insert(MUSIC.into(), player("a.music", None));
        c.current = Some(MUSIC.into());
        assert_eq!(c.decide(Action::PlayPause, now), Do::Call(MUSIC.into(), Action::Play));
        assert_eq!(c.decide(Action::Pause, now), Do::Nothing);
        assert_eq!(c.decide(Action::Next, now), Do::Call(MUSIC.into(), Action::Next));
        // Not ready yet: played as soon as it can.
        c.players.get_mut(MUSIC).unwrap().can_play = false;
        assert_eq!(c.decide(Action::Play, now), Do::Start(app("a.music")));
    }

    #[test]
    fn the_playing_one_is_paused() {
        let now = Instant::now();
        let mut c = core(now);
        c.players.insert(MUSIC.into(), player("a.music", None));
        c.players.insert(BROWSER.into(), player("browser", Some(now)));
        c.current = Some(MUSIC.into());
        assert_eq!(c.decide(Action::PlayPause, now), Do::Call(BROWSER.into(), Action::Pause));
        assert_eq!(c.decide(Action::Play, now), Do::Nothing);
        c.players.insert(MUSIC.into(), player("a.music", Some(now - Duration::from_secs(5))));
        assert_eq!(c.decide(Action::PlayPause, now), Do::Call(MUSIC.into(), Action::Pause));
    }

    #[test]
    fn play_of_the_car_itself_starts_nothing() {
        let now = Instant::now();
        let mut c = core(now);
        c.connected = Some(now);
        c.last.app = "a.music".into();
        assert_eq!(c.decide(Action::Play, now), Do::Nothing);
        assert_eq!(c.decide(Action::PlayPause, now), Do::Start(app("a.music")));
        assert_eq!(c.decide(Action::Play, now + NO_START), Do::Start(app("a.music")));
    }

    #[test]
    fn second_press_cancels_the_start() {
        let now = Instant::now();
        let mut c = core(now);
        c.starting = Some(Starting { app: app("a.music"), until: now + START_LIMIT, loading: false });
        assert_eq!(c.decide(Action::PlayPause, now), Do::CancelStart);
        assert_eq!(c.decide(Action::Pause, now), Do::CancelStart);
        assert_eq!(c.decide(Action::Play, now), Do::Nothing);
    }

    #[test]
    fn short_sounds_do_not_replace_the_music() {
        let now = Instant::now();
        let mut c = core(now);
        c.players.insert(MUSIC.into(), player("a.music", Some(now - Duration::from_secs(1))));
        assert_eq!(c.adopt(now), None);
        assert_eq!(c.current.as_deref(), Some(MUSIC));
        assert!(c.remember());
        assert!(!c.remember());
        assert_eq!(c.last.app, "a.music");
        c.players.get_mut(MUSIC).unwrap().playing = false;
        c.players.insert(BROWSER.into(), player("browser", Some(now)));
        assert_eq!(c.adopt(now), Some(now + ADOPT_AFTER));
        assert_eq!(c.current.as_deref(), Some(MUSIC));
        assert_eq!(c.adopt(now + ADOPT_AFTER), None);
        assert_eq!(c.current.as_deref(), Some(BROWSER));
        c.players.remove(BROWSER);
        c.adopt(now);
        assert_eq!(c.current, None);
    }

    #[test]
    fn choosing_an_application() {
        let now = Instant::now();
        let mut c = core(now);
        c.last = Last { app: "a.music".into(), title: "t".into(), ..Last::default() };
        c.select("b.radio");
        assert_eq!((c.last.app.as_str(), c.last.title.as_str()), ("b.radio", ""));
        c.players.insert(MUSIC.into(), player("a.music", Some(now)));
        c.adopt(now);
        c.select("b.radio");
        assert_eq!(c.current.as_deref(), Some(MUSIC));
    }

    #[test]
    fn desktop_entries() {
        let entry = "[Desktop Entry]\nName=Music\nX-Linauto-Car=template\nX-Linauto-BusName=org.example.Music\nX-Linauto-Api=1\nX-Linauto-Categories=media;\n[Desktop Action x]\nName=Other\n";
        assert_eq!(music_app("m", entry), Some(MusicApp { id: "m".into(), bus_name: "org.example.Music".into(), name: "Music".into() }));
        assert_eq!(music_app("m", &entry.replace("media;", "messaging;")), None);
        assert_eq!(music_app("m", &entry.replace("Api=1", "Api=2")), None);
        assert_eq!(music_app("m", &entry.replace("org.example.Music", "no name")), None);
    }

    #[test]
    fn cover_files() {
        assert_eq!(local_file("file:///a%20b/%C3%BC.png"), Some(PathBuf::from("/a b/ü.png")));
        assert_eq!(local_file("https://example.org/a.png"), None);
        assert_eq!(local_file("file:///a%zz"), Some(PathBuf::from("/a%zz")));
        let dir = std::env::temp_dir().join(format!("linauto-media-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.png"), b"x").unwrap();
        let last = Last { app: "a".into(), title: "\"quoted\"".into(), ..Last::default() };
        let saved = save(&dir, last, &format!("file://{}/a.png", dir.display()));
        assert!(Path::new(&saved.art).is_file());
        assert_eq!(load(&dir), saved);
        let again = save(&dir, Last::default(), "");
        assert_eq!(load(&dir), again);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
