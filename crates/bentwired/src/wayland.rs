//! Wayland backend (spec 3.11): one zwlr_layer_surface_v1 for the character (B-WL-2),
//! balloons as wl_subsurfaces (B-WL-8), the menu as an xdg_popup on the layer surface
//! (B-WL-9), wl_shm ARGB8888 premultiplied buffers with buffer scale or viewporter
//! (B-WL-6), input regions from the shape, drags through the implicit grab (B-WL-7).

use crate::app::Backend;
use crate::present::{Buf, Rendered};
use bentwire_core::api::{
    Event, Key, MenuInput, OutputInfo, PointerEvent as CoreEvent, PointerKind, Rect, Scene,
    Surface as CoreSurface,
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_registry,
    dispatch2::Dispatch2,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        relative_pointer::{RelativeMotionEvent, RelativePointerHandler, RelativePointerState},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        xdg::{
            XdgPositioner, XdgShell,
            popup::{Popup, PopupConfigure, PopupHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
    subcompositor::SubcompositorState,
};
use std::os::fd::{AsFd, AsRawFd, RawFd};
use wayland_client::{
    Connection, EventQueue, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_subsurface, wl_surface},
};
use smithay_client_toolkit::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
    Shape, WpCursorShapeDeviceV1,
};
use smithay_client_toolkit::seat::pointer::cursor_shape::CursorShapeManager;
use wayland_protocols::wp::relative_pointer::zv1::client::zwp_relative_pointer_v1::ZwpRelativePointerV1;
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::shell::client::xdg_positioner;
use wayland_protocols_plasma::output_order::v1::client::kde_output_order_v1::{
    self, KdeOutputOrderV1,
};

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;

pub struct Wayland {
    conn: Connection,
    queue: EventQueue<WlState>,
    state: WlState,
}

struct CharSurf {
    layer: LayerSurface,
    output: Option<u32>,
    configured: bool,
    /// Margins (left, top) last sent, and the global position they stand for.
    margin: (i32, i32),
    requested: (i32, i32),
    /// Global position the compositor has applied, B-WL-7: set when the wl_display.sync
    /// sent after the margin commit is done. Pointer events before that `done` were
    /// generated with the old position, events after it with the new one.
    applied: (i32, i32),
    /// Distinguishes this surface's sync callbacks from those of a destroyed one.
    generation: u64,
    size: (u32, u32),
    keyboard: bool,
    buffer: Option<smithay_client_toolkit::shm::slot::Buffer>,
    attached: Option<Buf>,
    viewport: Option<wp_viewport::WpViewport>,
}

struct SubSurf {
    sub: wl_subsurface::WlSubsurface,
    surface: wl_surface::WlSurface,
    office: bool,
    buffer: Option<smithay_client_toolkit::shm::slot::Buffer>,
    attached: Option<(i32, i32, Buf)>,
}

struct MenuSurf {
    popup: Popup,
    configured: bool,
    /// Global top-left requested by the core (the compositor may flip or slide it).
    pos: (i32, i32),
    buffer: Option<smithay_client_toolkit::shm::slot::Buffer>,
    attached: Option<Buf>,
    geometry: bentwire_render::menu::MenuGeometry,
    entries: Vec<bentwire_core::api::MenuEntry>,
}

struct WlState {
    registry: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    sub: SubcompositorState,
    layer_shell: LayerShell,
    xdg: XdgShell,
    shm: Shm,
    pool: SlotPool,
    viewporter: Option<wp_viewporter::WpViewporter>,
    qh: QueueHandle<WlState>,
    display: wayland_client::protocol::wl_display::WlDisplay,
    generation: u64,
    ch: Option<CharSurf>,
    /// Agent balloon (0) and Office balloon (1).
    balloons: [Option<SubSurf>; 2],
    /// The open submenu, a popup of `menu` (B-SCALE-1 Size). Declared before `menu`, so
    /// it is dropped first (nested popups go in reverse order).
    submenu: Option<MenuSurf>,
    menu: Option<MenuSurf>,
    /// The latest scene from the app; re-applied after configures.
    desired: Rendered,
    events: Vec<Event>,
    outputs_dirty: bool,
    seat: Option<wl_seat::WlSeat>,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    modifiers: u32,
    press_serial: u32,
    /// Which surface the pointer is on (for press/release routing).
    pointer_surface: Option<wl_surface::WlSurface>,
    /// Surface of the press holding the implicit grab, and its button.
    grab: Option<(wl_surface::WlSurface, u32)>,
    relative: RelativePointerState,
    rel_pointer: Option<ZwpRelativePointerV1>,
    /// A second wl_pointer that only marks frame boundaries (SCTK hides frames without
    /// wl_pointer events), and whether the current frame has a wl_pointer.motion.
    frame_watch: Option<wl_pointer::WlPointer>,
    frame_motion: bool,
    /// B-WL-10: wp_cursor_shape_manager_v1, the shape device of `pointer` and how often a
    /// shape was set (Test1 snapshot).
    cursor_shape: Option<CursorShapeManager>,
    shape_device: Option<WpCursorShapeDeviceV1>,
    shapes_set: u32,
    /// Global pointer position during a grab (B-WL-7, A-DESK-5).
    grab_pos: Option<GrabPos>,
    /// A grab learned the press-time origin from motions niri sends while the cursor stands
    /// still (`GrabPos::kept`): a grab without relative-pointer deltas (an absolute
    /// pointer) cannot learn it, and the compositor does not change. Set at the start for
    /// niri.
    grab_origin: bool,
    /// A grab saw a motion repeat the last position on the surface (`GrabPos::repeats`).
    grab_repeats: bool,
    /// Grabs so far, and frames without motion whose deltas were kept (`drag_mode`).
    grab_count: u32,
    grab_kept: u32,
    /// B-CFG-3: output names from kde_output_order_v1, primary first (and the list being
    /// received), and the output the compositor chose for an unbound layer surface.
    order: Vec<String>,
    order_pending: Vec<String>,
    chosen: Option<u32>,
    probe: Option<Probe>,
    /// When the compositor last closed a character surface it never configured (river 0.5
    /// without a layer-shell window manager does that at once); B-WL-2 waits before the
    /// next try instead of recreating it in a loop.
    refused: Option<std::time::Instant>,
    refused_logged: bool,
}

/// A 1x1 transparent layer surface without an output, mapped once at start to learn which
/// output the compositor puts a new surface on (B-CFG-3).
struct Probe {
    layer: LayerSurface,
    configured: bool,
    buffer: Option<smithay_client_toolkit::shm::slot::Buffer>,
}

/// kde_output_order_v1 events.
struct OrderData;

impl Dispatch2<KdeOutputOrderV1, WlState> for OrderData {
    fn event(
        &self,
        state: &mut WlState,
        _: &KdeOutputOrderV1,
        event: kde_output_order_v1::Event,
        _: &Connection,
        _: &QueueHandle<WlState>,
    ) {
        match event {
            kde_output_order_v1::Event::Output { output_name } => {
                state.order_pending.push(output_name)
            }
            kde_output_order_v1::Event::Done => {
                state.order = std::mem::take(&mut state.order_pending);
                state.outputs_dirty = true;
            }
            _ => {}
        }
    }
}

/// A wl_display.sync after a margin commit (B-WL-7).
struct SyncData {
    generation: u64,
    pos: (i32, i32),
}

impl Dispatch2<wayland_client::protocol::wl_callback::WlCallback, WlState> for SyncData {
    fn event(
        &self,
        state: &mut WlState,
        _: &wayland_client::protocol::wl_callback::WlCallback,
        _: wayland_client::protocol::wl_callback::Event,
        _: &Connection,
        _: &QueueHandle<WlState>,
    ) {
        if let Some(c) = &mut state.ch
            && c.generation == self.generation
        {
            c.applied = self.pos;
        }
    }
}

/// The frame-watching wl_pointer (B-WL-7): it sees the same events as SCTK's pointer, in
/// the same order, and only notes whether a frame carried a motion.
struct FrameWatch;

impl Dispatch2<wl_pointer::WlPointer, WlState> for FrameWatch {
    fn event(
        &self,
        state: &mut WlState,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &Connection,
        _: &QueueHandle<WlState>,
    ) {
        match event {
            wl_pointer::Event::Motion { .. } => state.frame_motion = true,
            wl_pointer::Event::Frame if !std::mem::take(&mut state.frame_motion) => {
                let grab = state.grab.as_ref();
                let applied = grab.and_then(|g| state.surface_info(&g.0)).map(|i| i.1);
                if let (Some(g), Some(a)) = (&mut state.grab_pos, applied) {
                    let deltas = g.pending.is_some();
                    g.held_frame(a);
                    state.grab_kept += u32::from(deltas && g.held.is_some());
                    log::debug!(
                        "grab frame without motion applied={a:?} held={:?} repeats={}",
                        g.held,
                        g.repeats
                    );
                }
            }
            _ => {}
        }
    }
}

/// Viewport objects have no events.
struct ViewportData;

