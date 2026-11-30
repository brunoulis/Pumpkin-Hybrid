//! NeoForge's event bus for the NeoForge mods the module compiled: each mod's bus, which its
//! `@Mod` constructor gets, and `NeoForge.EVENT_BUS`, the game's. A listener comes from
//! `addListener` (a lambda, whose target's last parameter names the event) or from `register`
//! of a class (its static `@SubscribeEvent` methods) or of an object (its instance ones). An
//! event runs its listeners by priority, `HIGHEST` first, and in registration order within one,
//! as NeoForge's bus does; the host posts the events at the points Pumpkin has for them.

use super::{MODULE, Object, add, argument, constant, reclaimable, together, warn};
use pumpkin_hybrid_compat::aot::{
    EVENT_PRIORITIES, NEOFORGE_RUNNER_DESCRIPTOR, Subscriber,
    general_runtime::{GeneralModule, retain, string},
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock, PoisonError},
};

pub(super) const COMMON_SETUP: &str = "net/neoforged/fml/event/lifecycle/FMLCommonSetupEvent";
pub(super) const LOAD_COMPLETE: &str = "net/neoforged/fml/event/lifecycle/FMLLoadCompleteEvent";
pub(super) const SERVER_ABOUT_TO_START: &str =
    "net/neoforged/neoforge/event/server/ServerAboutToStartEvent";
pub(super) const SERVER_STARTING: &str = "net/neoforged/neoforge/event/server/ServerStartingEvent";
pub(super) const SERVER_STARTED: &str = "net/neoforged/neoforge/event/server/ServerStartedEvent";
pub(super) const SERVER_STOPPING: &str = "net/neoforged/neoforge/event/server/ServerStoppingEvent";
pub(super) const SERVER_STOPPED: &str = "net/neoforged/neoforge/event/server/ServerStoppedEvent";
pub(super) const REGISTER_COMMANDS: &str = "net/neoforged/neoforge/event/RegisterCommandsEvent";

/// A NeoForge event the host posts: its class and what its getters answer.
#[derive(Clone)]
pub(super) enum Event {
    /// A mod lifecycle event, which has nothing the mods here read.
    Lifecycle(&'static str),
    /// A server lifecycle event: `getServer()`.
    Server(&'static str, Arc<pumpkin_core::server::Server>),
    /// `RegisterCommandsEvent`: `getDispatcher()`.
    RegisterCommands,
}

impl Event {
    fn class(&self) -> &'static str {
        match self {
            Self::Lifecycle(class) | Self::Server(class, _) => class,
            Self::RegisterCommands => REGISTER_COMMANDS,
        }
    }
}

/// What a listener runs: a lambda of the module, or a `@SubscribeEvent` method, on the object
/// it was registered with when not static.
#[derive(Clone, Copy)]
enum Target {
    Lambda(i64),
    Method { subscriber: usize, this: Option<i64> },
}

struct Listener {
    /// `None` for the game's bus, else the mod id of the mod's bus.
    bus: Option<usize>,
    event: String,
    priority: usize,
    target: Target,
}

/// Registered listeners, in registration order.
static LISTENERS: Mutex<Vec<Listener>> = Mutex::new(Vec::new());
/// The `@SubscribeEvent` methods of the installed JARs.
static SUBSCRIBERS: OnceLock<Vec<Subscriber>> = OnceLock::new();
/// The mod ids, whose index is a mod bus's.
static MODS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether NeoForge mods run here.
pub(super) fn installed() -> bool {
    SUBSCRIBERS.get().is_some()
}

/// Whether some listener waits for `event`.
pub(super) fn listens(event: &str) -> bool {
    LISTENERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|listener| listener.event == event)
}

/// The class of the event a listener method takes: its last parameter.
fn event_class(descriptor: &str) -> Option<String> {
    let parameters = descriptor.strip_prefix('(')?.split(')').next()?;
    let last = parameters.strip_suffix(';')?.rsplit(";L").next()?;
    Some(last.trim_start_matches('L').to_owned())
}

