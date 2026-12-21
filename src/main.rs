#![windows_subsystem = "windows"]

mod core;
mod games;
mod helper;
mod presence;
mod service;
mod sys;
mod updater;
mod webview_loader;
mod zt;

use serde_json::{json, Value};
use std::borrow::Cow;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Icon, ResizeDirection, UserAttentionType, WindowBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use wry::http::{header::CONTENT_TYPE, Request, Response};
use wry::WebViewBuilder;

use crate::core::{Core, UserError};

enum UserEvent {
    /// Run JavaScript in the page (replies and state pushes).
    Eval(String),
    /// Window controls from the page's own title bar.
    Window(String, String),
    Show,
    Quit,
    FriendsJoined(Vec<String>),
}

const ALLOWED_LINKS: &[&str] = &["https://github.com/zerotier/ZeroTierOne", "https://www.zerotier.com/"];

/// The window may only run Burrow's own scripts (no inline or injected ones) and only load its own
/// files, plus the Nunito font from Google Fonts. A second line of defense behind HTML escaping.
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline' https://fonts.googleapis.com; \
    font-src https://fonts.gstatic.com; img-src 'self' data:; connect-src 'none'; object-src 'none'; \
    base-uri 'none'; form-action 'none'; frame-src 'none'";

fn asset(path: &str) -> Option<(&'static [u8], &'static str)> {
    match path {
        "/" | "/index.html" => Some((include_bytes!("../ui/index.html"), "text/html; charset=utf-8")),
        "/app.css" => Some((include_bytes!("../ui/app.css"), "text/css; charset=utf-8")),
        "/app.js" => Some((include_bytes!("../ui/app.js"), "text/javascript; charset=utf-8")),
        "/theme.js" => Some((include_bytes!("../ui/theme.js"), "text/javascript; charset=utf-8")),
        _ => None,
    }
}

fn js_call(msg: &Value) -> String {
    format!("window.__burrow && window.__burrow({msg})")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--helper") {
        std::process::exit(helper::run(&args[1..]) as i32);
    }
    if args.first().map(String::as_str) == Some("--cleanup") {
        core::run_cleanup(&args[1..]);
        return;
    }
    if args.first().map(String::as_str) == Some("--service") {
        service::run();
        return;
    }
    updater::cleanup();
    // Right after an update the old copy may still be closing: give it a few seconds.
    let patience = if args.iter().any(|a| a == "--updated") { 40 } else { 1 };
    let mut claimed = false;
    for i in 0..patience {
        if sys::claim_single_instance() {
            claimed = true;
            break;
        }
        if i + 1 < patience {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    if !claimed {
        sys::bring_existing_to_front();
        return;
    }
    let start_hidden = args.iter().any(|a| a == "--minimized");

    let core = Arc::new(Mutex::new(Core::new()));
    let dark = core.lock().map(|c| c.s.profile.is_dark()).unwrap_or(false);

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let icon_px = sys::bunny_rgba(64);
    let window = WindowBuilder::new()
        .with_title(sys::WINDOW_TITLE)
        .with_inner_size(LogicalSize::new(1040.0, 720.0))
        .with_min_inner_size(LogicalSize::new(420.0, 560.0))
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_visible(!start_hidden)
        .with_window_icon(Icon::from_rgba(icon_px.clone(), 64, 64).ok())
        .build(&event_loop)
        .expect("window");
    round_corners(window.hwnd());

    let ipc_proxy = proxy.clone();
    let ipc_core = core.clone();
    let bg = if dark { (0x1E, 0x1A, 0x2B, 255) } else { (255, 255, 255, 255) };
    let webview = WebViewBuilder::new()
        .with_custom_protocol("burrow".into(), move |_id, req: Request<Vec<u8>>| {
            match asset(req.uri().path()) {
                Some((bytes, mime)) => Response::builder().header(CONTENT_TYPE, mime).header("Content-Security-Policy", CSP).body(Cow::Borrowed(bytes)),
                None => Response::builder().status(404).body(Cow::Borrowed(&b""[..])),
            }
            .expect("response")
        })
        .with_url(if dark { "burrow://localhost/index.html?theme=dark" } else { "burrow://localhost/index.html?theme=light" })
        .with_background_color(bg)
        .with_devtools(cfg!(debug_assertions))
        .with_navigation_handler(|url| url.starts_with("burrow://") || url.starts_with("http://burrow.localhost"))
        .with_new_window_req_handler(|_| false)
        .with_ipc_handler(move |req: Request<String>| on_ipc(req.body(), &ipc_core, &ipc_proxy))
        .build(&window)
        .expect("webview");

    start_ticker(core.clone(), proxy.clone());

    // Look for updates shortly after launch, then every 6 hours.
    let (uc, up) = (core.clone(), proxy.clone());
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(4));
        loop {
            updater::check();
            force_push(&uc, &up);
            std::thread::sleep(Duration::from_secs(6 * 60 * 60));
        }
    });

    let menu_proxy = proxy.clone();
    let tray_proxy = proxy.clone();
    let mut tray = None;
    let open_item = MenuItem::new("Open Burrow", true, None);
    let quit_item = MenuItem::new("Quit", true, None);
    let (open_id, quit_id) = (open_item.id().clone(), quit_item.id().clone());
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        let _ = menu_proxy.send_event(if e.id == quit_id { UserEvent::Quit } else if e.id == open_id { UserEvent::Show } else { return });
    }));
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            let _ = tray_proxy.send_event(UserEvent::Show);
        }
    }));

    let mut told_about_tray = false;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {
                let menu = Menu::new();
                let _ = menu.append_items(&[&open_item, &quit_item]);
                tray = TrayIconBuilder::new()
                    .with_tooltip("Burrow")
                    .with_menu(Box::new(menu))
                    .with_icon(tray_icon::Icon::from_rgba(sys::bunny_rgba(32), 32, 32).expect("tray icon"))
                    .build()
                    .ok();
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                close_or_hide(&window, &core, &mut told_about_tray, control_flow);
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                let _ = webview.evaluate_script(&js_call(&json!({ "event": "win", "maximized": window.is_maximized() })));
            }
            Event::UserEvent(UserEvent::Eval(script)) => {
                let _ = webview.evaluate_script(&script);
            }
            Event::UserEvent(UserEvent::Window(cmd, arg)) => match cmd.as_str() {
                "drag" => {
                    let _ = window.drag_window();
                }
                "resize" => {
                    if let Some(dir) = resize_dir(&arg) {
                        let _ = window.drag_resize_window(dir);
                    }
                }
                "minimize" => window.set_minimized(true),
                "maximize" => window.set_maximized(!window.is_maximized()),
                "close" => close_or_hide(&window, &core, &mut told_about_tray, control_flow),
                _ => {}
            },
            Event::UserEvent(UserEvent::Show) => {
                window.set_visible(true);
                window.set_minimized(false);
                window.set_focus();
            }
            Event::UserEvent(UserEvent::Quit) => {
                tray.take();
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::FriendsJoined(names)) => {
                let notify = core.lock().map(|c| c.s.profile.notify).unwrap_or(false);
                if notify && !(window.is_visible() && window.is_focused()) {
                    window.request_user_attention(Some(UserAttentionType::Informational));
                    if let Some(t) = &tray {
                        let _ = t.set_tooltip(Some(format!("Burrow: {} hopped in!", names.join(", "))));
                    }
                }
            }
            _ => {}
        }
    });
}

