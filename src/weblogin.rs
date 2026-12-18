//! Sign in to Google in a real WebView2 window. No OAuth client, no cookie
//! exports, no DPAPI. The window watches the session cookies and closes itself
//! as soon as YouTube Music is signed in.
use super::*;
use serde_json::json;
use std::{cell::RefCell, rc::Rc, time::{Duration, Instant}};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    platform::{run_return::EventLoopExtRunReturn, windows::EventLoopBuilderExtWindows},
    window::WindowBuilder,
};
use wry::WebViewBuilder;

fn read_session(webview: &wry::WebView) -> Option<Value> {
    let cookies = webview.cookies().ok()?;
    let mut parts = Vec::new();
    let mut has_session = false;
    for c in cookies {
        let name = c.name().to_owned();
        let domain = c.domain().unwrap_or_default().to_owned();
        // Only YouTube cookies: mixing in google.com cookies can pick the wrong
        // __Secure-3PAPISID and YouTube then reports the session as expired.
        if domain == "youtube.com" || domain.ends_with(".youtube.com") {
            if name == "__Secure-3PAPISID" {
                has_session = true;
            }
            parts.push(format!("{}={}", name, c.value()));
        }
    }
    if has_session && !parts.is_empty() {
        // Put __Secure-3PAPISID first so the API always uses the YouTube one.
        if let Some(i) = parts.iter().position(|p| p.starts_with("__Secure-3PAPISID=")) {
            let sid = parts.remove(i);
            parts.insert(0, sid);
        }
        Some(json!({
            "cookie":parts.join("; "),
            "user-agent":"Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            "x-goog-authuser":"0"
        }))
    } else {
        None
    }
}

pub fn login_window() -> Result<Value, String> {
    // The sign-in runs on a worker thread, which Windows requires to opt in to.
    let mut builder = tao::event_loop::EventLoopBuilder::new();
    builder.with_any_thread(true);
    let mut event_loop = builder.build();
    let window = WindowBuilder::new()
        .with_title("Sign in to YouTube Music - 888Player")
        .with_inner_size(tao::dpi::LogicalSize::new(1000.0, 800.0))
        .build(&event_loop)
        .map_err(|e| e.to_string())?;
    let webview = WebViewBuilder::new()
        .with_incognito(true)
        .with_url("https://music.youtube.com/")
        .build(&window)
        .map_err(|e| {
            format!(
                "Cannot open the sign-in window: {e}. Install Microsoft Edge WebView2 Runtime and try again."
            )
        })?;
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    let ready = Rc::new(RefCell::new(None::<Instant>));
    let since = ready.clone();
    event_loop.run_return(move |event, _elwt, control_flow| {
        // Check twice a second so the window closes itself once signed in.
        *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(500));
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
            return;
        }
        if let Some(session) = read_session(&webview) {
            // Make sure we end up on YouTube Music so every session cookie is
            // set before we grab them.
            let url = webview.url().unwrap_or_default();
            if !url.contains("music.youtube.com") {
                let _ = webview.load_url("https://music.youtube.com/");
                *since.borrow_mut() = None;
                return;
            }
            let started = *since.borrow_mut().get_or_insert_with(Instant::now);
            if started.elapsed() >= Duration::from_millis(1200) {
                *out.borrow_mut() = Some(session);
                *control_flow = ControlFlow::Exit;
            }
        } else {
            *since.borrow_mut() = None;
        }
    });
    let taken = result.borrow_mut().take();
    taken.ok_or_else(|| {
        "Sign-in cancelled. Log in to YouTube Music in the window and wait for it to close by itself."
            .into()
    })
}

#[test]
#[ignore]
fn webview_build_smoke() {
    let mut builder = tao::event_loop::EventLoopBuilder::new();
    builder.with_any_thread(true);
    let el = builder.build();
    let w = WindowBuilder::new().build(&el).unwrap();
    let r = WebViewBuilder::new().with_url("https://music.youtube.com").build(&w);
    match r {
        Ok(_) => println!("webview creation OK"),
        Err(e) => panic!("webview creation FAILED: {e}"),
    }
}

/// A normal Last.fm browser session. No cookie extraction or API credentials.
pub fn lastfm_window() -> Result<(), String> {
    let mut event_loop = EventLoop::new();
    let window = WindowBuilder::new().with_title("Last.fm · 888Player")
        .with_inner_size(tao::dpi::LogicalSize::new(1080.,800.))
        .build(&event_loop).map_err(|e|e.to_string())?;
    let mut profile=wry::WebContext::new(Some(settings::location("LastFmWeb")));
    let _view=WebViewBuilder::with_web_context(&mut profile)
        .with_url("https://www.last.fm/login")
        .with_navigation_handler(|s|{
            url::Url::parse(&s).is_ok_and(|url|url.scheme()=="https" && url.host_str().is_some_and(|host|host=="last.fm" || host.ends_with(".last.fm")))
        })
        .build(&window).map_err(|e|e.to_string())?;
    event_loop.run_return(|event,_,control|{
        *control=ControlFlow::Wait;
        if matches!(event,Event::WindowEvent{event:WindowEvent::CloseRequested,..}){*control=ControlFlow::Exit;}
    });
    Ok(())
}