impl<D> Dispatch2<wp_viewporter::WpViewporter, D> for ViewportData {
    fn event(
        &self,
        _: &mut D,
        _: &wp_viewporter::WpViewporter,
        _: wp_viewporter::Event,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

impl<D> Dispatch2<wp_viewport::WpViewport, D> for ViewportData {
    fn event(
        &self,
        _: &mut D,
        _: &wp_viewport::WpViewport,
        _: wp_viewport::Event,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

impl Wayland {
    pub fn connect() -> Result<Wayland, String> {
        let conn = Connection::connect_to_env().map_err(|e| format!("Wayland: {e}"))?;
        let (globals, queue) =
            registry_queue_init::<WlState>(&conn).map_err(|e| format!("Wayland registry: {e}"))?;
        let qh = queue.handle();
        // B-WL-2: zwlr_layer_shell_v1 version 4 or later is required.
        let ls_version = globals.contents().with_list(|l| {
            l.iter()
                .find(|g| g.interface == "zwlr_layer_shell_v1")
                .map(|g| g.version)
        });
        match ls_version {
            None => return Err("the compositor has no wlr-layer-shell (zwlr_layer_shell_v1); bentwired needs KDE Plasma, sway, Hyprland or another layer-shell compositor".into()),
            Some(v) if v < 4 => return Err(format!("the compositor's zwlr_layer_shell_v1 is version {v}; bentwired needs version 4 or later")),
            _ => {}
        }
        let compositor =
            CompositorState::bind(&globals, &qh).map_err(|e| format!("wl_compositor: {e}"))?;
        let sub = SubcompositorState::bind(compositor.wl_compositor().clone(), &globals, &qh)
            .map_err(|e| format!("wl_subcompositor: {e}"))?;
        let layer_shell =
            LayerShell::bind(&globals, &qh).map_err(|e| format!("layer shell: {e}"))?;
        let xdg = XdgShell::bind(&globals, &qh).map_err(|e| format!("xdg_wm_base: {e}"))?;
        let shm = Shm::bind(&globals, &qh).map_err(|e| format!("wl_shm: {e}"))?;
        let viewporter = globals.bind(&qh, 1..=1, ViewportData).ok();
        let pool = SlotPool::new(256 * 256 * 4, &shm).map_err(|e| format!("shm pool: {e}"))?;
        let mut state = WlState {
            registry: RegistryState::new(&globals),
            seat_state: SeatState::new(&globals, &qh),
            output_state: OutputState::new(&globals, &qh),
            compositor,
            sub,
            layer_shell,
            xdg,
            shm,
            pool,
            viewporter,
            qh: qh.clone(),
            display: conn.display(),
            generation: 0,
            ch: None,
            balloons: [None, None],
            menu: None,
            submenu: None,
            desired: Rendered::default(),
            events: Vec::new(),
            outputs_dirty: true,
            seat: None,
            pointer: None,
            keyboard: None,
            modifiers: 0,
            press_serial: 0,
            pointer_surface: None,
            grab: None,
            relative: RelativePointerState::bind(&globals, &qh),
            rel_pointer: None,
            frame_watch: None,
            frame_motion: false,
            cursor_shape: CursorShapeManager::bind(&globals, &qh).ok(),
            shape_device: None,
            shapes_set: 0,
            grab_pos: None,
            // niri maps grab motion with the press-time origin; a first grab without deltas
            // (an absolute pointer, a tablet) cannot learn that, so it is known by name.
            grab_origin: peer_pid(conn.as_fd().as_raw_fd())
                .and_then(|p| std::fs::read_to_string(format!("/proc/{p}/comm")).ok())
                .is_some_and(|c| c.trim() == "niri"),
            grab_repeats: false,
            grab_count: 0,
            grab_kept: 0,
            order: Vec::new(),
            order_pending: Vec::new(),
            chosen: None,
            probe: None,
            refused: None,
            refused_logged: false,
        };
        let order: Option<KdeOutputOrderV1> = globals.bind(&qh, 1..=1, OrderData).ok();
        let mut queue = queue;
        // Two roundtrips: globals, then output and seat details (and the output order).
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        if order.is_none() || state.order.is_empty() {
            state.probe_output(&mut queue)?;
        }
        Ok(Wayland { conn, queue, state })
    }

    pub fn fd(&self) -> RawFd {
        self.conn.as_fd().as_raw_fd()
    }

    pub fn outputs(&self) -> Vec<OutputInfo> {
        self.state.outputs()
    }

    /// B-DOC-1: what the compositor offers, for `bentwired --probe`. The globals come from a
    /// plain registry listing, so they are reported also when `connect` fails; outputs only
    /// when it succeeds. Output make, model and description are left out (they can carry a
    /// serial number).
    pub fn probe() -> serde_json::Value {
        use serde_json::json;
        let conn = match Connection::connect_to_env() {
            Ok(c) => c,
            Err(e) => return json!({"error": format!("Wayland: {e}")}),
        };
        let peer = peer_pid(conn.as_fd().as_raw_fd());
        let globals = match registry_queue_init::<WlState>(&conn) {
            Ok((g, _)) => g.contents().with_list(|l| {
                let mut v: Vec<(String, u32)> =
                    l.iter().map(|g| (g.interface.clone(), g.version)).collect();
                v.sort();
                v.dedup_by(|a, b| {
                    a.0 == b.0 && {
                        b.1 = b.1.max(a.1);
                        true
                    }
                });
                v
            }),
            Err(e) => return json!({"error": format!("Wayland registry: {e}")}),
        };
        let mut out = json!({
            "compositor_pid": peer,
            "globals": globals.iter().map(|(i, v)| json!({"interface": i, "version": v})).collect::<Vec<_>>(),
        });
        match Wayland::connect() {
            Ok(w) => out["outputs"] = w.state.output_details(),
            Err(e) => out["connect_error"] = json!(e),
        }
        out
    }
}

/// The process id at the other end of a Unix socket (SO_PEERCRED).
fn peer_pid(fd: RawFd) -> Option<i32> {
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: getsockopt writes at most `len` bytes into `cred`.
    let r = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast(),
            &mut len,
        )
    };
    (r == 0 && cred.pid > 0).then_some(cred.pid)
}

impl Backend for Wayland {
    fn present(&mut self, r: &Rendered, _scene: &Scene) {
        self.state.desired = r.clone();
        self.state.apply();
        let _ = self.conn.flush();
    }

    fn poll(&mut self) -> Vec<Event> {
        // B-WL-2: the retry after a refused surface is due (cleared first, so a hidden
        // character does not keep the deadline in the past).
        if self.state.ch.is_none()
            && self
                .state
                .refused
                .is_some_and(|t| t.elapsed() >= REFUSED_RETRY)
        {
            self.state.refused = None;
            self.state.apply();
        }
        let _ = self.queue.dispatch_pending(&mut self.state);
        if let Some(guard) = self.queue.prepare_read() {
            let _ = guard.read();
        }
        if let Err(e) = self.queue.dispatch_pending(&mut self.state) {
            log::error!("Wayland connection lost: {e}");
            std::process::exit(1);
        }
        if self.state.outputs_dirty {
            self.state.outputs_dirty = false;
            self.state.events.push(Event::Outputs(self.state.outputs()));
        }
        let _ = self.conn.flush();
        std::mem::take(&mut self.state.events)
    }

    fn flush(&mut self) {
        let _ = self.conn.flush();
    }

    fn deadline(&self) -> Option<std::time::Instant> {
        self.state
            .refused
            .filter(|_| self.state.ch.is_none())
            .map(|t| t + REFUSED_RETRY)
    }

    fn drag_mode(&self) -> String {
        let s = &self.state;
        drag_mode(s.grab_count, s.grab_repeats, s.grab_kept)
    }

    fn snapshot(&self) -> serde_json::Value {
        use serde_json::json;
        let s = &self.state;
        json!({
            "character": s.ch.as_ref().map(|c| json!({
                "output": c.output,
                "configured": c.configured,
                "margins_requested": {"left": c.margin.0, "top": c.margin.1},
                "position_applied": [c.applied.0, c.applied.1],
                "size": [c.size.0, c.size.1],
                "keyboard_interactivity": if c.keyboard { "on_demand" } else { "none" },
                "buffer_attached": c.attached.is_some(),
                "buffer_scale": c.attached.as_ref().map(|b| b.scale),
                "viewport": c.viewport.is_some(),
            })),
            "balloons": s.balloons.iter().flatten().map(|b| json!({
                "office": b.office,
                "position": b.attached.as_ref().map(|a| [a.0, a.1]),
                "buffer_attached": b.attached.is_some(),
            })).collect::<Vec<_>>(),
            "menu": s.menu.as_ref().map(|m| json!({
                "configured": m.configured,
                "buffer_attached": m.attached.is_some(),
            })),
            "submenu": s.submenu.as_ref().map(|m| json!({
                "configured": m.configured,
                "buffer_attached": m.attached.is_some(),
            })),
            "cursor_shape": {"device": s.shape_device.is_some(), "set": s.shapes_set},
            "outputs": s.outputs().iter().map(|o| json!({"id": o.id, "x": o.rect.x, "y": o.rect.y, "w": o.rect.w, "h": o.rect.h, "scale": o.scale})).collect::<Vec<_>>(),
        })
    }
}

/// The mode size in the output's orientation: a 90 or 270 degree transform swaps axes.
fn oriented((w, h): (i32, i32), t: wl_output::Transform) -> (i32, i32) {
    use wl_output::Transform as T;
    match t {
        T::_90 | T::_270 | T::Flipped90 | T::Flipped270 => (h, w),
        _ => (w, h),
    }
}

/// B-WL-6: the output scale, fractional from the (oriented) mode width over the
/// xdg-output logical width, else the integer wl_output scale.
fn output_scale(mode: Option<(i32, i32)>, logical: Option<(i32, i32)>, integer: i32) -> f64 {
    match (mode, logical) {
        (Some((mw, _)), Some((lw, _))) if lw > 0 => {
            let s = mw as f64 / lw as f64;
            if (s - s.round()).abs() < 0.01 {
                s.round()
            } else {
                s
            }
        }
        _ => integer as f64,
    }
}

/// B-CFG-3, B-WL-4: move the preferred output to the front of `v` (layout order otherwise):
/// the first output of kde_output_order_v1 (the primary) that is present, else the output
/// the compositor chose for an unbound surface, else none (the leftmost stays first).
/// `names` maps output ids to wl_output names.
fn preferred_first(
    v: &mut Vec<OutputInfo>,
    names: &[(u32, Option<String>)],
    order: &[String],
    chosen: Option<u32>,
) {
    let primary = order.iter().find_map(|n| {
        names
            .iter()
            .find(|(id, name)| name.as_ref() == Some(n) && v.iter().any(|o| o.id == *id))
            .map(|(id, _)| *id)
    });
    if let Some(i) = primary
        .or(chosen)
        .and_then(|id| v.iter().position(|o| o.id == id))
    {
        let o = v.remove(i);
        v.insert(0, o);
    }
}

fn button_code(b: u32) -> u32 {
    match b {
        BTN_LEFT => 1,
        BTN_RIGHT => 2,
        BTN_MIDDLE => 4,
        _ => 0,
    }
}

impl WlState {
    fn outputs(&self) -> Vec<OutputInfo> {
        let mut v: Vec<OutputInfo> = self
            .output_state
            .outputs()
            .filter_map(|o| self.output_state.info(&o))
            .filter_map(|i| {
                let (x, y) = i.logical_position.unwrap_or(i.location);
                let mode = i
                    .modes
                    .iter()
                    .find(|m| m.current)
                    .map(|m| oriented(m.dimensions, i.transform));
                let (w, h) = i.logical_size.or(mode).unwrap_or((0, 0));
                if w <= 0 || h <= 0 {
                    return None;
                }
                let scale = output_scale(mode, i.logical_size, i.scale_factor);
                Some(OutputInfo {
                    id: i.id,
                    rect: Rect::new(x, y, w, h),
                    scale,
                })
            })
            .collect();
        v.sort_by_key(|o| (o.rect.x, o.rect.y, o.id));
        let names: Vec<(u32, Option<String>)> = self
            .output_state
            .outputs()
            .filter_map(|o| self.output_state.info(&o))
            .map(|i| (i.id, i.name))
            .collect();
        preferred_first(&mut v, &names, &self.order, self.chosen);
        v
    }

    /// B-DOC-1: the outputs as `outputs()` orders and scales them (the first is where a
    /// new character appears), with name, mode, integer scale and transform.
    fn output_details(&self) -> serde_json::Value {
        let infos: Vec<_> = self
            .output_state
            .outputs()
            .filter_map(|o| self.output_state.info(&o))
            .collect();
        self.outputs()
            .iter()
            .filter_map(|o| {
                let i = infos.iter().find(|i| i.id == o.id)?;
                let mode = i.modes.iter().find(|m| m.current).map(|m| m.dimensions);
                Some(serde_json::json!({
                    "name": i.name,
                    "x": o.rect.x, "y": o.rect.y, "w": o.rect.w, "h": o.rect.h,
                    "mode": mode.map(|(w, h)| [w, h]),
                    "refresh_mhz": i.modes.iter().find(|m| m.current).map(|m| m.refresh_rate),
                    "integer_scale": i.scale_factor,
                    "scale": o.scale,
                    "transform": format!("{:?}", i.transform),
                }))
            })
            .collect()
    }

    /// B-CFG-3 step 2: map a transparent 1x1 layer surface without an output and note the
    /// output it enters, i.e. the one the compositor picks for new surfaces (the focused
    /// one or the one under the pointer).
    fn probe_output(&mut self, queue: &mut EventQueue<WlState>) -> Result<(), String> {
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            surface,
            Layer::Top,
            Some("bentwire"),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_size(1, 1);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        set_input(&self.compositor, layer.wl_surface(), &[]);
        layer.commit();
        self.probe = Some(Probe {
            layer,
            configured: false,
            buffer: None,
        });
        for _ in 0..4 {
            queue.roundtrip(self).map_err(|e| e.to_string())?;
            let Some(p) = &mut self.probe else { break };
            if self.chosen.is_some() {
                break;
            }
            if p.configured && p.buffer.is_none() {
                let px = Buf {
                    w: 1,
                    h: 1,
                    scale: 1,
                    argb: vec![0; 4],
                    input: Vec::new(),
                };
                p.buffer = attach(&mut self.pool, p.layer.wl_surface(), &px);
                p.layer.commit();
            }
        }
        log::debug!("compositor-chosen output: {:?}", self.chosen);
        self.probe = None;
        Ok(())
    }

    fn wl_output(&self, id: Option<u32>) -> Option<wl_output::WlOutput> {
        let id = id?;
        self.output_state
            .outputs()
            .find(|o| self.output_state.info(o).is_some_and(|i| i.id == id))
    }

    /// The submenu first: nested popups are destroyed in reverse order (xdg_popup).
    fn destroy_menu(&mut self) {
        self.submenu = None;
        self.menu = None;
    }

    fn destroy_balloon(&mut self, i: usize) {
        if let Some(b) = self.balloons[i].take() {
            b.sub.destroy();
            b.surface.destroy();
        }
    }

    fn destroy_character(&mut self) {
        self.destroy_menu();
        self.destroy_balloon(1);
        self.destroy_balloon(0);
        if let Some(c) = self.ch.take() {
            if let Some(v) = c.viewport {
                v.destroy();
            }
            drop(c.layer);
        }
    }

    /// Make the compositor state match `desired`.
    fn apply(&mut self) {
        let Some(want) = self.desired.character.clone() else {
            self.destroy_character();
            return;
        };
        // B-WL-4: a new output means a new surface (never during a drag; the core keeps
        // `output` fixed while dragging).
        if self.ch.as_ref().is_some_and(|c| c.output != want.output) {
            self.destroy_character();
        }
        if self.ch.is_none() {
            if self.refused.is_some_and(|t| t.elapsed() < REFUSED_RETRY) {
                return;
            }
            let surface = self.compositor.create_surface(&self.qh);
            let out = self.wl_output(want.output);
            let layer = self.layer_shell.create_layer_surface(
                &self.qh,
                surface,
                Layer::Top,
                Some("bentwire"),
                out.as_ref(),
            );
            layer.set_anchor(Anchor::TOP | Anchor::LEFT);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            let viewport = None;
            self.ch = Some(CharSurf {
                layer,
                output: want.output,
                configured: false,
                margin: (i32::MIN, i32::MIN),
                requested: (want.x, want.y),
                applied: (want.x, want.y),
                generation: {
                    self.generation += 1;
                    self.generation
                },
                size: (0, 0),
                keyboard: false,
                buffer: None,
                attached: None,
                viewport,
            });
        }
        let origin = want.origin;
        let kb = self.desired.keyboard;
        let qh = self.qh.clone();
        let viewporter = self.viewporter.clone();
        let c = self.ch.as_mut().expect("created above");
        let mut dirty = false;
        let mut sync = None;
        // B-WL-2: margins = top-left minus the output origin (not clamped, B-WL-4). Each
        // change is followed by a sync, so pointer positions are mapped with the position
        // the compositor has applied (B-WL-7).
        let margin = (want.x - origin.0, want.y - origin.1);
        if c.margin != margin {
            c.layer.set_margin(margin.1, 0, 0, margin.0);
            c.margin = margin;
            c.requested = (want.x, want.y);
            if c.configured {
                sync = Some(SyncData {
                    generation: c.generation,
                    pos: (want.x, want.y),
                });
            }
            dirty = true;
        }
        if c.size != (want.buf.w, want.buf.h) {
            c.layer.set_size(want.buf.w, want.buf.h);
            c.size = (want.buf.w, want.buf.h);
            dirty = true;
        }
        if c.keyboard != kb {
            // B-WL-8: on_demand only while an ask balloon is open.
            c.layer.set_keyboard_interactivity(if kb {
                KeyboardInteractivity::OnDemand
            } else {
                KeyboardInteractivity::None
            });
            c.keyboard = kb;
            dirty = true;
        }
        if !c.configured {
            // Initial commit without a buffer; the configure handler re-runs apply().
            c.layer.commit();
            return;
        }
        let wl = c.layer.wl_surface().clone();
        let fractional = want.viewport && viewporter.is_some();
        let c = self.ch.as_mut().expect("present");
        if c.attached.as_ref() != Some(&want.buf) || c.viewport.is_some() != fractional {
            match attach(&mut self.pool, &wl, &want.buf) {
                Some(b) => {
                    set_input(&self.compositor, &wl, &want.buf.input);
                    if let (true, Some(vp)) = (fractional, &viewporter) {
                        let v = c
                            .viewport
                            .get_or_insert_with(|| vp.get_viewport(&wl, &qh, ViewportData));
                        wl.set_buffer_scale(1);
                        v.set_destination(want.buf.w as i32, want.buf.h as i32);
                    } else {
                        if let Some(v) = c.viewport.take() {
                            v.destroy();
                        }
                        wl.set_buffer_scale(want.buf.scale as i32);
                    }
                    c.buffer = Some(b);
                    c.attached = Some(want.buf.clone());
                    dirty = true;
                }
                None => log::warn!("could not allocate a character buffer"),
            }
        }
        self.apply_balloon(0, &wl, (want.x, want.y), &mut dirty);
        self.apply_balloon(1, &wl, (want.x, want.y), &mut dirty);
        self.apply_menu(&wl, (want.x, want.y));
        if dirty {
            let c = self.ch.as_mut().expect("present");
            c.layer.commit();
            if let Some(d) = sync {
                self.display.sync(&qh, d);
            }
        }
    }

    fn apply_balloon(
        &mut self,
        i: usize,
        parent: &wl_surface::WlSurface,
        at: (i32, i32),
        dirty: &mut bool,
    ) {
        let Some(want) = self.desired.balloons[i].clone() else {
            if self.balloons[i].is_some() {
                self.destroy_balloon(i);
                *dirty = true;
            }
            return;
        };
        if self.balloons[i].is_none() {
            let (sub, surface) = self.sub.create_subsurface(parent.clone(), &self.qh);
            match &self.balloons[0] {
                Some(agent) if i == 1 => sub.place_above(&agent.surface),
                _ => sub.place_above(parent),
            }
            self.balloons[i] = Some(SubSurf {
                sub,
                surface,
                office: want.office,
                buffer: None,
                attached: None,
            });
        }
        let b = self.balloons[i].as_mut().expect("created above");
        let rel = (want.x - at.0, want.y - at.1);
        if b.attached.as_ref().map(|a| (a.0, a.1, &a.2)) == Some((rel.0, rel.1, &want.buf)) {
            return;
        }
        // B-WL-8: positioned relative to the character; applied on the parent's commit.
        b.sub.set_position(rel.0, rel.1);
        if b.attached.as_ref().map(|a| &a.2) != Some(&want.buf) {
            match attach(&mut self.pool, &b.surface, &want.buf) {
                Some(buf) => {
                    set_input(&self.compositor, &b.surface, &want.buf.input);
                    b.surface.set_buffer_scale(want.buf.scale as i32);
                    b.buffer = Some(buf);
                }
                None => log::warn!("could not allocate a balloon buffer"),
            }
        }
        b.surface.commit();
        b.attached = Some((rel.0, rel.1, want.buf.clone()));
        *dirty = true;
    }

    fn apply_menu(&mut self, _parent: &wl_surface::WlSurface, at: (i32, i32)) {
        let Some(want) = self.desired.menu.clone() else {
            self.destroy_menu();
            return;
        };
        if self.menu.is_none() {
            let Ok(pos) = XdgPositioner::new(&self.xdg) else {
                return;
            };
            pos.set_size(want.buf.w as i32, want.buf.h as i32);
            // B-WL-9: at the pointer, flipped and slid to stay on the output.
            pos.set_anchor_rect(want.x - at.0, want.y - at.1, 1, 1);
            pos.set_anchor(xdg_positioner::Anchor::TopLeft);
            pos.set_gravity(xdg_positioner::Gravity::BottomRight);
            pos.set_constraint_adjustment(
                xdg_positioner::ConstraintAdjustment::FlipX
                    | xdg_positioner::ConstraintAdjustment::FlipY
                    | xdg_positioner::ConstraintAdjustment::SlideX
                    | xdg_positioner::ConstraintAdjustment::SlideY,
            );
            let surface = self.compositor.create_surface(&self.qh);
            let Ok(popup) = Popup::from_surface(None, &pos, &self.qh, surface, &self.xdg) else {
                log::warn!("menu: popup creation failed");
                return;
            };
            if let Some(c) = &self.ch {
                c.layer.get_popup(popup.xdg_popup());
            }
            // Grabbed with the serial of the opening press. A menu opened by a synthetic
            // Test1 click has no serial and is shown without a grab.
            if let (Some(seat), true) = (&self.seat, self.press_serial != 0) {
                popup.xdg_popup().grab(seat, self.press_serial);
            }
            popup.wl_surface().commit();
            self.menu = Some(MenuSurf {
                popup,
                configured: false,
                pos: (want.x, want.y),
                buffer: None,
                attached: None,
                geometry: want.geometry.clone(),
                entries: want.entries.clone(),
            });
            return;
        }
        let m = self.menu.as_mut().expect("checked");
        update_menu(m, &want, &mut self.pool);
        self.apply_submenu();
    }

    /// The open submenu: a popup of the menu, next to its parent item (flipped to the left
    /// side when it does not fit), without a grab of its own (the menu holds it). Created
    /// once the menu is mapped, as xdg_popup requires of a parent.
    fn apply_submenu(&mut self) {
        let Some(want) = self.desired.submenu.clone() else {
            self.submenu = None;
            return;
        };
        if let Some(s) = &mut self.submenu {
            update_menu(s, &want, &mut self.pool);
            return;
        }
        let Some(parent) = self.menu.as_ref().filter(|m| m.attached.is_some()) else {
            return;
        };
        let Ok(pos) = XdgPositioner::new(&self.xdg) else {
            return;
        };
        let a = want
            .anchor
            .unwrap_or(bentwire_render::canvas::Rect::new(0, 0, 1, 1));
        let width = parent.geometry.width;
        pos.set_size(want.buf.w as i32, want.buf.h as i32);
        pos.set_anchor_rect(0, a.y, width, a.h);
        pos.set_anchor(xdg_positioner::Anchor::TopRight);
        pos.set_gravity(xdg_positioner::Gravity::BottomRight);
        pos.set_offset(want.x - parent.pos.0 - width, want.y - parent.pos.1 - a.y);
        pos.set_constraint_adjustment(
            xdg_positioner::ConstraintAdjustment::FlipX
                | xdg_positioner::ConstraintAdjustment::SlideX
                | xdg_positioner::ConstraintAdjustment::SlideY,
        );
        let surface = self.compositor.create_surface(&self.qh);
        let Ok(popup) = Popup::from_surface(
            Some(parent.popup.xdg_surface()),
            &pos,
            &self.qh,
            surface,
            &self.xdg,
        ) else {
            log::warn!("submenu: popup creation failed");
            return;
        };
        popup.wl_surface().commit();
        self.submenu = Some(MenuSurf {
            popup,
            configured: false,
            pos: (want.x, want.y),
            buffer: None,
            attached: None,
            geometry: want.geometry.clone(),
            entries: want.entries.clone(),
        });
    }

    /// Global logical origin of a surface of ours, and which core surface it is.
    fn surface_info(&self, s: &wl_surface::WlSurface) -> Option<(SurfKind, (i32, i32))> {
        if let Some(c) = &self.ch
            && c.layer.wl_surface() == s
        {
            return Some((SurfKind::Core(CoreSurface::Character), c.applied));
        }
        if let (Some(b), Some(c)) = (
            self.balloons.iter().flatten().find(|b| &b.surface == s),
            &self.ch,
        ) {
            let rel = b.attached.as_ref().map(|a| (a.0, a.1)).unwrap_or((0, 0));
            let kind = if b.office {
                CoreSurface::OfficeBalloon
            } else {
                CoreSurface::AgentBalloon
            };
            return Some((
                SurfKind::Core(kind),
                (c.applied.0 + rel.0, c.applied.1 + rel.1),
            ));
        }
        if let Some(m) = &self.menu
            && m.popup.wl_surface() == s
        {
            return Some((SurfKind::Menu, (0, 0)));
        }
        if let Some(m) = &self.submenu
            && m.popup.wl_surface() == s
        {
            return Some((SurfKind::Submenu, (0, 0)));
        }
        None
    }

    fn menu_item(&self, kind: SurfKind, local: (f64, f64)) -> Option<usize> {
        let m = match kind {
            SurfKind::Submenu => self.submenu.as_ref()?,
            _ => self.menu.as_ref()?,
        };
        m.geometry.hit(&m.entries, local.0 as i32, local.1 as i32)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum SurfKind {
    Core(CoreSurface),
    Menu,
    Submenu,
}

/// Keep a menu popup's model current and attach its buffer once configured.
fn update_menu(m: &mut MenuSurf, want: &crate::present::MenuSurface, pool: &mut SlotPool) {
    m.geometry = want.geometry.clone();
    m.entries = want.entries.clone();
    m.pos = (want.x, want.y);
    if !m.configured || m.attached.as_ref() == Some(&want.buf) {
        return;
    }
    let wl = m.popup.wl_surface().clone();
    if let Some(b) = attach(pool, &wl, &want.buf) {
        wl.set_buffer_scale(want.buf.scale as i32);
        m.buffer = Some(b);
        m.attached = Some(want.buf.clone());
        wl.commit();
    }
}

/// Copy a buffer into the pool and attach it (premultiplied ARGB8888, B-WL-6).
fn attach(
    pool: &mut SlotPool,
    s: &wl_surface::WlSurface,
    b: &Buf,
) -> Option<smithay_client_toolkit::shm::slot::Buffer> {
    let (w, h) = ((b.w * b.scale) as i32, (b.h * b.scale) as i32);
    if w == 0 || h == 0 {
        return None;
    }
    let (buffer, canvas) = pool
        .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
        .ok()?;
    let n = canvas.len().min(b.argb.len());
    canvas[..n].copy_from_slice(&b.argb[..n]);
    buffer.attach_to(s).ok()?;
    s.damage_buffer(0, 0, w, h);
    Some(buffer)
}

/// B-WL-6: the input region is the shape.
fn set_input(
    c: &CompositorState,
    s: &wl_surface::WlSurface,
    rects: &[bentwire_render::canvas::Rect],
) {
    if let Ok(r) = Region::new(c) {
        for q in rects {
            r.add(q.x, q.y, q.w, q.h);
        }
        s.set_input_region(Some(r.wl_region()));
    }
}

fn key_of(e: &KeyEvent) -> Option<Key> {
    Some(match e.keysym {
        Keysym::Escape => Key::Escape,
        Keysym::Return | Keysym::KP_Enter => Key::Enter,
        Keysym::Tab | Keysym::ISO_Left_Tab => Key::Tab,
        Keysym::space => Key::Space,
        Keysym::Up => Key::Up,
        Keysym::Down => Key::Down,
        Keysym::Left => Key::Left,
        Keysym::Right => Key::Right,
        _ => e
            .keysym
            .key_char()
            .or_else(|| e.utf8.as_deref().and_then(|s| s.chars().next()))
            .filter(|c| !c.is_control())
            .map(Key::Char)?,
    })
}

impl CompositorHandler for WlState {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        s: &wl_surface::WlSurface,
        o: &wl_output::WlOutput,
    ) {
        if self
            .probe
            .as_ref()
            .is_some_and(|p| p.layer.wl_surface() == s)
        {
            self.chosen = self.chosen.or(self.output_state.info(o).map(|i| i.id));
        }
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for WlState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.outputs_dirty = true;
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.outputs_dirty = true;
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.outputs_dirty = true;
    }
}

impl LayerShellHandler for WlState {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        // The compositor dropped the surface (e.g. its output went away); recreate it.
        if let Some(c) = self.ch.as_ref().filter(|c| &c.layer == layer) {
            if c.configured {
                self.refused = None;
            } else {
                if !self.refused_logged {
                    log::warn!(
                        "the compositor closes the character's layer surface before configuring it (river without a window manager that supports layer shell?); retrying every {} s",
                        REFUSED_RETRY.as_secs()
                    );
                    self.refused_logged = true;
                }
                self.refused = Some(std::time::Instant::now());
            }
            self.destroy_character();
            self.apply();
        }
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        _: LayerSurfaceConfigure,
        _: u32,
    ) {
        if let Some(p) = &mut self.probe
            && &p.layer == layer
        {
            p.configured = true;
        }
        if let Some(c) = &mut self.ch
            && &c.layer == layer
            && !c.configured
        {
            c.configured = true;
            c.applied = c.requested;
            self.apply();
        }
    }
}

impl PopupHandler for WlState {
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        popup: &Popup,
        _: PopupConfigure,
    ) {
        let mut ours = false;
        for m in [&mut self.menu, &mut self.submenu].into_iter().flatten() {
            if m.popup.wl_surface() == popup.wl_surface() {
                m.configured = true;
                m.attached = None;
                ours = true;
            }
        }
        if ours && let Some(c) = &self.ch {
            let wl = c.layer.wl_surface().clone();
            let at = c.applied;
            self.apply_menu(&wl, at);
        }
    }
    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, popup: &Popup) {
        // B-WL-9: popup_done (of the menu or its submenu) closes the menu without a choice.
        // SCTK holds `popup` alive during this call, so only that popup and its children go
        // here: for the submenu, the menu follows when the scene without it is applied.
        let is = |m: &Option<MenuSurf>| {
            m.as_ref()
                .is_some_and(|m| m.popup.wl_surface() == popup.wl_surface())
        };
        if is(&self.submenu) {
            self.submenu = None;
        } else if is(&self.menu) {
            self.destroy_menu();
        } else {
            return;
        }
        self.events.push(Event::Menu(MenuInput::Dismiss));
    }
}