/// Windows 11: give the borderless window the same rounded corners as normal windows.
fn round_corners(hwnd: isize) {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
    let pref = DWMWCP_ROUND;
    unsafe {
        DwmSetWindowAttribute(
            hwnd as _,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

fn resize_dir(s: &str) -> Option<ResizeDirection> {
    Some(match s {
        "n" => ResizeDirection::North,
        "s" => ResizeDirection::South,
        "e" => ResizeDirection::East,
        "w" => ResizeDirection::West,
        "ne" => ResizeDirection::NorthEast,
        "nw" => ResizeDirection::NorthWest,
        "se" => ResizeDirection::SouthEast,
        "sw" => ResizeDirection::SouthWest,
        _ => return None,
    })
}

/// While in a room, closing keeps Burrow in the tray so friends can still find you.
fn close_or_hide(window: &tao::window::Window, core: &Arc<Mutex<Core>>, told: &mut bool, flow: &mut ControlFlow) {
    let in_room = core.lock().map(|c| c.in_room()).unwrap_or(false);
    if in_room {
        window.set_visible(false);
        if !*told {
            *told = true;
        }
    } else {
        *flow = ControlFlow::Exit;
    }
}

/// Background loop: refresh from the engine every 1.5 s and push the state when it changes.
fn start_ticker(core: Arc<Mutex<Core>>, proxy: EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || loop {
        push_state(&core, &proxy, true);
        std::thread::sleep(Duration::from_millis(1500));
    });
}

static LAST_STATE: Mutex<String> = Mutex::new(String::new());

fn push_state(core: &Arc<Mutex<Core>>, proxy: &EventLoopProxy<UserEvent>, tick: bool) {
    let (mut state, joined) = {
        let Ok(mut c) = core.lock() else { return };
        if tick {
            c.tick();
        }
        (c.snapshot(), std::mem::take(&mut c.new_friends))
    };
    state["update"] = updater::snapshot();
    if !joined.is_empty() {
        let _ = proxy.send_event(UserEvent::FriendsJoined(joined));
    }
    let text = state.to_string();
    if let Ok(mut last) = LAST_STATE.lock() {
        if *last == text {
            return;
        }
        *last = text;
    }
    let _ = proxy.send_event(UserEvent::Eval(js_call(&json!({ "event": "state", "data": state }))));
}

fn force_push(core: &Arc<Mutex<Core>>, proxy: &EventLoopProxy<UserEvent>) {
    if let Ok(mut last) = LAST_STATE.lock() {
        last.clear();
    }
    push_state(core, proxy, false);
}

fn on_ipc(body: &str, core: &Arc<Mutex<Core>>, proxy: &EventLoopProxy<UserEvent>) {
    let Ok(msg) = serde_json::from_str::<Value>(body) else { return };
    let id = msg["id"].as_i64().unwrap_or(0);
    let cmd = msg["cmd"].as_str().unwrap_or("").to_string();
    let args = msg["args"].clone();

    match cmd.as_str() {
        "drag" | "resize" | "minimize" | "maximize" | "close" => {
            let arg = args["dir"].as_str().unwrap_or("").to_string();
            let _ = proxy.send_event(UserEvent::Window(cmd, arg));
            return;
        }
        "ready" => {
            force_push(core, proxy);
            return;
        }
        "openLink" => {
            let url = args["url"].as_str().unwrap_or("");
            if ALLOWED_LINKS.iter().any(|l| url.starts_with(l)) {
                sys::open_url(url);
            }
            return;
        }
        _ => {}
    }

    // Everything else may touch the network engine, so it runs off the UI thread.
    let core = core.clone();
    let proxy = proxy.clone();
    std::thread::spawn(move || {
        let result: Result<(), UserError> = match cmd.as_str() {
            "setupEngine" => {
                // Keep the busy text flowing to the page while this runs.
                let (c2, p2) = (core.clone(), proxy.clone());
                let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let d2 = done.clone();
                std::thread::spawn(move || {
                    while !d2.load(std::sync::atomic::Ordering::Relaxed) {
                        push_state(&c2, &p2, false);
                        std::thread::sleep(Duration::from_millis(300));
                    }
                });
                let r = core::setup_engine(&core);
                done.store(true, std::sync::atomic::Ordering::Relaxed);
                r
            }
            "fixNetwork" => core::fix_network(&core),
            "refreshHelper" => core::refresh_helper(&core),
            "uninstall" => {
                let (c2, p2) = (core.clone(), proxy.clone());
                let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let d2 = done.clone();
                std::thread::spawn(move || {
                    while !d2.load(std::sync::atomic::Ordering::Relaxed) {
                        push_state(&c2, &p2, false);
                        std::thread::sleep(Duration::from_millis(300));
                    }
                });
                let r = core::uninstall(&core, args["engine"].as_bool() == Some(true), args["exe"].as_bool() != Some(false));
                done.store(true, std::sync::atomic::Ordering::Relaxed);
                if r.is_ok() {
                    let _ = proxy.send_event(UserEvent::Quit);
                }
                r
            }
            "checkUpdate" => {
                updater::check();
                Ok(())
            }
            "installUpdate" => {
                force_push(&core, &proxy);
                match updater::install() {
                    Ok(()) => {
                        let _ = proxy.send_event(UserEvent::Quit);
                        Ok(())
                    }
                    Err(e) => Err(UserError(e)),
                }
            }
            _ => match core.lock() {
                Ok(mut c) => match cmd.as_str() {
                    "saveProfile" => c.save_profile(&args),
                    "setTheme" => {
                        c.set_theme(args["theme"].as_str().unwrap_or("system"));
                        Ok(())
                    }
                    "createRoom" => c.create_room(),
                    "joinRoom" => c.join_room(args["code"].as_str().unwrap_or("")),
                    "openRoom" => c.open_room(args["id"].as_str().unwrap_or("")),
                    "leaveRoom" => {
                        c.leave();
                        Ok(())
                    }
                    "renameRoom" => c.rename_room(args["id"].as_str().unwrap_or(""), args["name"].as_str().unwrap_or("")),
                    "letIn" => c.let_in(args["id"].as_str().unwrap_or(""), args["node"].as_str().unwrap_or("")),
                    "removeMember" => c.remove_member(args["id"].as_str().unwrap_or(""), args["node"].as_str().unwrap_or("")),
                    "setAskFirst" => c.set_ask_first(args["id"].as_str().unwrap_or(""), args["on"].as_bool().unwrap_or(false)),
                    "forgetRoom" => {
                        c.forget_room(args["id"].as_str().unwrap_or(""));
                        Ok(())
                    }
                    _ => Err(UserError("Burrow didn't understand that.".into())),
                },
                Err(_) => Err(UserError("Burrow got confused. Please restart it.".into())),
            },
        };
        let reply = match result {
            Ok(()) => json!({ "id": id, "ok": true }),
            Err(UserError(e)) => json!({ "id": id, "ok": false, "error": e }),
        };
        force_push(&core, &proxy);
        let _ = proxy.send_event(UserEvent::Eval(js_call(&reply)));
    });
}
