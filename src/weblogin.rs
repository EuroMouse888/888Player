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

pub fn profile_dir(id:&str) -> Option<PathBuf> {
    if id.len()!=43 || !id.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'_'|b'-')) {return None}
    Some(settings::location("preferences.dat").parent()?.join("SignInWeb").join(id))
}
pub fn login_window(id:Option<&str>, restoring:bool) -> Result<Value, String> {
    let persistent=id.and_then(profile_dir);
    if restoring && !persistent.as_ref().is_some_and(|p|p.is_dir()) {return Err("Missing profile".into())}
    // The sign-in runs on a worker thread, which Windows requires to opt in to.
    let mut builder = tao::event_loop::EventLoopBuilder::new();
    builder.with_any_thread(true);
    let mut event_loop = builder.build();
    let window = WindowBuilder::new()
        .with_title("Sign in to YouTube Music - 888Player")
        .with_visible(!restoring)
        .with_inner_size(tao::dpi::LogicalSize::new(1000.0, 800.0))
        .build(&event_loop)
        .map_err(|e| e.to_string())?;
    let private=persistent.is_none();
    let mut profile = wry::WebContext::new(Some(persistent.unwrap_or_else(||settings::location("SignInWeb"))));
    let webview = WebViewBuilder::with_web_context(&mut profile)
        .with_incognito(private)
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
    let began=Instant::now();
    event_loop.run_return(move |event, _elwt, control_flow| {
        // Check twice a second so the window closes itself once signed in.
        *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(500));
        if restoring && began.elapsed()>Duration::from_secs(15) {
            *control_flow=ControlFlow::Exit;
            return;
        }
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
            if !url.starts_with("https://music.youtube.com/") {
                let _ = webview.load_url("https://music.youtube.com/");
                *since.borrow_mut() = None;
                return;
            }
            let started = *since.borrow_mut().get_or_insert_with(Instant::now);
            if started.elapsed() >= Duration::from_millis(if restoring {3000} else {1800}) {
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

pub fn playlist_cover(id: &str) -> Result<(), String> {
    web_action(id,None)
}
pub fn web_action(id: &str, rating:Option<bool>) -> Result<(), String> {
    use std::io::Read;
    use windows58::core::{Interface,HSTRING};
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_2;
    use wry::WebViewExtWindows;
    if rating.is_none() && !id.starts_with("PL") || !id.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'_'|b'-')) {
        return Err("Invalid playlist".into());
    }
    let mut session = String::new();
    std::io::stdin().take(65536).read_to_string(&mut session).map_err(|e|e.to_string())?;
    let mut profile=None;
    if rating.is_some() && session.starts_with('{'){
        let data:Value=serde_json::from_str(&session).map_err(|_|"Invalid session")?;
        profile=data["profile"].as_str().and_then(profile_dir).filter(|p|p.is_dir());
        session=data["cookie"].as_str().unwrap_or_default().to_owned();
    }
    if session.is_empty() || session.contains(['\n','\r','\0']) {return Err("Invalid session".into());}
    let mut builder=tao::event_loop::EventLoopBuilder::new();
    builder.with_any_thread(true);
    let mut events = builder.build();
    let window = WindowBuilder::new().with_title("888Player · Edit playlist cover on YouTube")
        .with_visible(rating.is_none())
        .with_inner_size(tao::dpi::LogicalSize::new(1150.,800.))
        .build(&events).map_err(|e|e.to_string())?;
    let mut context=profile.map(|path|wry::WebContext::new(Some(path)));
    let persistent=context.is_some();
    let mut web = match context.as_mut(){
        Some(ctx)=>WebViewBuilder::with_web_context(ctx),
        None=>WebViewBuilder::new().with_incognito(true),
    };
    if rating.is_some(){
        web=web.with_autoplay(false).with_initialization_script(include_str!("../tools/heart_pause.js"));
    }
    let view = web
        .with_navigation_handler(|s| s=="about:blank" || url::Url::parse(&s).is_ok_and(|u|
            u.scheme()=="https" && matches!(u.host_str(),Some("www.youtube.com"|"youtube.com"|"music.youtube.com"))))
        .with_new_window_req_handler(|_| false)
        .build(&window).map_err(|e|e.to_string())?;
    // Only the private WebView's YouTube cookie jar receives the active session.
    // The helper receives it over stdin, never through an argument or file.
    let load = || -> windows58::core::Result<()> {
        unsafe {
            let core: ICoreWebView2_2 = view.controller().CoreWebView2()?.cast()?;
            let manager = core.CookieManager()?;
            for entry in session.split(';') {
                let Some((name,value)) = entry.trim().split_once('=') else {continue};
                if name.is_empty() || name.starts_with("__Host-") {continue;}
                let c = manager.CreateCookie(&HSTRING::from(name),&HSTRING::from(value),
                    &HSTRING::from(".youtube.com"),&HSTRING::from("/"))?;
                c.SetIsSecure(true)?;
                c.SetIsHttpOnly(!matches!(name,"SAPISID"|"APISID"|"__Secure-3PAPISID"|"__Secure-1PAPISID"|"PREF"|"VISITOR_INFO1_LIVE"|"YSC"))?;
                manager.AddOrUpdateCookie(&c)?;
            }
        }
        Ok(())
    };
    if persistent {
        // Do not mix the cookies of two accounts or overwrite a newer login.
        let saved=read_session(&view).ok_or("Missing saved browser session")?;
        fn sid(s:&str)->Option<&str>{
            s.split(';').find_map(|c|c.trim().strip_prefix("__Secure-3PAPISID=")).filter(|s|!s.is_empty())
        }
        if sid(&session).is_none() || sid(&session)!=sid(saved["cookie"].as_str().unwrap_or_default()){
            return Err("Saved browser session differs".into());
        }
    }else{
        load().map_err(|e|e.to_string())?;
    }
    if let Some(on)=rating{
        let video=id;
        if video.len()!=11 || !video.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'_'|b'-')){return Err("Invalid video".into())}
        let url=format!("https://music.youtube.com/watch?v={video}");
        view.load_url(&url).map_err(|e|e.to_string())?;
        let started=Instant::now();
        let mut last=started;
        let script=include_str!("../tools/heart.js").replace("VIDEO_ID",video).replace("WANT_LIKE",if on{"true"}else{"false"});
        let (tx,rx)=std::sync::mpsc::channel();
        let mut done=false;
        let mut clicked=false;
        events.run_return(|_,_,control|{
            *control=ControlFlow::WaitUntil(Instant::now()+Duration::from_millis(200));
            for state in rx.try_iter(){
                done|=state=="\"done\"";
                clicked|=state=="\"pressed\"" || state=="\"confirming\"";
            }
            if started.elapsed()>Duration::from_secs(20) || done {
                *control=ControlFlow::Exit;return;
            }
            if last.elapsed()>Duration::from_millis(180){
                last=Instant::now();
                let out=tx.clone();
                let _=view.evaluate_script_with_callback(&script,move|s|{
                    let _=out.send(s);
                });
            }
        });
        if done{return Ok(())}
        if !clicked{return Err("Missing heart control".into())}
        return Err("Web rating failed".into())
    }
    view.load_url(&format!("https://www.youtube.com/playlist?list={id}")).map_err(|e|e.to_string())?;
    events.run_return(|event,_,control| {
        *control=ControlFlow::Wait;
        if matches!(event,Event::WindowEvent{event:WindowEvent::CloseRequested,..}){*control=ControlFlow::Exit;}
    });
    Ok(())
}
