//! bentwire D-Bus example in Rust with zbus 6, docs/dbus.md.
//! Speaks, plays an animation, asks a question with two buttons and prints the answer,
//! then prints Click, Shown and Hidden until Ctrl+C.
//!
//! Built in this workspace as `cargo run -p bentwire --example dbus-client`; on its own it
//! needs `zbus = "6"` and `futures-util`.

use futures_util::StreamExt;
use std::collections::HashMap;
use zbus::Variant;

#[zbus::proxy(
    interface = "org.bentwire.Character1",
    default_service = "org.bentwire.Agent",
    default_path = "/org/bentwire/Character"
)]
trait Character {
    fn show(&self, fast: bool) -> zbus::Result<u32>;
    fn play(&self, name: &str) -> zbus::Result<u32>;
    fn speak(&self, text: &str) -> zbus::Result<u32>;
    fn ask(&self, spec: HashMap<&str, Variant<'_>>) -> zbus::Result<u32>;

    #[zbus(signal)]
    fn request_complete(&self, id: u32, status: u32, reason: String) -> zbus::Result<()>;
    #[zbus(signal)]
    fn ask_complete(&self, id: u32, result: i32, checked: Vec<bool>) -> zbus::Result<()>;
    #[zbus(signal)]
    fn click(
        &self,
        button: u32,
        modifiers: u32,
        x: i32,
        y: i32,
        from_tray: bool,
    ) -> zbus::Result<()>;
    #[zbus(signal)]
    fn shown(&self, cause: u32) -> zbus::Result<()>;
    #[zbus(signal)]
    fn hidden(&self, cause: u32) -> zbus::Result<()>;
}

fn result_name(result: i32) -> String {
    match result {
        0 => "none (dismissed or interrupted)".into(),
        1.. => format!("label {result}"),
        ..=-25 => format!("button {}", -24 - result),
        _ => format!("standard button {result}"), // -1 OK, -2 Cancel, ... (B-ASK-2)
    }
}

fn main() -> zbus::Result<()> {
    // zbus 6 has no blocking API: the whole client runs in one block_on.
    zbus::block_on(run())
}

async fn run() -> zbus::Result<()> {
    let conn = zbus::Connection::session().await?;
    let ch = CharacterProxy::new(&conn).await?;

    // Subscribe before the first call so that no signal is missed. RequestComplete and
    // AskComplete are unicast to this connection (B-Q-2); the others are broadcast.
    let mut completes = ch.receive_request_complete().await?;
    let mut asks = ch.receive_ask_complete().await?;
    let clicks = ch.receive_click().await?;
    let shown = ch.receive_shown().await?;
    let hidden = ch.receive_hidden().await?;

    // The first call D-Bus-activates bentwired if it is not running.
    ch.show(false).await?;
    ch.speak("Hello from Rust!").await?;
    ch.play("Wave").await?;
    let spec = HashMap::from([
        ("heading", Variant::from("Rust example")),
        ("text", Variant::from("Coffee or tea?")),
        ("buttons", Variant::from(vec!["&Coffee", "&Tea"])),
    ]);
    let ask = ch.ask(spec).await?;

    // AskComplete comes before RequestComplete (B-ASK-4); a failed ask has none.
    while let Some(c) = completes.next().await {
        let a = c.args()?;
        if a.id == ask {
            if a.status != 0 {
                println!("ask ended with status {} {}", a.status, a.reason);
                break;
            }
            while let Some(s) = asks.next().await {
                let a = s.args()?;
                if a.id == ask {
                    println!("answer: {}", result_name(a.result));
                    break;
                }
            }
            break;
        }
    }

    println!("Listening for Click, Shown, Hidden (Ctrl+C to quit)");
    let clicks = clicks.map(|s| {
        s.args().map(|a| {
            format!(
                "Click {} {} {} {} {}",
                a.button, a.modifiers, a.x, a.y, a.from_tray
            )
        })
    });
    let shown = shown.map(|s| s.args().map(|a| format!("Shown {}", a.cause)));
    let hidden = hidden.map(|s| s.args().map(|a| format!("Hidden {}", a.cause)));
    let mut all = futures_util::stream::select(clicks, futures_util::stream::select(shown, hidden));
    while let Some(line) = all.next().await {
        println!("{}", line?);
    }
    Ok(())
}