impl SeatHandler for WlState {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.seat.get_or_insert(seat);
    }
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        cap: Capability,
    ) {
        self.seat.get_or_insert(seat.clone());
        if cap == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seat_state.get_keyboard(qh, &seat, None).ok();
        }
        if cap == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seat_state.get_pointer(qh, &seat).ok();
            if let Some(p) = &self.pointer {
                self.rel_pointer = self.relative.get_relative_pointer(p, qh).ok();
                if self.rel_pointer.is_none() {
                    log::info!("no zwp_relative_pointer_manager_v1: drags use absolute motion");
                } else {
                    self.frame_watch = Some(seat.get_pointer(qh, FrameWatch));
                }
                self.shape_device = self
                    .cursor_shape
                    .as_ref()
                    .map(|m| m.get_shape_device(p, qh));
            }
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        cap: Capability,
    ) {
        if cap == Capability::Keyboard
            && let Some(k) = self.keyboard.take()
        {
            k.release();
        }
        if cap == Capability::Pointer
            && let Some(p) = self.pointer.take()
        {
            if let Some(r) = self.rel_pointer.take() {
                r.destroy();
            }
            if let Some(w) = self.frame_watch.take() {
                w.release();
            }
            if let Some(d) = self.shape_device.take() {
                d.destroy();
            }
            self.grab_pos = None;
            p.release();
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for WlState {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        e: KeyEvent,
    ) {
        if let Some(key) = key_of(&e) {
            self.events.push(Event::Key {
                key,
                modifiers: self.modifiers,
            });
        }
    }
    fn repeat_key(
        &mut self,
        c: &Connection,
        q: &QueueHandle<Self>,
        k: &wl_keyboard::WlKeyboard,
        s: u32,
        e: KeyEvent,
    ) {
        self.press_key(c, q, k, s, e);
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        m: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        // B-UI-1: 1 Shift, 2 Ctrl, 4 Alt.
        self.modifiers = (m.shift as u32) | (m.ctrl as u32) << 1 | (m.alt as u32) << 2;
    }
}

impl PointerHandler for WlState {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for ev in events {
            let Some((kind, origin)) = self.surface_info(&ev.surface) else {
                continue;
            };
            let local = ev.position;
            let mut pos = (origin.0 as f64 + local.0, origin.1 as f64 + local.1);
            let mut moved = false;
            // B-WL-7, A-DESK-5: during a grab the position follows relative-pointer deltas
            // when the compositor sends them, checked against the motion's own position,
            // else absolute motion. A release reuses the last grab position (it carries no
            // new coordinates).
            match &ev.kind {
                PointerEventKind::Press { .. } if matches!(kind, SurfKind::Core(_)) => {
                    let mut g = GrabPos::new(pos, origin);
                    g.kept = self.grab_origin;
                    g.repeats = self.grab_repeats;
                    self.grab_pos = Some(g);
                    self.grab_count += 1;
                }
                PointerEventKind::Motion { .. } => {
                    if let (Some(g), Some(_)) = (&mut self.grab_pos, &self.grab) {
                        pos = g.motion(local, origin);
                        if g.still >= 2 {
                            self.grab_origin = true;
                        }
                        self.grab_repeats |= g.repeats;
                        log::debug!(
                            "grab motion delta={:?} local={local:?} applied={origin:?} -> {pos:?}",
                            g.delta
                        );
                    }
                }
                PointerEventKind::Release { .. } => {
                    if let (Some(g), Some(_)) = (&self.grab_pos, &self.grab) {
                        pos = g.release();
                        moved = pos != g.pos;
                    }
                }
                _ => {}
            }
            let (x, y) = (pos.0.floor() as i32, pos.1.floor() as i32);
            let core = |k: PointerKind, button: u32, surface: CoreSurface, modifiers: u32| {
                Event::Pointer(CoreEvent {
                    kind: k,
                    surface,
                    button,
                    modifiers,
                    x,
                    y,
                })
            };
            match (&ev.kind, kind) {
                (PointerEventKind::Enter { serial }, _) => {
                    self.pointer_surface = Some(ev.surface.clone());
                    // B-WL-10: the arrow, not what the compositor showed before.
                    if let Some(d) = &self.shape_device {
                        d.set_shape(*serial, Shape::Default);
                        self.shapes_set += 1;
                    }
                    // On a menu the entry position counts as a motion: sway sends none
                    // for a pointer that stops where it entered.
                    let i = self.menu_item(kind, local);
                    match kind {
                        SurfKind::Menu => self.events.push(Event::Menu(MenuInput::Hover(i))),
                        SurfKind::Submenu => {
                            self.events.push(Event::Menu(MenuInput::SubmenuHover(i)))
                        }
                        SurfKind::Core(_) => {}
                    }
                }
                (PointerEventKind::Leave { .. }, SurfKind::Core(s)) => {
                    self.pointer_surface = None;
                    if self.grab.is_none() {
                        self.events
                            .push(core(PointerKind::Leave, 0, s, self.modifiers));
                    }
                }
                (PointerEventKind::Motion { .. }, SurfKind::Menu) => {
                    let i = self.menu_item(kind, local);
                    self.events.push(Event::Menu(MenuInput::Hover(i)));
                }
                (PointerEventKind::Motion { .. }, SurfKind::Submenu) => {
                    let i = self.menu_item(kind, local);
                    self.events.push(Event::Menu(MenuInput::SubmenuHover(i)));
                }
                (PointerEventKind::Motion { .. }, SurfKind::Core(s)) => {
                    let b = self.grab.as_ref().map(|g| g.1).unwrap_or(0);
                    self.events
                        .push(core(PointerKind::Motion, b, s, self.modifiers));
                }
                (PointerEventKind::Press { button, serial, .. }, SurfKind::Core(s)) => {
                    self.press_serial = *serial;
                    let b = button_code(*button);
                    if b == 0 {
                        continue;
                    }
                    self.grab = Some((ev.surface.clone(), b));
                    self.events
                        .push(core(PointerKind::Press, b, s, self.modifiers));
                }
                (PointerEventKind::Release { button, .. }, SurfKind::Core(s)) => {
                    let b = button_code(*button);
                    if b == 0 {
                        continue;
                    }
                    self.grab = None;
                    self.grab_pos = None;
                    // Kept deltas moved the cursor after the last motion: the character
                    // goes there before the release (which sets no position).
                    if moved {
                        self.events
                            .push(core(PointerKind::Motion, b, s, self.modifiers));
                    }
                    self.events
                        .push(core(PointerKind::Release, b, s, self.modifiers));
                }
                (PointerEventKind::Release { .. }, SurfKind::Menu) => {
                    if let Some(i) = self.menu_item(kind, local) {
                        self.events.push(Event::Menu(MenuInput::Activate(i)));
                    }
                }
                (PointerEventKind::Release { .. }, SurfKind::Submenu) => {
                    if let Some(i) = self.menu_item(kind, local) {
                        self.events.push(Event::Menu(MenuInput::SubmenuActivate(i)));
                    }
                }
                _ => {}
            }
        }
        if let Some(g) = &mut self.grab_pos {
            g.end_frame();
        }
    }
}

