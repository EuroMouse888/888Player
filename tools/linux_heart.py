def heart(pause, script):
    GLib, Gtk, WebKit, api = load_webkit()
    from gi.repository import Soup
    _, video, mode = sys.argv[1:]
    script = script.replace("VIDEO_ID", video).replace("WANT_LIKE", "true" if mode == "on" else "false")
    loop = GLib.MainLoop()
    if api == "4.1":
        if not Gtk.init_check()[0]:
            sys.exit(1)
        context = WebKit.WebContext.new_ephemeral()
        view = WebKit.WebView.new_with_context(context)
        jar = context.get_cookie_manager()
    else:
        if not Gtk.init_check():
            sys.exit(1)
        network = WebKit.NetworkSession.new_ephemeral()
        view = WebKit.WebView(network_session=network)
        jar = network.get_cookie_manager()
    # YouTube Music omits desktop rating controls in an unallocated view.
    # Keep the widget alive until the operation finishes, without taking focus.
    if api == "4.1":
        window = Gtk.OffscreenWindow()
        window.set_default_size(1200, 780)
        window.add(view)
        window.show_all()
    else:
        view.set_size_request(1200, 780)
        view.allocate(1200, 780, -1, None)
    view.set_is_muted(True)
    view.get_settings().set_media_playback_requires_user_gesture(True)
    view.get_user_content_manager().add_script(WebKit.UserScript.new(
        pause, WebKit.UserContentInjectedFrames.ALL_FRAMES, WebKit.UserScriptInjectionTime.START, None, None))
    done = False

    def navigate(_, decision, kind):
        if kind != WebKit.PolicyDecisionType.NAVIGATION_ACTION:
            return False
        uri = decision.get_navigation_action().get_request().get_uri()
        if uri != "about:blank" and not music_origin(uri):
            decision.ignore()
            return True
        return False

    def checked(web, result, *_):
        nonlocal done
        try:
            if web.evaluate_javascript_finish(result).to_string() == "done":
                done = True
                loop.quit()
        except GLib.Error:
            pass

    def check():
        if music_origin(view.get_uri()):
            view.evaluate_javascript(script, -1, None, None, None, checked, None)
        return True

    def added(manager, result, *_):
        nonlocal pending
        if not manager.add_cookie_finish(result):
            loop.quit()
            return
        pending -= 1
        if pending == 0:
            view.load_uri("https://music.youtube.com/watch?v=" + video)
            GLib.timeout_add(400, check)

    view.connect("decide-policy", navigate)
    pending = 0
    for pair in sys.stdin.read(65536).split(";"):
        name, sep, value = pair.strip().partition("=")
        if not sep or not name or name.startswith("__Host-"):
            continue
        cookie = Soup.Cookie.new(name, value, ".youtube.com", "/", -1)
        cookie.set_secure(True)
        cookie.set_http_only(name not in ("SAPISID", "APISID", "__Secure-3PAPISID", "__Secure-1PAPISID", "PREF", "VISITOR_INFO1_LIVE", "YSC"))
        pending += 1
        jar.add_cookie(cookie, None, added, None)
    GLib.timeout_add_seconds(65, loop.quit)
    loop.run()
    sys.exit(0 if done else 1)
