# 888Player for Windows x64

## First launch

Download **888Player.exe** or extract the Windows x64 ZIP to a writable folder and run the executable. Both downloads contain the same player. Rust is only needed to build from source.

On startup, 888Player checks the required tools and automatically installs missing components via WinGet and pip, accepting package and source agreements. Setup requires internet access for downloads and Windows may ask for permission. After installation the player verifies the tools and restarts. Recheck under **Customize → General → Playback tools**.

<details>
<summary>Runtime dependencies and troubleshooting</summary>

- FFmpeg and ffprobe handle audio, video, downloads and media inspection.
- yt-dlp and Deno resolve YouTube streams. Setup uses Python 3.11+ and installs yt-dlp and yt-dlp-ejs in a private environment if needed.
- WebView2 handles integrated sign-in. Setup installs curl via WinGet if Windows does not provide it.
- If WinGet is missing, install [App Installer](https://apps.microsoft.com/detail/9nblggh4nns1) and select **Retry**.

</details>

## Updates and local data

Saved accounts migrate automatically into `%LOCALAPPDATA%\888Player\profiles\<profile>\sessions.dat`, encrypted for your Windows user. Leave **Remember new sign-ins on this PC** and **Reconnect last account on startup** enabled. New remembered WebView2 sign-ins also retain an isolated local browser profile for renewal. Older private-window sessions may require one new sign-in. **Sign out** stops automatic login; **Forget** removes the saved entry and its associated browser profile.

Go to **Customize → Updates** to check manually or turn automatic installation off. New installations check shortly after launch and every six hours. Leave the repository set to `EuroMouse888/888Player`.

Settings, account data and caches live under `%LOCALAPPDATA%\888Player`. Keep that folder private. Downloads go to the location selected in **Customize → General**.

[Documentation and releases](https://github.com/EuroMouse888/888Player) · Copyright © 2026 EuroMouse888 · [GNU GPL v3.0](LICENSE)

## Playlist covers

Right-click a playlist card or its sidebar entry and choose **Edit YouTube playlist**. With a YouTube Music session, choose **Change cover in 888Player**. Edit the image on YouTube in the private window, save there and close the window to refresh. YouTube controls whether a playlist can have a custom cover. With OAuth, select a square JPEG or PNG directly.
