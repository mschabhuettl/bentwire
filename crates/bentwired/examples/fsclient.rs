//! Test helper for the compositor matrix: an xdg toplevel filled with one colour, normal
//! or fullscreen, so screenshots show whether the character's top layer is above it
//! (normal window) or below it (fullscreen, B-WL-3). Prints `configured W H` per configure.
//! usage: fsclient normal|fullscreen [RRGGBB [OUTPUT]] (fullscreen on the output of that
//! wl_output name, else where the compositor puts it)

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        xdg::{
            XdgShell,
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_output, wl_shm, wl_surface},
};

struct App {
    registry: RegistryState,
    outputs: OutputState,
    shm: Shm,
    pool: SlotPool,
    window: Option<Window>,
    colour: u32,
    exit: bool,
}

impl App {
    fn draw(&mut self, w: u32, h: u32) {
        let (buffer, canvas) = self
            .pool
            .create_buffer(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888)
            .expect("buffer");
        for px in canvas.chunks_exact_mut(4) {
            px.copy_from_slice(&self.colour.to_le_bytes());
        }
        let Some(window) = &self.window else { return };
        let s = window.wl_surface();
        s.damage_buffer(0, 0, w as i32, h as i32);
        buffer.attach_to(s).expect("attach");
        s.commit();
    }
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "normal".into());
    let rgb = std::env::args()
        .nth(2)
        .and_then(|c| u32::from_str_radix(&c, 16).ok())
        .unwrap_or(0xff00ff);
    let target = std::env::args().nth(3);
    let conn = Connection::connect_to_env().expect("Wayland");
    let (globals, mut queue) = registry_queue_init(&conn).expect("registry");
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let xdg = XdgShell::bind(&globals, &qh).expect("xdg_wm_base");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        pool: SlotPool::new(64 * 64 * 4, &shm).expect("pool"),
        shm,
        window: None,
        colour: 0xff00_0000 | rgb,
        exit: false,
    };
    // Output names arrive with the second roundtrip.
    queue.roundtrip(&mut app).expect("roundtrip");
    queue.roundtrip(&mut app).expect("roundtrip");
    let output = target.and_then(|name| {
        app.outputs
            .outputs()
            .find(|o| app.outputs.info(o).and_then(|i| i.name).as_deref() == Some(&name))
    });
    let window = xdg.create_window(
        compositor.create_surface(&qh),
        WindowDecorations::RequestClient,
        &qh,
    );
    window.set_title("bentwire fsclient");
    window.set_app_id("bentwire-fsclient");
    if mode == "fullscreen" {
        window.set_fullscreen(output.as_ref());
    }
    window.commit();
    app.window = Some(window);
    while !app.exit {
        queue.blocking_dispatch(&mut app).expect("dispatch");
    }
}

impl WindowHandler for App {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.exit = true;
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &Window,
        c: WindowConfigure,
        _: u32,
    ) {
        let w = c.new_size.0.map(|v| v.get()).unwrap_or(1200);
        let h = c.new_size.1.map(|v| v.get()).unwrap_or(700);
        println!("configured {w} {h}");
        self.draw(w, h);
    }
}

impl CompositorHandler for App {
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
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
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

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);