/// Constructs the `@Mod` classes of `jars`, in their order, with their mod buses, as FML does
/// before the server starts, then posts `FMLCommonSetupEvent` and `FMLLoadCompleteEvent` on
/// every mod bus.
pub(super) fn construct(module: &Arc<GeneralModule>, jars: &[PathBuf]) -> Result<(), String> {
    let mut subscribers = Vec::new();
    let mut mods = Vec::new();
    for jar in jars {
        subscribers.extend(
            pumpkin_hybrid_compat::aot::neoforge_subscribers(jar).map_err(|error| error.to_string())?,
        );
        mods.extend(
            pumpkin_hybrid_compat::aot::neoforge_mods(jar)
                .map_err(|error| format!("{}: {error}", jar.display()))?
                .into_iter()
                .map(|found| (jar.clone(), found)),
        );
    }
    SUBSCRIBERS.set(subscribers).map_err(|_| "NeoForge ya está instalado")?;
    let runner = pumpkin_hybrid_compat::aot::ENTRY_RUNNER;
    for (jar, found) in &mods {
        if !module.has(&found.class, runner, NEOFORGE_RUNNER_DESCRIPTOR) {
            return Err(format!("{}: @Mod {} sin compilar", jar.display(), found.class));
        }
        let bus = {
            let mut ids = MODS.lock().unwrap_or_else(PoisonError::into_inner);
            ids.push(found.id.clone());
            ids.len() - 1
        };
        // FML builds the mods before the server's levels; what they keep stays.
        let ran = module.in_permanent_arena(|| {
            let words = [
                add(Object::NeoBus(Some(bus))),
                add(Object::NeoContainer(found.id.clone())),
                add(Object::NeoDist),
            ];
            module.call(&found.class, runner, NEOFORGE_RUNNER_DESCRIPTOR, &words)
        });
        if !matches!(ran, Ok(Ok((0, _)))) {
            return Err(format!("{}: el constructor de @Mod {} falló", jar.display(), found.id));
        }
    }
    let buses = MODS.lock().unwrap_or_else(PoisonError::into_inner).len();
    for event in [COMMON_SETUP, LOAD_COMPLETE] {
        for bus in 0..buses {
            post(Some(bus), &Event::Lifecycle(event), false);
        }
    }
    Ok(())
}

/// Runs the listeners of `event` on `bus` (`None`, the game's), by priority and then in
/// registration order, each in an arena that stays if something it made escaped into the
/// mod's statics; `permanent` runs them all in the permanent arena, as command registration,
/// whose nodes the dispatcher keeps.
pub(super) fn post(bus: Option<usize>, event: &Event, permanent: bool) {
    let Some(module) = MODULE.get() else {
        return;
    };
    let mut listeners: Vec<(usize, Target)> = LISTENERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|listener| listener.bus == bus && listener.event == event.class())
        .map(|listener| (listener.priority, listener.target))
        .collect();
    // Stable: registration order stays within a priority.
    listeners.sort_by_key(|(priority, _)| *priority);
    let subscribers = SUBSCRIBERS.get().map_or(&[][..], Vec::as_slice);
    for (_, target) in listeners {
        let run = || {
            together(|| {
                let event_word = add(Object::NeoEvent(event.clone()));
                match target {
                    Target::Lambda(word) => module.run_lambda(word, &[event_word]),
                    Target::Method { subscriber, this } => {
                        let method = subscribers.get(subscriber)?;
                        let words: Vec<i64> = this.into_iter().chain([event_word]).collect();
                        Some(module.call(&method.class, &method.name, &method.descriptor, &words))
                    }
                }
            })
        };
        let ran = if permanent {
            module.in_permanent_arena(run)
        } else {
            reclaimable(module, run)
        };
        if !matches!(ran, Ok(Some(Ok((0, _))))) {
            warn(&format!("NeoForge {}: un oyente falló", event.class()));
        }
    }
}

