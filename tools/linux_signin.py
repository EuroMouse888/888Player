"""Dedicated, ephemeral 888Player sign-in window. Run by the player only."""
import json
import os
import sys
from urllib.parse import urlsplit


def load_webkit():
    import gi
    for api in ("4.1", "6.0"):
        namespace = "WebKit2" if api == "4.1" else "WebKit"
        try:
            gi.require_version(namespace, api)
        except ValueError:
            continue
        gi.require_version("Gtk", "3.0" if api == "4.1" else "4.0")
        from gi.repository import GLib, Gtk
        if api == "4.1":
            from gi.repository import WebKit2 as WebKit
        else:
            from gi.repository import WebKit
        return GLib, Gtk, WebKit, api
    raise ImportError("WebKitGTK")


def music_origin(uri):
    url = urlsplit(uri or "")
    return url.scheme == "https" and url.netloc == "music.youtube.com"


def run(output, smoke=False):
    try:
        GLib, Gtk, WebKit, api = load_webkit()
    except (ImportError, ValueError):
        return 10
    loop = GLib.MainLoop()
    home = "https://music.youtube.com/"
    if api == "4.1":
        if not Gtk.init_check()[0]:
            return 11
        context = WebKit.WebContext.new_ephemeral()
        view = WebKit.WebView.new_with_context(context)
        manager = context.get_cookie_manager()
    else:
        if not Gtk.init_check():
            return 11
        network = WebKit.NetworkSession.new_ephemeral()
        view = WebKit.WebView(network_session=network)
        manager = network.get_cookie_manager()
    window = Gtk.Window(title="888Player · Google")
    window.set_default_size(960, 720)
    status = 12
    pending = False
    ready = None
    generation = 0
    recovered = False
    failure = None
    login = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F"

    def page_changed(_, event):
        nonlocal generation, ready, failure
        if event == WebKit.LoadEvent.STARTED:
            failure = None
        generation += 1
        ready = None

    def close(*_):
        loop.quit()
        return False

    def navigation(_, decision, kind):
        if kind == WebKit.PolicyDecisionType.NAVIGATION_ACTION:
            uri = decision.get_navigation_action().get_request().get_uri()
            url = urlsplit(uri)
            host = url.hostname or ""
            if uri == "about:blank":
                return False
            if url.scheme != "https" or not any(
                host == site or host.endswith("." + site)
                for site in ("google.com", "youtube.com", "googleusercontent.com")
            ):
                decision.ignore()
                return True
        return False

    def session_ready(jar, result, requested):
        nonlocal pending, ready, status
        pending = False
        if requested != generation or view.is_loading() or not music_origin(view.get_uri()):
            return
        try:
            cookies = jar.get_cookies_finish(result)
        except GLib.Error:
            return
        # Only the current login window's YouTube Music session, scoped to
        # the URL the player uses. No Firefox/Chromium profile is accessed.
        values = {c.get_name(): c.get_value() for c in cookies}
        if not values.get("__Secure-3PAPISID") or not values.get("__Secure-3PSID"):
            ready = None
            return
        if ready != values:
            ready = values
            return
        json.dump({"cookie": "; ".join(f"{k}={v}" for k, v in values.items()),
                   "user-agent": view.get_settings().get_user_agent() or "Mozilla/5.0",
                   "x-goog-authuser": "0"}, output)
        output.flush()
        status = 0
        loop.quit()

    def check():
        nonlocal pending, ready
        if view.is_loading() or not music_origin(view.get_uri()):
            ready = None
        elif not pending:
            pending = True
            manager.get_cookies(home, None, session_ready, generation)
        return True

    def failed(_, event, uri, error):
        nonlocal failure
        if "network" in error.domain.lower() and error.code == int(WebKit.NetworkError.CANCELLED):
            return True
        # A redirect can start another navigation before the failed load
        # emits FINISHED. Never replace that new page or resubmit a form.
        ticket = object()
        failure = ticket
        domain = error.domain.lower()
        category = next((k for k in ("tls", "resolver", "policy", "network", "soup", "io-error")
                         if k in domain), "webkit")
        def recover():
            nonlocal status, recovered
            if failure is not ticket:
                return False
            if not recovered and category != "tls":
                recovered = True
                view.load_uri(home if music_origin(uri) or ready or category == "policy" else login)
            else:
                if output is not None:
                    json.dump({"category":category,"code":int(error.code)},output)
                    output.flush()
                status = 13
                loop.quit()
            return False
        GLib.timeout_add(1800, recover)
        return True

    view.connect("decide-policy", navigation)
    view.connect("load-changed", page_changed)
    view.connect("load-failed", failed)
    if api == "4.1":
        window.add(view)
        window.connect("destroy", close)
        window.show_all()
    else:
        window.set_child(view)
        window.connect("close-request", close)
        window.present()
    if smoke:
        def finish(jar, result, *_):
            nonlocal status
            jar.get_cookies_finish(result)
            status = 0
            loop.quit()
        manager.get_cookies(home, None, finish, None)
        GLib.timeout_add_seconds(8, close)
    else:
        view.load_uri(login)
    GLib.timeout_add(900, check)
    loop.run()
    return status


if __name__ == "__main__":
    if sys.argv[1:] == ["--probe"]:
        load_webkit()
        sys.exit(0)
    if sys.argv[1:] == ["--smoke"]:
        sys.exit(run(None, smoke=True))
    if sys.argv[1:] != ["--player"] or sys.stdout.isatty():
        sys.exit(12)
    # Reserve the pipe to the parent for a single response, never diagnostics.
    with os.fdopen(os.dup(1), "w", encoding="utf-8") as output:
        os.dup2(2, 1)
        sys.exit(run(output))
