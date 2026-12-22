"""Resolve a YouTube stream using only the app session supplied over stdin."""
import json
import sys
from http.cookiejar import Cookie

try:
    import yt_dlp
except ImportError:
    sys.exit(6)


def apply_session(jar, header):
    for pair in header.split(";"):
        name, sep, value = pair.strip().partition("=")
        if sep and name and value and not any(c in pair for c in "\r\n\t"):
            jar.set_cookie(Cookie(0, name, value, None, False, ".youtube.com",
                                  True, True, "/", True, True, None, True,
                                  None, None, {}))


def main():
    options = dict(quiet=True, no_warnings=True, noplaylist=True,
                   format="bestaudio/best", socket_timeout=12, retries=1,
                   extractor_retries=1, remote_components={"ejs:github"})
    try:
        with yt_dlp.YoutubeDL(options) as client:
            apply_session(client.cookiejar, sys.stdin.buffer.read().decode("utf-8"))
            info = client.extract_info(sys.argv[1], download=False)
            formats = [{k: f.get(k) for k in ("url", "height", "fps", "vcodec", "acodec", "has_drm", "protocol")}
                       for f in info.get("formats", [])]
            print(json.dumps({"url": info.get("url"), "formats": formats}))
    except Exception as exc:
        message = str(exc).lower()
        for code, terms in [(2, ("confirm your age", "age-restricted")),
                            (7, ("403",)), (5, ("sign in", "login required")),
                            (4, ("timed out", "connection", "resolve", "getaddrinfo")),
                            (3, ("format", "challenge", "javascript"))]:
            if any(term in message for term in terms):
                return code
        return 1


if __name__ == "__main__":
    sys.exit(main())
