"""Reusable public metadata lookup. No account data or media downloads."""
import json
import re
import sys
import yt_dlp

options = {
    "quiet": True,
    "no_warnings": True,
    "noplaylist": True,
    "format": "bestaudio/best",
    "socket_timeout": 8,
    "retries": 1,
    "extractor_retries": 1,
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
                "formats": [
                    {k: f.get(k) for k in ("url", "height", "fps", "protocol", "vcodec", "acodec", "has_drm")}
                    for f in data.get("formats", [])
                    if f.get("height") and f.get("vcodec") != "none"
                ],
            }
        except Exception as error:
            result = {"age": "confirm your age" in str(error).lower()}
        print(json.dumps(result, separators=(",", ":")), flush=True)