/// B-WL-7: pointer position during an implicit grab.
#[derive(Debug, Clone, Copy, PartialEq)]
struct GrabPos {
    /// Surface origin at the press.
    origin: (i32, i32),
    /// Whether the compositor maps grab motion with the press-time origin (sway) rather
    /// than the applied one (KWin); `None` until known.
    press_time: Option<bool>,
    /// The origin that alone matched the frame's delta at the previous motion.
    matched: Option<bool>,
    /// Sum of the relative deltas used (logged); `None` until the first relative event of
    /// the grab is used.
    delta: Option<(f64, f64)>,
    /// Relative deltas of the current frame not yet used by its wl_pointer.motion events.
    pending: Option<(f64, f64)>,
    /// Deltas of the frames without wl_pointer.motion since the last frame with deltas
    /// and motion, if kept (see `held_frame`): added to the next frame with deltas.
    held: Option<(f64, f64)>,
    /// Where the cursor is after them.
    held_at: (f64, f64),
    /// Deltas of a frame without motion were dropped since the last motion.
    dropped: bool,
    /// The kept deltas in `pending`, until the frame's first motion.
    carried: (f64, f64),
    /// Position on the surface of the last motion.
    local: Option<(f64, f64)>,
    /// A motion repeated the last one's position on the surface, which wlroots never sends
    /// (it drops a motion that does not change it): the compositor sends one for every
    /// cursor move (KWin), so a frame with deltas and no motion held the cursor. Known from
    /// an earlier grab too.
    repeats: bool,
    /// Last reported global position (a release reuses it).
    pos: (f64, f64),
    /// Motions without deltas that only the press-time origin mapped to the last position.
    still: u8,
    /// An earlier grab learned the press-time origin from such motions (niri); used while
    /// this grab has had no deltas.
    kept: bool,
}

