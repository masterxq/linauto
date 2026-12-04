//! Car media sink as the default output while a car is connected.
//!
//! The session manager (WirePlumber) follows the configured default in the
//! `default` metadata of PipeWire (`default.configured.audio.sink`), which
//! is also what desktop volume controls set. The previous value is kept in
//! memory and in a state file and goes back when the car leaves, unless the
//! user chose another output meanwhile. After a crash the file restores it
//! at the next connection.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use pipewire as pw;
use pw::types::ObjectType;

const KEY: &str = "default.configured.audio.sink";
const JSON: &str = "Spa:String:JSON";

/// Value of the metadata key: type and value, `None` if not set.
type Entry = Option<(Option<String>, String)>;

struct Inner {
    node: String,
    metadata: Option<pw::metadata::Metadata>,
    listener: Option<pw::metadata::MetadataListener>,
    /// What the metadata holds now, once known.
    current: Entry,
    /// Value before the car connected; `Some` once ours is set.
    previous: Option<Entry>,
    state_file: PathBuf,
}

pub struct DefaultSink {
    inner: Rc<RefCell<Inner>>,
    _registry_listener: pw::registry::Listener,
    _registry: pw::registry::RegistryRc,
}

fn names(value: &str, node: &str) -> bool {
    value.contains(&format!("\"{node}\""))
}

fn load(path: &PathBuf) -> Option<Entry> {
    let s = std::fs::read_to_string(path).ok()?;
    let mut lines = s.lines();
    let kind = lines.next()?;
    Some(match lines.next() {
        Some(v) if !v.is_empty() => Some(((!kind.is_empty()).then(|| kind.to_string()), v.to_string())),
        _ => None,
    })
}

fn save(path: &PathBuf, e: &Entry) {
    let text = match e {
        Some((t, v)) => format!("{}\n{v}\n", t.as_deref().unwrap_or("")),
        None => "\n\n".into(),
    };
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Err(err) = std::fs::write(path, text) {
        log::warn!("default output: writing {}: {err}", path.display());
    }
}

impl Inner {
    /// Makes our node the default; called once the current value is known.
    fn apply(&mut self) {
        let Some(m) = &self.metadata else {
            log::info!("default output: no default metadata, left as it is");
            return;
        };
        let previous = match &self.current {
            // Ours from a session that did not end cleanly: the file
            // knows what was there before.
            Some((_, v)) if names(v, &self.node) => load(&self.state_file).unwrap_or(None),
            other => {
                save(&self.state_file, other);
                other.clone()
            }
        };
        let value = format!("{{ \"name\": \"{}\" }}", self.node);
        m.set_property(0, KEY, Some(JSON), Some(&value));
        log::info!("default output: {} (was {})", self.node, previous.as_ref().map_or("not set", |p| p.1.as_str()));
        self.previous = Some(previous);
    }

    /// Puts the previous value back if ours is still set.
    fn restore(&mut self) -> bool {
        let (Some(m), Some(previous)) = (&self.metadata, self.previous.take()) else { return false };
        let _ = std::fs::remove_file(&self.state_file);
        match &self.current {
            Some((_, v)) if names(v, &self.node) => {}
            _ => {
                log::info!("default output was changed during the session, kept");
                return false;
            }
        }
        match &previous {
            Some((t, v)) => m.set_property(0, KEY, t.as_deref(), Some(v)),
            None => m.set_property(0, KEY, None, None),
        }
        log::info!("default output restored ({})", previous.as_ref().map_or("not set", |p| p.1.as_str()));
        true
    }
}

impl DefaultSink {
    /// Starts watching the metadata; the default is set after the first
    /// round trip with the server (see [`DefaultSink::on_done`]).
    pub fn new(core: &pw::core::CoreRc, node: &str, state_file: PathBuf) -> Result<Self, pw::Error> {
        let registry = core.get_registry_rc()?;
        let inner = Rc::new(RefCell::new(Inner {
            node: node.to_string(),
            metadata: None,
            listener: None,
            current: None,
            previous: None,
            state_file,
        }));
        let weak_registry = registry.downgrade();
        let weak = Rc::downgrade(&inner);
        let listener = registry
            .add_listener_local()
            .global(move |g| {
                if g.type_ != ObjectType::Metadata || g.props.and_then(|p| p.get("metadata.name")) != Some("default") {
                    return;
                }
                let (Some(registry), Some(inner)) = (weak_registry.upgrade(), weak.upgrade()) else { return };
                if inner.borrow().metadata.is_some() {
                    return;
                }
                let m: pw::metadata::Metadata = match registry.bind(g) {
                    Ok(m) => m,
                    Err(e) => {
                        log::warn!("default output: binding the metadata: {e}");
                        return;
                    }
                };
                let w = Rc::downgrade(&inner);
                let l = m
                    .add_listener_local()
                    .property(move |subject, key, kind, value| {
                        if let Some(i) = w.upgrade() {
                            let mut i = i.borrow_mut();
                            if subject == 0 && (key == Some(KEY) || key.is_none()) {
                                i.current = value.map(|v| (kind.map(String::from), v.to_string()));
                            }
                        }
                        0
                    })
                    .register();
                let mut i = inner.borrow_mut();
                i.metadata = Some(m);
                i.listener = Some(l);
            })
            .register();
        Ok(Self { inner, _registry_listener: listener, _registry: registry })
    }

    /// Call when the second round trip after [`DefaultSink::new`] is done:
    /// the first lists the globals (binds the metadata), the second
    /// delivers its properties.
    pub fn on_ready(&self) {
        self.inner.borrow_mut().apply();
    }

    /// Restores the previous default; true if a change was sent (wait for
    /// a round trip before disconnecting).
    pub fn restore(&self) -> bool {
        self.inner.borrow_mut().restore()
    }
}
