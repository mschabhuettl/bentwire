mod addons;
mod app;
mod args;
mod audio;
mod config;
mod dbus;
mod discovery;
mod library;
mod model;
#[cfg(test)]
mod oracle;
mod present;
mod probe;
mod sheets;
mod speech;
mod tray;
mod wayland;

use app::{App, Backend, Clock};
use bentwire_core::Core;
use bentwire_core::api::{CoreInit, Event, LocaleEnv, OutputInfo, Rect, Scene, StateFile};
use calloop::signals::{Signal as UnixSignal, Signals};
use futures_util::StreamExt;
use present::Rendered;
use std::cell::RefCell;
use std::collections::HashMap;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long the tray item keeps trying to register when the first attempt failed.
const TRAY_RETRY_S: u64 = 60;
use zbus::fdo::{RequestNameFlags, RequestNameReply};

/// Headless backend (T-4): the app traces the requests; nothing is drawn on screen.
struct Headless;

impl Backend for Headless {
    fn present(&mut self, _r: &Rendered, _scene: &Scene) {}
    fn poll(&mut self) -> Vec<Event> {
        Vec::new()
    }
}

fn main() -> ExitCode {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info,zbus=error,tracing=error"),
    )
    .init();
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("bentwired: {e}");
            }
            eprint!("{}", args::USAGE);
            return ExitCode::from(if e.is_empty() { 0 } else { 1 });
        }
    };
    if args.probe {
        println!("{}", probe::run(&args.characters));
        return ExitCode::SUCCESS;
    }
    match run(args) {
        Ok(()) => {
            log::debug!("exit: done");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("bentwired: {e}");
            ExitCode::from(1)
        }
    }
}

/// Local hour for office97 daypart branches; `date` avoids a time-zone dependency.
fn local_hour() -> u8 {
    let mut cmd = std::process::Command::new("date");
    addons::unblock_signals(&mut cmd);
    cmd.arg("+%H")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(12)
}