/// B-WL-2: how long to wait before recreating a character surface the compositor closed
/// without configuring it.
const REFUSED_RETRY: std::time::Duration = std::time::Duration::from_secs(5);

/// Sub-pixel tolerance of the grab position checks (wl_fixed rounding, fractional deltas).
const GRAB_TOL: f64 = 0.125;

/// B-WL-7: which way the daemon takes frames with deltas and no motion, and why (Agent1
/// `DragMode`, shown by `bentwire doctor`): the repeat signal is an inference about the
/// compositor, so a report from an unknown one says what was inferred.
fn drag_mode(drags: u32, repeats: bool, kept: u32) -> String {
    if drags == 0 {
        "no drag yet".into()
    } else if repeats {
        format!(
            "frames without motion are dropped: a motion repeated the last position on the \
             character, which wlroots never sends (KWin, niri do); drags: {drags}, frames \
             counted before: {kept}"
        )
    } else {
        format!(
            "frames without motion count when the cursor moved by their deltas: no motion \
             repeated a position on the character (as wlroots does); drags: {drags}, frames \
             counted: {kept}"
        )
    }
}

impl GrabPos {
    fn new(press: (f64, f64), origin: (i32, i32)) -> Self {
        Self {
            origin,
            press_time: None,
            matched: None,
            delta: None,
            pending: None,
            held: None,
            held_at: press,
            dropped: false,
            carried: (0.0, 0.0),
            local: None,
            repeats: false,
            pos: press,
            still: 0,
            kept: false,
        }
    }

    fn relative(&mut self, d: (f64, f64)) {
        if self.pending.is_none() {
            self.carried = self.held.take().unwrap_or((0.0, 0.0));
        }
        let p = self.pending.get_or_insert(self.carried);
        p.0 += d.0;
        p.1 += d.1;
    }

    /// The end of a frame: deltas its motions did not use are dropped.
    fn end_frame(&mut self) {
        self.pending = None;
        self.carried = (0.0, 0.0);
    }

