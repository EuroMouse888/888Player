"""Resolve a YouTube stream using only the app session supplied over stdin."""
import json
import sys
from http.cookiejar import Cookie
if sys.platform == "linux":
    sys.path.insert(0, "/usr/lib/player888/python")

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


def extract(client, link, header):
    client.cookiejar.clear()
    apply_session(client.cookiejar, header)
    try:
        info = client.extract_info(link, download=False)
        formats = [{k: f.get(k) for k in ("url", "height", "fps", "vcodec", "acodec", "has_drm", "protocol")}
                   for f in info.get("formats", [])]
        return {"url": info.get("url"), "duration": info.get("duration"), "formats": formats}
    finally:
        client.cookiejar.clear()


def main():
    options = dict(quiet=True, no_warnings=True, noplaylist=True,
                   format="bestaudio/best", socket_timeout=12, retries=1,
                   extractor_retries=1, remote_components={"ejs:github"},
                   extractor_args={"youtube": {"skip": ["translated_subs"]}})
    try:
        with yt_dlp.YoutubeDL(options) as client:
            if sys.argv[1] == "--worker":
                for line in sys.stdin.buffer:
                    link, header = json.loads(line)
                    result = extract(client, link, header)
                    del line, header
                    print(json.dumps(result, separators=(",", ":")), flush=True)
            else:
                print(json.dumps(extract(client,sys.argv[1],sys.stdin.buffer.read().decode("utf-8"))))
    except Exception as exc:
        message = str(exc).lower()
        for code, terms in [(8, ("not a bot",)),
                            (2, ("confirm your age", "age-restricted")),
                            (7, ("403",)), (5, ("sign in", "login required")),
                            (4, ("timed out", "connection", "resolve", "getaddrinfo")),
                            (3, ("format", "challenge", "javascript"))]:
            if any(term in message for term in terms):
                return code
        return 1


if __name__ == "__main__":
    sys.exit(main())
