"""Reusable public metadata lookup. No account data or media downloads."""
import json
import re
import sys
if sys.platform == "linux":
    sys.path.insert(0, "/usr/lib/player888/python")
import yt_dlp

options = {
    "quiet": True,
    "no_warnings": True,
    "noplaylist": True,
    "format": "bestaudio/best",
    "socket_timeout": 8,
    # Keep HLS audio as an immediate fallback. The full CLI lookup is
    # still available for tracks that require additional player requests.
    "extractor_args": {"youtube": {
        "player_skip": ["js", "configs"],
        "skip": ["dash", "translated_subs"],
    }},
    "retries": 0,
    "extractor_retries": 0,
    "skip_download": True,
}
with yt_dlp.YoutubeDL(options) as client:
    for line in sys.stdin:
        video_id = line.strip()
        if not re.fullmatch(r"[a-zA-Z0-9_-]{11}", video_id):
            break
        try:
            data = client.extract_info(
                "https://www.youtube.com/watch?v=" + video_id, download=False
            )
            result = {
                "url": data["url"],
                "duration": data.get("duration"),
                "formats": [
                    {k: f.get(k) for k in ("url", "height", "fps", "protocol", "vcodec", "acodec", "has_drm")}
                    for f in data.get("formats", [])
                    if f.get("height") or f.get("protocol") in ("m3u8", "m3u8_native")
                ],
            }
        except Exception as error:
            message = str(error).lower()
            result = {"age": "confirm your age" in message, "verification": "not a bot" in message}
        print(json.dumps(result, separators=(",", ":")), flush=True)