    /// The end of a frame without wl_pointer.motion. With deltas, either the compositor
    /// held the cursor (KWin's edge barrier between outputs, the layout edge) or it moved
    /// the cursor but the position on the surface did not change, so it sent no motion
    /// (wlroots, labwc: the surface had followed the cursor by just that step). It is the
    /// latter only if the last motion's position on the surface, with the surface where it
    /// is now, puts the cursor exactly these deltas (and those of such frames right
    /// before) from the character; else they are dropped, and so are those of later
    /// frames without motion until the next motion. The character stays either way:
    /// moved, it would move the surface and could match again at KWin's barrier. The kept
    /// deltas widen what the next frame with deltas may move, so a motion that shows the
    /// cursor moved by both is taken in full, and a release takes their position.
    fn held_frame(&mut self, applied: (i32, i32)) {
        // Without a motion, the frame's deltas plus those kept before are all pending.
        if let (Some(h), Some(l)) = (self.pending, self.local) {
            let o = if self.press_time == Some(true) {
                self.origin
            } else {
                applied
            };
            let at = (o.0 as f64 + l.0, o.1 as f64 + l.1);
            let near = (at.0 - self.pos.0 - h.0).abs() < GRAB_TOL
                && (at.1 - self.pos.1 - h.1).abs() < GRAB_TOL;
            self.dropped |= !near || self.repeats;
            self.held = (!self.dropped).then_some(h);
            self.held_at = at;
        }
        self.end_frame();
    }

    /// The position at the release (after kept deltas, see `held_frame`).
    fn release(&self) -> (f64, f64) {
        if self.held.is_some() {
            self.held_at
        } else {
            self.pos
        }
    }

    /// B-WL-7: global position for a motion during a grab. The motion maps with the
    /// applied origin (which compensates margins the compositor has not applied yet), or
    /// with the press-time one once that is known: KWin uses the applied one, sway the
    /// press-time one. A frame with relative-pointer deltas moves by the motion's own
    /// change, kept per axis between 0 and the frame's delta: a frame in which the
    /// compositor holds the cursor for part of its delta (KWin's edge barrier, also on the
    /// axis it holds while the other one moves; the layout edge) moves less, and KWin
    /// acknowledges a margin before it moves the surface, so a motion in between maps too
    /// far. Until the origin is known, that change is taken only while both origins map
    /// the motion alike (before the surface first moves), else the frame moves by its
    /// delta; the origin is known when on two motions in a row only it maps the motion to
    /// the last position plus the frame's delta. Several motions of one frame share its
    /// delta. A frame without deltas (absolute motion, or no relative-pointer events at
    /// all: KWin nested, no manager) takes the mapped motion as it is; in a grab that had
    /// deltas before it is likely one the compositor made after the surface moved (niri),
    /// with the cursor standing still: if only the press-time origin maps it to the last
    /// position, the position stays, and on the second such motion that origin is known
    /// (one could be an absolute motion that matched it by chance).
    fn motion(&mut self, local: (f64, f64), applied: (i32, i32)) -> (f64, f64) {
        let d = self.pending;
        let at = |o: (i32, i32)| (o.0 as f64 + local.0, o.1 as f64 + local.1);
        let (a, p) = (at(applied), at(self.origin));
        let near = |q: (f64, f64), r: (f64, f64)| {
            (q.0 - r.0).abs() < GRAB_TOL && (q.1 - r.1).abs() < GRAB_TOL
        };
        let last = self.pos;
        self.repeats |= self.local == Some(local);
        self.local = Some(local);
        self.dropped = false;
        self.held = None;
        let carried = std::mem::take(&mut self.carried);
        if d.is_none()
            && self.press_time.is_none()
            && self.delta.is_some()
            && near(p, last)
            && !near(a, last)
        {
            self.still += 1;
            if self.still < 2 {
                return last;
            }
            self.press_time = Some(true);
        }
        let Some(d) = d else {
            let press_time = self.press_time == Some(true) || self.kept && self.delta.is_none();
            self.pos = if press_time { p } else { a };
            return self.pos;
        };
        let mut only = None;
        if self.press_time.is_none() {
            let want = (last.0 + d.0, last.1 + d.1);
            only = match (near(a, want), near(p, want)) {
                (true, false) => Some(false),
                (false, true) => Some(true),
                _ => None,
            };
            if only.is_some() && only == self.matched {
                self.press_time = only;
            }
            self.matched = only;
        }
        // Kept deltas count only when an origin maps the motion to them (else the cursor
        // was held: KWin's barrier, kept by chance).
        let c = match self.press_time.or(only) {
            Some(true) => p,
            Some(false) => a,
            None if near(a, p) => a,
            None => (last.0 + d.0 - carried.0, last.1 + d.1 - carried.1),
        };
        let step = |c: f64, last: f64, d: f64| {
            last + (c - last).clamp(d.min(0.0) - GRAB_TOL, d.max(0.0) + GRAB_TOL)
        };
        self.pos = (step(c.0, last.0, d.0), step(c.1, last.1, d.1));
        // A later motion of the same frame (sway sends one per event) uses the rest.
        let used = (self.pos.0 - last.0, self.pos.1 - last.1);
        self.pending = Some((d.0 - used.0, d.1 - used.1));
        let s = self.delta.get_or_insert((0.0, 0.0));
        s.0 += used.0;
        s.1 += used.1;
        self.pos
    }
}

/// Required by XdgShell::bind; bentwired creates no toplevel windows.
impl smithay_client_toolkit::shell::xdg::window::WindowHandler for WlState {
    fn request_close(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &smithay_client_toolkit::shell::xdg::window::Window,
    ) {
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &smithay_client_toolkit::shell::xdg::window::Window,
        _: smithay_client_toolkit::shell::xdg::window::WindowConfigure,
        _: u32,
    ) {
    }
}

impl RelativePointerHandler for WlState {
    fn relative_pointer_motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ZwpRelativePointerV1,
        _: &wl_pointer::WlPointer,
        e: RelativeMotionEvent,
    ) {
        if let Some(g) = &mut self.grab_pos {
            g.relative(e.delta);
        }
    }
}

impl ShmHandler for WlState {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

delegate_registry!(WlState);

impl ProvidesRegistryState for WlState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_dispatch2!(WlState);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b_wl_6_scale_of_rotated_and_fractional_outputs() {
        use wl_output::Transform;
        // 1920x1080 rotated by 90 degrees, scale 1: logical 1080x1920.
        let m = oriented((1920, 1080), Transform::_90);
        assert_eq!(m, (1080, 1920));
        assert_eq!(output_scale(Some(m), Some((1080, 1920)), 1), 1.0);
        let m = oriented((1920, 1080), Transform::Flipped270);
        assert_eq!(output_scale(Some(m), Some((1080, 1920)), 1), 1.0);
        // Not rotated: 1.5 stays fractional, 2 is exact.
        let m = oriented((1920, 1080), Transform::Normal);
        assert_eq!(output_scale(Some(m), Some((1280, 720)), 2), 1.5);
        assert_eq!(output_scale(Some(m), Some((960, 540)), 2), 2.0);
        assert_eq!(oriented((1920, 1080), Transform::_180), (1920, 1080));
        // No xdg-output: the integer scale.
        assert_eq!(output_scale(Some(m), None, 2), 2.0);
    }

    #[test]
    fn b_wl_7_grab_motion_relative_and_absolute() {
        // Relative mode, sway quirk: press at global (150, 120) on a surface at (100, 100),
        // drag by +50 px while the margin moves to 150: sway reports local 100 (relative to
        // the press-time origin) with applied 150. The deltas give 200, not 250.
        let mut g = GrabPos::new((150.0, 120.0), (100, 100));
        g.relative((50.0, 0.0));
        assert_eq!(g.motion((100.0, 20.0), (150, 100)), (200.0, 120.0));
        g.end_frame();
        // Absolute mode, margin pending: pointer at global 160 seen before the margin move
        // was applied (applied 100, local 60) and after it (applied 150, local 10).
        let mut g = GrabPos::new((150.0, 120.0), (100, 100));
        assert_eq!(g.motion((60.0, 20.0), (100, 100)), (160.0, 120.0));
        g.end_frame();
        assert_eq!(g.motion((10.0, 20.0), (150, 100)), (160.0, 120.0));
        g.end_frame();
    }

    #[test]
    fn b_cfg_3_first_output_primary_then_chosen_then_layout() {
        let out = |id, x| OutputInfo {
            id,
            rect: Rect::new(x, 0, 1280, 720),
            scale: 1.0,
        };
        let layout = vec![out(7, 0), out(5, 1280), out(9, 2560)];
        let names = vec![
            (7, Some("DP-1".to_string())),
            (5, Some("HDMI-A-1".to_string())),
            (9, None),
        ];
        let ids = |v: &[OutputInfo]| v.iter().map(|o| o.id).collect::<Vec<_>>();
        let order = |o: &[&str], chosen| {
            let mut v = layout.clone();
            let o: Vec<String> = o.iter().map(|s| s.to_string()).collect();
            preferred_first(&mut v, &names, &o, chosen);
            ids(&v)
        };
        // 1. The KDE primary (first of kde_output_order_v1), over the compositor's choice.
        assert_eq!(order(&["HDMI-A-1", "DP-1"], Some(9)), [5, 7, 9]);
        // A primary that is not (or no longer) present: the next name in the order.
        assert_eq!(order(&["Virtual-9", "HDMI-A-1"], None), [5, 7, 9]);
        // 2. No order: the output the compositor chose for an unbound surface.
        assert_eq!(order(&[], Some(9)), [9, 7, 5]);
        assert_eq!(order(&["Gone-1"], Some(9)), [9, 7, 5]);
        // 3. Neither: layout order, the leftmost first.
        assert_eq!(order(&[], None), [7, 5, 9]);
        assert_eq!(order(&[], Some(42)), [7, 5, 9]);
    }

    #[test]
    fn b_wl_7_relative_delta_counts_with_its_motion() {
        // Press at (150, 120). SCTK delivers a frame's wl_pointer.motion after the frame's
        // relative event (whatever order the compositor sends them in): the delta counts
        // once, and the motion's own coordinates are ignored (sway quirk).
        let mut g = GrabPos::new((150.0, 120.0), (100, 100));
        g.relative((50.0, 0.0));
        assert_eq!(g.motion((100.0, 20.0), (100, 100)), (200.0, 120.0));
        g.end_frame();
        g.relative((10.0, 0.0));
        assert_eq!(g.motion((110.0, 20.0), (150, 100)), (210.0, 120.0));
        g.end_frame();
        assert_eq!(g.pos, (210.0, 120.0));
        // Two moves in one frame (SCTK merges their motions into one): both deltas count.
        g.relative((-20.0, -10.0));
        g.relative((-30.0, -20.0));
        assert_eq!(g.motion((60.0, 0.0), (150, 100)), (160.0, 90.0));
        g.end_frame();
        // Before any relative event, absolute motion maps with the applied origin.
        let mut g = GrabPos::new((150.0, 120.0), (100, 100));
        assert_eq!(g.motion((60.0, 20.0), (100, 100)), (160.0, 120.0));
        g.end_frame();
    }