fn listen(bus: Option<usize>, event: String, priority: usize, target: Target) {
    LISTENERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(Listener {
            bus,
            event,
            priority,
            target,
        });
}

/// `IEventBus.register(target)`: a class's static `@SubscribeEvent` methods, or an object's
/// instance ones (those of its class and superclasses).
fn register(module: &GeneralModule, bus: Option<usize>, target: i64) -> Option<()> {
    let (class, stands_for) = module.class_of(target)?;
    let (owner, this) = match stands_for {
        Some(named) => (named.to_owned(), None),
        None => (class.to_owned(), Some(target)),
    };
    let subscribers = SUBSCRIBERS.get()?;
    let mut any = false;
    for (index, subscriber) in subscribers.iter().enumerate() {
        if subscriber.class != owner || subscriber.is_static != this.is_none() {
            continue;
        }
        let event = event_class(&subscriber.descriptor)?;
        listen(bus, event, subscriber.priority, Target::Method { subscriber: index, this });
        any = true;
    }
    // NeoForge refuses a registration with no listener.
    any.then_some(())
}

/// The host slots of NeoForge's API.
pub(super) fn serve(
    module: &GeneralModule,
    (class, name, descriptor): (&str, &str, &str),
    this: Option<Object>,
    arguments: &[i64],
) -> Option<Option<i64>> {
    let answer = match (class, name) {
        ("NeoForge", "static.EVENT_BUS") => Some(constant(Object::NeoBus(None), |known| {
            matches!(known, Object::NeoBus(None))
        })),
        ("EventPriority", field) if field.starts_with("static.") => {
            let priority = EVENT_PRIORITIES.iter().position(|name| *name == &field[7..])?;
            Some(constant(Object::NeoPriority(priority), |known| {
                matches!(known, Object::NeoPriority(other) if *other == priority)
            }))
        }
        ("IEventBus", "addListener") => {
            let Some(Object::NeoBus(bus)) = this else {
                return None;
            };
            let (priority, lambda) = match (descriptor, arguments) {
                ("(Ljava/util/function/Consumer;)V", [lambda]) => (2, *lambda),
                (
                    "(Lnet/neoforged/bus/api/EventPriority;Ljava/util/function/Consumer;)V",
                    [priority, lambda],
                ) => match argument(*priority) {
                    Some(Object::NeoPriority(priority)) => (priority, *lambda),
                    _ => return None,
                },
                _ => return None,
            };
            let ((_, _, target), _) = module.lambda_call(lambda)?;
            // The listener lives as long as the bus: the lambda stays where it was made.
            retain();
            listen(bus, event_class(&target)?, priority, Target::Lambda(lambda));
            Some(0)
        }
        ("IEventBus", "register") => {
            let Some(Object::NeoBus(bus)) = this else {
                return None;
            };
            retain();
            register(module, bus, *arguments.first()?)?;
            Some(0)
        }
        ("ModContainer", "getModId") => match this? {
            Object::NeoContainer(id) => Some(string(&id)),
            _ => None,
        },
        (_, "getServer") => match this? {
            Object::NeoEvent(Event::Server(_, server)) => Some(add(Object::Server(server))),
            _ => None,
        },
        ("RegisterCommandsEvent", "getDispatcher") => match this? {
            Object::NeoEvent(Event::RegisterCommands) => Some(add(Object::Dispatcher)),
            _ => None,
        },
        (_, "instanceof") => match this? {
            Object::NeoEvent(event) => Some(i64::from(
                event.class().rsplit('/').next() == Some(class),
            )),
            Object::NeoBus(_) => Some(i64::from(class == "IEventBus")),
            _ => None,
        },
        _ => None,
    };
    answer.map(Some)
}