fn run(args: args::Args) -> Result<(), String> {
    let mut event_loop: calloop::EventLoop<App> =
        calloop::EventLoop::try_new().map_err(|e| e.to_string())?;
    // An inherited SIGCHLD = SIG_IGN would reap the bridges behind try_wait (B-ADDON-5).
    // SAFETY: before any thread is spawned.
    unsafe {
        libc::signal(libc::SIGCHLD, libc::SIG_DFL);
    }
    // Block the signals before any thread is spawned (signalfd).
    let signals = Signals::new(&[
        UnixSignal::SIGTERM,
        UnixSignal::SIGINT,
        UnixSignal::SIGHUP,
        UnixSignal::SIGCHLD,
    ])
    .map_err(|e| e.to_string())?;
    event_loop
        .handle()
        .insert_source(signals, |ev, _, app: &mut App| match ev.signal() {
            UnixSignal::SIGHUP => app.reload(),
            UnixSignal::SIGCHLD => app.bridges.reap(),
            // B-RUN-1: save (the core's Quit emits PersistState) and exit 0.
            _ => {
                app.event(Event::Call {
                    token: u64::MAX,
                    sender: String::new(),
                    call: bentwire_core::api::Call::Quit,
                });
                app.quit = true;
            }
        })
        .map_err(|e| e.to_string())?;
    // B-TTS-6: espeak-ng sets LC_CTYPE when it initialises, so before any thread is spawned.
    let engine = (!args.headless && !args.no_audio).then(speech::load);

    let config = config::Config::load(&config::config_path()).unwrap_or_else(|e| {
        log::warn!("{e}; using defaults");
        config::Config::default()
    });
    let state_path = config::state_path();
    let state = config::State::load(&state_path);
    let roots = discovery::roots(&args.characters, &config.character_paths);
    let mut lib = library::Library::with_cache_file(roots, config::discovery_cache_file());
    lib.sheets = Some(sheets::SheetCache {
        dir: config::sheet_cache_dir(),
    });
    lib.sheets.as_ref().unwrap().sweep();
    let chosen = state.character.as_deref().filter(|_| state.chosen());
    lib.preload(chosen, config.character.as_deref());
    let lib: library::Shared = Rc::new(RefCell::new(lib));

    // zbus runs a connection's work only inside zbus::block_on on the thread that built it:
    // this thread builds it and reads it for as long as it lives; the event loop sends its
    // replies and signals through it with a block_on of its own.
    let (tx, rx) = calloop::channel::channel::<zbus::message::Message>();
    let (conn_tx, conn_rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("dbus".into())
        .spawn(move || {
            zbus::block_on(async move {
                let conn = match zbus::Connection::session().await {
                    Ok(c) => c,
                    Err(e) => return drop(conn_tx.send(Err(e))),
                };
                let mut incoming = zbus::MessageStream::from(&conn);
                let _ = conn_tx.send(Ok(conn));
                while let Some(m) = incoming.next().await {
                    if let Ok(m) = m
                        && m.header().message_type() == zbus::message::Type::MethodCall
                        && tx.send(m).is_err()
                    {
                        break;
                    }
                }
            })
        })
        .map_err(|e| e.to_string())?;
    let conn = conn_rx
        .recv()
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("session bus: {e}"))?;
    match zbus::block_on(
        conn.request_name_with_flags(dbus::BUS_NAME, RequestNameFlags::DO_NOT_QUEUE),
    ) {
        Ok(RequestNameReply::PrimaryOwner) | Ok(RequestNameReply::AlreadyOwner) => {}
        Ok(_) | Err(zbus::Error::NameTaken) => return Err("already running".into()),
        Err(e) => return Err(format!("requesting {}: {e}", dbus::BUS_NAME)),
    }
    event_loop
        .handle()
        .insert_source(rx, |ev, _, app: &mut App| match ev {
            calloop::channel::Event::Msg(m) => app.handle_dbus(m),
            // The session bus went away (logout, dbus-run-session ending): nobody can reach
            // the daemon any more, so it saves the state and exits like on SIGTERM.
            calloop::channel::Event::Closed => {
                log::info!("session bus closed; exiting");
                app.event(Event::Call {
                    token: u64::MAX,
                    sender: String::new(),
                    call: bentwire_core::api::Call::Quit,
                });
                app.quit = true;
            }
        })
        .map_err(|e| e.to_string())?;

    let mut wl = None;
    let outputs: Vec<OutputInfo> = if args.headless {
        args.outputs
            .iter()
            .enumerate()
            .map(|(i, o)| OutputInfo {
                id: i as u32,
                rect: Rect::new(o.x, o.y, o.w as i32, o.h as i32),
                scale: o.scale,
            })
            .collect()
    } else {
        let w = wayland::Wayland::connect()?;
        let fd = w.fd();
        // The Wayland socket only wakes the loop; the backend reads and dispatches in poll().
        let source = calloop::generic::Generic::new(
            unsafe { calloop::generic::FdWrapper::new(fd) },
            calloop::Interest::READ,
            calloop::Mode::Level,
        );
        event_loop
            .handle()
            .insert_source(source, |_, _, app: &mut App| {
                app.backend_events();
                Ok(calloop::PostAction::Continue)
            })
            .map_err(|e| e.to_string())?;
        let o = w.outputs();
        wl = Some(w);
        o
    };
    let draws: Box<dyn bentwire_core::api::Draws> = match (&args.draws, args.seed) {
        (Some(d), _) => {
            let text = std::fs::read_to_string(d).map_err(|e| format!("{}: {e}", d.display()))?;
            let v = text
                .split_whitespace()
                .map(|t| {
                    t.parse::<u32>()
                        .map_err(|_| format!("{}: bad draw {t:?}", d.display()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Box::new(bentwire_core::draws::ScriptedDraws::new(v))
        }
        (None, Some(seed)) => Box::new(bentwire_core::draws::SplitMix64::new(seed)),
        (None, None) => {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1);
            Box::new(bentwire_core::draws::SplitMix64::new(seed))
        }
    };
    let catalog = lib.borrow().catalog();
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let state_file = state.character.clone().map(|c| StateFile {
        character: c,
        left: state.left.unwrap_or(0),
        top: state.top.unwrap_or(0),
        visible: state.visible.unwrap_or(true),
        chosen: state.chosen(),
        scale: state.scale.unwrap_or(1),
        scale_chosen: state.scale_chosen.unwrap_or(false),
        speech: state.speech,
        smooth: state.smooth,
    });
    // B-CHAR-6: once, when only builtin characters are installed and one starts visible.
    let install_hint = !state.install_hint_shown
        && !catalog.is_empty()
        && catalog
            .iter()
            .all(|c| config::BUILTIN.contains(&c.id.as_str()))
        && state_file.as_ref().is_none_or(|s| s.visible);
    // B-CFG-2: a hand-copied builtin character of 0.3 and older is reported once.
    let placeholder = (!state.placeholder_hint_shown)
        .then(|| {
            lib.borrow()
                .entries
                .iter()
                .find(|e| e.id == config::PLACEHOLDER)
                .map(|e| e.path.clone())
        })
        .flatten();
    let headless = args.headless;
    // A-FONT-1: headless output must not depend on the machine's fonts.
    let fonts = || {
        if headless {
            bentwire_render::font::Fonts::bundled()
        } else {
            bentwire_render::font::Fonts::with_system()
        }
    };
    let core = Core::new(CoreInit {
        config: config.to_core(),
        locale: LocaleEnv {
            lc_all: env("LC_ALL"),
            lc_messages: env("LC_MESSAGES"),
            lang: env("LANG"),
        },
        state: state_file,
        catalog,
        loader: Box::new(library::Loader(lib.clone())),
        metrics: Box::new(fonts()),
        draws,
        outputs: outputs.clone(),
        local_hour: local_hour(),
    });
    let trace = match &args.trace {
        Some(p) => Some(std::fs::File::create(p).map_err(|e| format!("{}: {e}", p.display()))?),
        None => None,
    };
    if let Some(d) = &args.dump_frames {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let theme_dir = lib.borrow().theme.clone();
    let theme = app::load_theme(theme_dir.as_deref());
    let mut app = App {
        core,
        lib,
        conn: conn.clone(),
        clock: if headless {
            Clock::Fake(0)
        } else {
            Clock::Real(Instant::now())
        },
        test: headless || args.test_interface,
        test_full: headless,
        next_output_id: outputs.len() as u32,
        outputs,
        backend: match wl {
            Some(w) => Box::new(w),
            None => Box::new(Headless),
        },
        audio: if headless || args.no_audio {
            None
        } else {
            audio::Audio::open()
        },
        speech: if let Some(engine) = engine {
            let (tx, rx) = calloop::channel::channel();
            event_loop
                .handle()
                .insert_source(rx, |ev, _, app: &mut App| {
                    if let calloop::channel::Event::Msg(a) = ev {
                        app.speech_answer(a);
                    }
                })
                .map_err(|e| e.to_string())?;
            let audio = audio::Audio::open();
            let s = speech::Speech::spawn(engine, move |a| {
                let _ = tx.send(a);
            });
            audio.map(|a| (s, a))
        } else {
            None
        },
        speech_pending: None,
        silent: headless || args.no_audio,
        tray: None,
        fonts: fonts(),
        theme,
        theme_dir,
        trace,
        dump_frames: args.dump_frames.clone(),
        dump_seq: 0,
        roots_cli: args.characters.clone(),
        config_paths: config.character_paths.clone(),
        state_path: state_path.clone(),
        install_hint_shown: state.install_hint_shown || install_hint,
        placeholder_hint_shown: state.placeholder_hint_shown || placeholder.is_some(),
        next_token: 0,
        pending: HashMap::new(),
        last_scene: None,
        rendered: Rendered::default(),
        last_props: None,
        quit: false,
        menu_serial: 0,
        grab: None,
        deferred: Vec::new(),
        batch: false,
        bridges: addons::Bridges::default(),
    };
    let now = app.clock.now();
    let out = app.core.start(now);
    app.process(out);
    if let Some(p) = &placeholder {
        log::info!(
            "{}: bentwire-placeholder was the builtin character up to bentwire 0.3 and is \
             replaced by wire; this copy is not needed and can be removed",
            p.display()
        );
    }
    if install_hint {
        log::info!(
            "{}",
            bentwire_core::l10n::install_hint(bentwire_core::api::Lang::En)
        );
    }
    if install_hint || placeholder.is_some() {
        let st = config::State {
            install_hint_shown: app.install_hint_shown,
            placeholder_hint_shown: app.placeholder_hint_shown,
            ..state
        };
        if let Err(e) = st.save(&state_path) {
            log::warn!("writing {}: {e}", state_path.display());
        }
    }
    if install_hint {
        app.event(Event::InstallHint);
    }
    if !headless && !args.no_tray {
        let (tx, rx) = calloop::channel::channel();
        event_loop
            .handle()
            .insert_source(rx, |ev, _, app: &mut App| {
                if let calloop::channel::Event::Msg(t) = ev {
                    app.event(Event::Tray(t));
                }
            })
            .map_err(|e| e.to_string())?;
        match tray::Tray::spawn(tx.clone()) {
            Ok(t) => app.set_tray(t),
            Err(e) => {
                // At the start of a Plasma session kded6 owns the watcher's name before it
                // serves the object (UnknownObject): try again for a minute.
                log::warn!("no tray icon yet: {e}; trying again for {TRAY_RETRY_S} s");
                let until = Instant::now() + Duration::from_secs(TRAY_RETRY_S);
                event_loop
                    .handle()
                    .insert_source(
                        calloop::timer::Timer::from_duration(Duration::from_secs(2)),
                        move |_, _, app: &mut App| match tray::Tray::spawn(tx.clone()) {
                            Ok(t) => {
                                log::info!("tray icon registered");
                                app.set_tray(t);
                                calloop::timer::TimeoutAction::Drop
                            }
                            Err(e) => {
                                // Wall time: a call to an unresponsive watcher can take long.
                                if Instant::now() >= until {
                                    log::warn!("no tray icon: {e}");
                                    return calloop::timer::TimeoutAction::Drop;
                                }
                                log::debug!("no tray icon yet: {e}");
                                calloop::timer::TimeoutAction::ToDuration(Duration::from_secs(2))
                            }
                        },
                    )
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    if !headless {
        // B-O97-1 daypart: follow the local hour (the fake clock keeps the start hour).
        let mut hour = local_hour();
        event_loop
            .handle()
            .insert_source(
                calloop::timer::Timer::from_duration(std::time::Duration::from_secs(60)),
                move |_, _, app: &mut App| {
                    let h = local_hour();
                    if h != hour {
                        hour = h;
                        app.event(Event::LocalHour(h));
                    }
                    calloop::timer::TimeoutAction::ToDuration(std::time::Duration::from_secs(60))
                },
            )
            .map_err(|e| e.to_string())?;
    }

    // B-ADDON-5: the bridges start once the daemon owns its name and runs.
    app.bridges.reconcile(addons::enabled(
        &config::addons_dir(),
        &config::addons_file(),
    ));
    while !app.quit {
        app.backend.flush();
        let timeout = app.timeout();
        event_loop
            .dispatch(timeout, &mut app)
            .map_err(|e| e.to_string())?;
        app.backend_events();
        app.tick();
        app.bridges.restart_due();
    }
    log::debug!("exit: event loop left");
    // B-ADDON-5: nothing plays while the bridges stop (speech stopped with the core's Quit).
    app.audio = None;
    app.speech = None;
    log::debug!("exit: audio and speech closed");
    app.bridges.stop_all();
    log::debug!("exit: bridges stopped");
    let _ = zbus::block_on(conn.release_name(dbus::BUS_NAME));
    log::debug!("exit: bus name released");
    // #50: no temp file of an unfinished sheet cache write is left after a normal exit.
    sheets::SheetCache {
        dir: config::sheet_cache_dir(),
    }
    .sweep();
    log::debug!("exit: sheet cache swept");
    Ok(())
}