    #[test]
    fn b_wl_7_held_cursor_deltas_are_dropped() {
        // KWin's edge barrier: at the edge between two outputs the cursor stops while
        // relative events go on, with no wl_pointer.motion in their frames. The character
        // must not run ahead of the cursor, so those deltas are dropped.
        let mut g = GrabPos::new((1270.0, 316.0), (1254, 300));
        g.relative((4.0, 0.0));
        assert_eq!(g.motion((20.0, 16.0), (1254, 300)), (1274.0, 316.0));
        g.end_frame();
        // The surface has followed the character to 1258. The first held frame matches
        // what wlroots sends when the surface followed by just the frame's delta, so it is
        // kept, but the character stays; the second one does not match and drops it, and
        // the later ones too. (A release right after the first one would drop the
        // character 4 px past the cursor: the two cases look the same until a motion
        // repeats a position, see b_wl_7_repeated_motion_shows_a_held_frame.)
        for _ in 0..25 {
            g.relative((4.0, 0.0));
            g.held_frame((1258, 300));
            assert_eq!(g.pos, (1274.0, 316.0));
        }
        assert_eq!(g.release(), (1274.0, 316.0));
        // The cursor crosses: one delta with its motion.
        g.relative((4.0, 0.0));
        assert_eq!(g.motion((24.0, 16.0), (1254, 300)), (1278.0, 316.0));
        g.end_frame();
        assert_eq!(g.pos, (1278.0, 316.0));
    }

    #[test]
    fn b_wl_7_drag_mode_says_what_was_inferred() {
        assert_eq!(drag_mode(0, false, 0), "no drag yet");
        assert_eq!(
            drag_mode(3, false, 2),
            "frames without motion count when the cursor moved by their deltas: no motion \
             repeated a position on the character (as wlroots does); drags: 3, frames counted: 2"
        );
        assert_eq!(
            drag_mode(4, true, 1),
            "frames without motion are dropped: a motion repeated the last position on the \
             character, which wlroots never sends (KWin, niri do); drags: 4, frames counted \
             before: 1"
        );
    }

    #[test]
    fn b_wl_7_repeated_motion_shows_a_held_frame() {
        // KWin 6.6.7 (matrix log): a mouse step after the surface had followed came as a
        // motion with the last position on the surface again, which wlroots never sends.
        // Such a compositor sends a motion for every cursor move, so a frame with deltas
        // and no motion is a held cursor: a release right after the first one at the
        // barrier stays at the character.
        let mut g = GrabPos::new((1266.0, 316.0), (1250, 300));
        g.relative((4.0, 0.0));
        assert_eq!(g.motion((20.0, 16.0), (1250, 300)), (1270.0, 316.0));
        g.end_frame();
        g.relative((4.0, 0.0));
        assert_eq!(g.motion((20.0, 16.0), (1254, 300)), (1274.0, 316.0));
        g.end_frame();
        assert!(g.repeats);
        g.relative((4.0, 0.0));
        g.held_frame((1258, 300));
        assert_eq!(g.release(), (1274.0, 316.0));
        // Known from an earlier grab: the first held frame of this one is dropped too.
        let mut g = GrabPos::new((1270.0, 316.0), (1254, 300));
        g.repeats = true;
        g.relative((4.0, 0.0));
        assert_eq!(g.motion((20.0, 16.0), (1254, 300)), (1274.0, 316.0));
        g.end_frame();
        g.relative((4.0, 0.0));
        g.held_frame((1258, 300));
        assert_eq!(g.release(), (1274.0, 316.0));
    }

    #[test]
    fn b_wl_7_held_frame_kept_by_chance_at_the_barrier() {
        // Review: under KWin a frame held at the barrier right after a full step looks like
        // what wlroots sends, so its delta is kept. Crossing, before the origin is known,
        // the cursor moves one delta, not two.
        let mut g = GrabPos::new((1276.0, 316.0), (1260, 300));
        g.relative((4.0, 0.0));
        assert_eq!(g.motion((20.0, 16.0), (1260, 300)), (1280.0, 316.0));
        g.end_frame();
        g.relative((4.0, 0.0));
        g.held_frame((1264, 300));
        g.relative((4.0, 0.0));
        assert_eq!(g.motion((20.0, 16.0), (1264, 300)), (1284.0, 316.0));
        g.end_frame();
        // A motion without deltas after a kept frame: the release takes it, and the next
        // frame with deltas does not count the kept ones again.
        let mut g = GrabPos::new((116.0, 316.0), (100, 300));
        g.relative((4.0, 0.0));
        assert_eq!(g.motion((20.0, 16.0), (100, 300)), (120.0, 316.0));
        g.end_frame();
        g.relative((4.0, 0.0));
        g.held_frame((104, 300));
        assert_eq!(g.motion((30.0, 16.0), (104, 300)), (134.0, 316.0));
        g.end_frame();
        assert_eq!(g.release(), (134.0, 316.0));
        g.relative((4.0, 0.0));
        assert_eq!(g.motion((20.0, 16.0), (118, 300)), (138.0, 316.0));
        g.end_frame();
    }

    #[test]
    fn b_wl_7_partly_held_frames_follow_the_cursor() {
        // Measured under KWin (#42): drag left by 16 px per frame from (1140, 316) across
        // the output edge at x 1024; applied lags one frame. The frame that reaches the
        // edge moves the cursor 4 px and the one that leaves it 8 px, both with a delta of
        // -16. The character stays under the cursor, not 20 px ahead.
        let mut g = GrabPos::new((1140.0, 316.0), (1124, 300));
        for k in 1..=7 {
            g.relative((-16.0, 0.0));
            let applied = (1124 - 16 * (k - 1), 300);
            let cursor = 1140.0 - 16.0 * k as f64;
            assert_eq!(g.motion((0.0, 16.0), applied), (cursor, 316.0));
            g.end_frame();
        }
        g.relative((-16.0, 0.0));
        assert_eq!(g.motion((12.0, 16.0), (1012, 300)), (1024.0, 316.0));
        g.end_frame();
        // A release here drops the character at the cursor.
        assert_eq!(g.pos, (1024.0, 316.0));
        // The barrier holds x while y moves: those frames carry a motion.
        for (dy, y) in [(1.0, 317.0), (1.0, 318.0), (-1.0, 317.0), (-1.0, 316.0)] {
            g.relative((-16.0, dy));
            assert_eq!(g.motion((12.0, y - 300.0), (1012, 300)), (1024.0, y));
            g.end_frame();
        }
        for _ in 0..6 {
            g.relative((-16.0, 0.0));
            g.held_frame((1008, 300));
        }
        assert_eq!(g.release(), (1024.0, 316.0));
        g.relative((-16.0, 0.0));
        assert_eq!(g.motion((8.0, 16.0), (1008, 300)), (1016.0, 316.0));
        g.end_frame();
        g.relative((-16.0, 0.0));
        assert_eq!(g.motion((0.0, 16.0), (1000, 300)), (1000.0, 316.0));
        g.end_frame();
        // Measured under sway: drag left by 8 px per frame from (116, 316) into the layout
        // edge; local positions are relative to the press-time origin. The last frame moves
        // the cursor 4 px to x 0, with a delta of -8.
        let mut g = GrabPos::new((116.0, 316.0), (100, 300));
        for k in 1..=14 {
            g.relative((-8.0, 0.0));
            let local = (16.0 - 8.0 * k as f64, 16.0);
            assert_eq!(
                g.motion(local, (108 - 8 * k, 300)),
                (116.0 - 8.0 * k as f64, 316.0)
            );
            g.end_frame();
        }
        g.relative((-8.0, 0.0));
        assert_eq!(g.motion((-100.0, 16.0), (-12, 300)), (0.0, 316.0));
        g.end_frame();
        // Then back towards the start: the deltas now lie 4 px left of the cursor, and the
        // origin known since the start of the grab is kept.
        let mut applied = -16;
        for k in 1..=24 {
            g.relative((5.0, 0.0));
            let cursor = 5.0 * k as f64;
            assert_eq!(
                g.motion((cursor - 100.0, 16.0), (applied, 300)),
                (cursor, 316.0)
            );
            g.end_frame();
            applied = cursor as i32 - 16;
        }
    }

    #[test]
    fn b_wl_7_motion_mapped_before_the_surface_moved() {
        // Measured under KWin at mouse rate (#42): drag right by 13 px per frame from
        // (116, 316) on a surface at (100, 300). KWin acknowledged the margin 139 before it
        // moved the surface, so the fourth motion maps to 194 with the applied origin; the
        // frame still moves by its delta. (applied, local x) per motion:
        let seen = [
            (100, 29),
            (100, 42),
            (100, 55),
            (139, 55),
            (139, 42),
            (126, 68),
        ];
        let more = [(152, 55), (139, 81), (165, 68), (152, 94)];
        let mut g = GrabPos::new((116.0, 316.0), (100, 300));
        for (k, &(applied, local)) in seen.iter().chain(&more).enumerate() {
            g.relative((13.0, 0.0));
            let cursor = 116.0 + 13.0 * (k + 1) as f64;
            assert_eq!(
                g.motion((local as f64, 16.0), (applied, 300)),
                (cursor, 316.0)
            );
            g.end_frame();
        }
        assert_eq!(g.press_time, Some(false));
        // The same once known: the surface is at 165 (local 94), the margin 191 already
        // acknowledged. The frame moves by its delta (within the tolerance), the next one
        // is exact again.
        g.relative((13.0, 0.0));
        assert_eq!(
            g.motion((94.0, 16.0), (191, 300)),
            (259.0 + GRAB_TOL, 316.0)
        );
        g.end_frame();
        g.relative((13.0, 0.0));
        assert_eq!(g.motion((81.0, 16.0), (191, 300)), (272.0, 316.0));
        g.end_frame();
        // Acknowledged one commit earlier: only the press-time origin matches the second
        // motion, the applied one the third and later ones, which decides.
        let mut g = GrabPos::new((116.0, 316.0), (100, 300));
        let mut applied = 0;
        for (k, (a, local)) in [(100, 29), (113, 42), (113, 42)].into_iter().enumerate() {
            applied = a;
            g.relative((13.0, 0.0));
            assert_eq!(
                g.motion((local as f64, 16.0), (applied, 300)),
                (116.0 + 13.0 * (k + 1) as f64, 316.0)
            );
            g.end_frame();
        }
        for k in 4..=24 {
            g.relative((13.0, 0.0));
            let cursor = 116.0 + 13.0 * k as f64;
            assert_eq!(
                g.motion((cursor - applied as f64, 16.0), (applied, 300)),
                (cursor, 316.0)
            );
            g.end_frame();
            applied = cursor as i32 - 16;
        }
        assert_eq!(g.press_time, Some(false));
    }

    #[test]
    fn b_wl_7_edge_reached_before_the_origin_is_known() {
        // Review, under sway: press at (20, 316) on a surface at (4, 300), one frame of
        // -32 px into the layout edge. The cursor stops at x 0 before the surface ever
        // moved, so both origins map the motion alike and give the edge, not -12.
        let mut g = GrabPos::new((20.0, 316.0), (4, 300));
        g.relative((-32.0, 0.0));
        assert_eq!(g.motion((-4.0, 16.0), (4, 300)), (0.0, 316.0));
        g.end_frame();
        // Back by 5 px per frame (local relative to the press-time origin): exact on every
        // frame, and the press-time origin is found from the reported position.
        for k in 1..=5 {
            g.relative((5.0, 0.0));
            let cursor = 5.0 * k as f64;
            let applied = cursor as i32 - 5 - 16;
            assert_eq!(
                g.motion((cursor - 4.0, 16.0), (applied, 300)),
                (cursor, 316.0)
            );
            g.end_frame();
        }
        assert_eq!(g.press_time, Some(true));
    }

    #[test]
    fn b_wl_7_niri_motions_while_the_cursor_stands_still() {
        // niri 26.04, mouse: press at (216, 166) on a surface at (200, 150), ten steps of
        // (-5, -3). niri maps with the press-time origin and, after each move of the
        // surface, sends a motion of its own without a relative event.
        let mut g = GrabPos::new((216.0, 166.0), (200, 150));
        let mut applied = (200, 150);
        for k in 1..=10 {
            let want = (216.0 - 5.0 * k as f64, 166.0 - 3.0 * k as f64);
            let local = (16.0 - 5.0 * k as f64, 16.0 - 3.0 * k as f64);
            g.relative((-5.0, -3.0));
            assert_eq!(g.motion(local, applied), want, "step {k}");
            g.end_frame();
            applied = ((want.0 - 16.0) as i32, (want.1 - 16.0) as i32);
            assert_eq!(g.motion(local, applied), want, "resent {k}");
            g.end_frame();
        }
        assert_eq!(g.press_time, Some(true));
        assert!(g.still >= 2);
        // The same with an absolute pointer once a mouse drag taught the origin.
        let mut g = GrabPos::new((216.0, 166.0), (200, 150));
        g.kept = true;
        let mut applied = (200, 150);
        for k in 1..=10 {
            let want = (216.0 - 5.0 * k as f64, 166.0 - 3.0 * k as f64);
            let local = (16.0 - 5.0 * k as f64, 16.0 - 3.0 * k as f64);
            assert_eq!(g.motion(local, applied), want, "step {k}");
            g.end_frame();
            applied = ((want.0 - 16.0) as i32, (want.1 - 16.0) as i32);
            assert_eq!(g.motion(local, applied), want, "resent {k}");
            g.end_frame();
        }
        // An absolute drag that follows the surface (KWin nested, no deltas, local
        // constant) does not take the press-time origin.
        let mut g = GrabPos::new((116.0, 116.0), (100, 100));
        for k in 1..=10 {
            let applied = (100 + 5 * (k - 1), 100);
            let want = (116.0 + 5.0 * k as f64, 116.0);
            assert_eq!(g.motion((21.0, 16.0), applied), want, "step {k}");
            g.end_frame();
        }
        assert_eq!(g.press_time, None);
        // Review, under KWin: after a relative frame, an absolute motion that only the
        // press-time origin maps to the last position. It does not teach that origin.
        let mut g = GrabPos::new((116.0, 116.0), (100, 100));
        g.relative((13.0, 0.0));
        assert_eq!(g.motion((29.0, 16.0), (100, 100)), (129.0, 116.0));
        g.end_frame();
        g.motion((29.0, 16.0), (113, 100));
        g.end_frame();
        assert_eq!(g.press_time, None);
        assert_eq!(g.motion((35.0, 16.0), (113, 100)), (148.0, 116.0));
    }

    /// A mouse drag from (216, 166) on a surface at (200, 150) under a wlroots compositor
    /// (labwc): it sends wl_pointer.motion only when the local position changed since the
    /// last one it sent, and the surface follows the character `lag` frames later.
    fn wlroots_drag(steps: &[(f64, f64)], lag: usize) -> GrabPos {
        let mut g = GrabPos::new((216.0, 166.0), (200, 150));
        let (mut cursor, mut sent) = ((216.0, 166.0), (16.0, 16.0));
        let mut surface = vec![(200, 150); lag + 1];
        for &d in steps {
            cursor = (cursor.0 + d.0, cursor.1 + d.1);
            let s = surface[0];
            let local = (cursor.0 - s.0 as f64, cursor.1 - s.1 as f64);
            g.relative(d);
            if local != sent {
                sent = local;
                g.motion(local, s);
            } else {
                g.held_frame(s);
            }
            g.end_frame();
            surface.remove(0);
            surface.push(((g.pos.0 - 16.0) as i32, (g.pos.1 - 16.0) as i32));
        }
        g.pos = g.release();
        g
    }

    #[test]
    fn b_wl_7_labwc_mouse_then_absolute_drag() {
        // labwc 0.20.3 (matrix log): a mouse drag of ten (-5, -3) steps from (216, 166) on
        // a surface at (200, 150). Every other frame carried only the relative event: labwc
        // sends no motion when the local position did not change. Modelled, the drag ends
        // under the cursor.
        for (lag, steps) in [(0, 9), (0, 10), (0, 11), (1, 9), (1, 10), (1, 11)] {
            let g = wlroots_drag(&vec![(-5.0, -3.0); steps], lag);
            let n = steps as f64;
            assert_eq!(
                g.pos,
                (216.0 - 5.0 * n, 166.0 - 3.0 * n),
                "lag {lag}, {steps} steps"
            );
            assert_ne!(g.press_time, Some(true));
        }
        let uneven = [
            (-5.0, -3.0),
            (-2.0, -1.0),
            (-7.0, -4.0),
            (-1.0, 0.0),
            (-3.0, -3.0),
        ];
        for lag in [0, 1] {
            let g = wlroots_drag(&uneven, lag);
            assert_eq!(g.pos, (198.0, 155.0), "lag {lag}");
        }
        // The motions as logged (before the fix, the character half way).
        let mut g = GrabPos::new((216.0, 166.0), (200, 150));
        let mouse = [
            ((11.0, 13.0), (200, 150)),
            ((6.0, 10.0), (195, 147)),
            ((1.0, 7.0), (190, 144)),
            ((-4.0, 4.0), (185, 141)),
            ((-9.0, 1.0), (180, 138)),
        ];
        for (local, applied) in mouse {
            g.relative((-5.0, -3.0));
            g.motion(local, applied);
            g.end_frame();
        }
        // No motion niri-style without deltas: nothing is kept for later grabs.
        assert!(g.still < 2);
        // The absolute drag after it, as logged: mapped with the applied origin, it ends
        // under the cursor.
        let mut g = GrabPos::new((216.0, 166.0), (200, 150));
        let abs = [
            ((11.0, 13.0), (200, 150)),
            ((6.0, 10.0), (195, 147)),
            ((11.0, 13.0), (185, 141)),
            ((6.0, 10.0), (180, 138)),
            ((11.0, 13.0), (170, 132)),
            ((6.0, 10.0), (165, 129)),
            ((11.0, 13.0), (155, 123)),
        ];
        for (local, applied) in abs {
            g.motion(local, applied);
            g.end_frame();
        }
        assert_eq!(g.pos, (166.0, 136.0));
    }

    #[test]
    fn b_wl_7_absolute_motion_after_relative_moves() {
        // Review, under KWin: press at (116, 316) on a surface at (100, 300), four relative
        // frames of +13, then an absolute motion to (178, 316) without a relative event.
        // The character follows it.
        let mut g = GrabPos::new((116.0, 316.0), (100, 300));
        for k in 1..=4 {
            g.relative((13.0, 0.0));
            let applied = 100 + 13 * (k - 1);
            assert_eq!(
                g.motion((29.0, 16.0), (applied, 300)),
                (116.0 + 13.0 * k as f64, 316.0)
            );
            g.end_frame();
        }
        assert_eq!(g.press_time, Some(false));
        assert_eq!(g.motion((26.0, 16.0), (152, 300)), (178.0, 316.0));
        g.end_frame();
        // The same before the origin is known: the applied one.
        let mut g = GrabPos::new((116.0, 316.0), (100, 300));
        g.relative((13.0, 0.0));
        assert_eq!(g.motion((29.0, 16.0), (100, 300)), (129.0, 316.0));
        g.end_frame();
        assert_eq!(g.motion((65.0, 16.0), (113, 300)), (178.0, 316.0));
        g.end_frame();
    }

    #[test]
    fn b_wl_7_two_motions_in_one_frame() {
        // Measured under sway (desktop scenario): each frame carries two wl_pointer.motion
        // events and two deltas, (-3, -2) and (-2, -1), from (1216, 608) on a surface at
        // (1200, 592). The first motion uses part of the frame's delta, the second the
        // rest, and every frame ends at the cursor.
        let mut g = GrabPos::new((1216.0, 608.0), (1200, 592));
        for k in 1..=10 {
            let applied = (1200 - 5 * (k - 1), 592 - 3 * (k - 1));
            let (x, y) = (5.0 * k as f64, 3.0 * k as f64);
            g.relative((-3.0, -2.0));
            g.relative((-2.0, -1.0));
            g.motion((18.0 - x, 17.0 - y), applied);
            let end = g.motion((16.0 - x, 16.0 - y), applied);
            g.end_frame();
            assert_eq!(end, (1216.0 - x, 608.0 - y));
        }
    }
}
