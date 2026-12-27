<p align="center">
  <img src="assets/icons/app.png" width="82" alt="">
</p>
<h1 align="center">888Player</h1>
<p align="center">A customizable YouTube Music player for Windows and Linux.</p>
<p align="center">
  <a href="https://github.com/EuroMouse888/888Player/releases/latest/download/888Player.exe"><strong>Download for Windows x64</strong></a>
  · <a href="https://github.com/EuroMouse888/888Player/releases/latest">ZIP &amp; release notes</a>
  · <a href="#themes">Themes</a>
  · <a href="#first-launch">Setup</a>
</p>

<p align="center">
  <a href="#find-music">Discover</a> · <a href="#queue-and-playlists">Playlists</a> · <a href="#sound-and-video">Sound &amp; video</a> · <a href="#make-it-yours">Customization</a> · <a href="#lyrics-and-song-details">Lyrics</a> · <a href="#lastfm-and-local-history">Last.fm</a> · <a href="#accounts-and-privacy">Accounts</a>
</p>

**888Player** plays YouTube Music and local tracks on Windows and Linux. Search for a song, build a queue and keep its video beside your library. You can change the look of the player while the music continues.

**First time here?** [Download the player](https://github.com/EuroMouse888/888Player/releases/latest/download/888Player.exe), run the [playback tools check](#first-launch), then paste a YouTube link into the search bar. Right-click a song for more actions.

## New in 1.1.3

- The heart checks YouTube Music's Liked songs and can repair a video like missing from the playlist. The selected song can be paused or playing.
- Search results appear as the first page loads. Rapid skips prioritize the last track selected.

## New in 1.1.1

- Automatic reconnection validates the last active account before syncing playlists and likes. Signing out or disabling reconnection still prevents automatic login.
- Likes are checked against YouTube Music's Liked songs or the Google account's video rating before the heart changes.

## New in 1.1.0

- The heart button syncs with YouTube’s **Liked songs** when you sign in and whenever you open the list. Rating changes appear after YouTube confirms them.

- With **Reconnect last account on startup** enabled, 888Player activates the last saved account before you can open a private playlist or rate a song. This also applies after restarting the computer or updating the player.
- Signing out or disabling automatic reconnection keeps the account disconnected. If Google revokes access, sign in again.

## New in 1.0.9

- [Linux x64 installation and dependencies](docs/LINUX.md). Download the `.deb` from [Releases](https://github.com/EuroMouse888/888Player/releases/latest).
- Remembered YouTube Music accounts now save updated authentication cookies received during use. A changed account menu no longer automatically triggers a sign-in prompt. Revoked or expired sessions may require signing in again.

## New in 1.0.8

- Choose **Español** or **English** in **Customize → General → Interface language**. The change applies immediately and is saved on this PC.
- Faster playback for uncached songs. The player starts with a small audio packet and fills its buffer while playing. When a direct stream fails, it can reuse an audio-only HLS stream from the same lookup.
- With preloading enabled, hovering over a cover on Home or Explore can prepare the song before you click.

## New in 1.0.7

- Click a song cover or press Play once. If a direct stream fails, the player tries another format when available and can stream through yt-dlp automatically.
- The player prepares likely selections in the background and buffers more audio to handle network interruptions.
- Saved accounts reconnect on startup when enabled. Signing out leaves the account saved but inactive. Use **Forget** to remove it from the list.
- Startup checks now include curl and verify that the Python playback tools work in the same isolated environment used by the player.

## New in 1.0.6

- Drag video anywhere on the desktop with one Windows taskbar entry for the player.
- Like the current YouTube track from the heart next to Repeat. Video and crossfade now have icons.
- Remembered accounts retry playlist loading after temporary connection failures.

## New in 1.0.5

- Repeat handles mismatched track durations and playback errors near the end of a song.
- Video now plays inside the main window. Drag the title bar to move it or the bottom-right corner to resize it.
- Import song metadata and play counts from JSON with **Settings → General → Load cache**.

## New in 1.0.4

Remembered accounts now reopen from the encrypted Windows profile after restarts and updates, even when YouTube Music is temporarily unreachable. Expired or revoked credentials still require a new sign-in.

## New in 1.0.3

- **Artist channels** — Click an artist card to open their channel. Use **Search this channel** to filter songs and videos as they load. Drag the divider between collections and tracks to resize both sections. The player remembers the split.
- **Song details** — See upload date, views, likes, comments, channel and subscriber count when available. Choose **Check Return YouTube Dislike** to send the video ID to that service for an unofficial estimate.

- **Sharper artwork backgrounds** use the highest available YouTube thumbnail tier or a higher-resolution album cover. Local artwork keeps its native resolution up to the graphics device limit.
- **Dynamic window title** shows the current song followed by your custom player name. In **Customize → Window**, enable **Show current song before window title** and apply your changes.
- **Search YouTube** by song, channel, playlist or album. Choose a category beside the search box and press **Enter**.
- **Search Playlists** below **+ New YT playlist** filters your own library as you type. Click it again to clear the filter.
- **Pin favorites** by right-clicking a sidebar playlist and choosing **Pin playlist**. Starred playlists stay at the top after restarting. Choose **Unpin playlist** to restore the original order.

## What 888Player adds to YouTube Music on Windows

### Sound and playback

- **Five-band equalizer** — Tune frequencies from 60 Hz to 12 kHz or start with Bass, Voice, Bright or Flat.
- **Adjustable crossfade** — Choose how long two songs overlap and switch the fade on or off from the player.
- **Track preloading** — Prepare both the previous and next track so you can skip in either direction.
- **Local playback** — Play files from your PC without uploading them to your YouTube Music library.
- **MP3 and MP4 export** — Save media you have permission to download as regular files in a folder you choose.

### Library and discovery

- **Sidebar playlist search** — Filter your playlists as you type without leaving the current track list.
- **Pinned playlists** — Keep favorites above the rest of the sidebar across restarts.
- **Unheard-only radio** — Filter out songs already recorded in your available play history.
- **Playlist editing shortcuts** — Reorder tracks without reloading the page and upload a square cover directly with an eligible OAuth account.

### Window, video and themes

- **Floating video** — Move and resize video anywhere on the desktop and set its resolution and frame rate.
- **Custom desktop layout** — Resize panels, adjust window opacity and keep the player on top of other apps.
- **Now-playing title** — Show the current song beside your own app name in the Windows title bar.
- **Theme editor** — Choose from nine presets or customize the default look, change fonts, row spacing, button shapes, images and slider styles, then export your design.
- **Animated backgrounds and stickers** — Layer GIFs, gradients and movable artwork, and choose which stickers appear on top.
- **Full-window cover art** — Fade between high-resolution covers or local video frames, crop padded edges and save tint and opacity per theme.

### Lyrics, metadata and listening history

- **Lyrics timing** — Correct the offset of timed lyrics and use video captions when lyrics are unavailable.
- **Local metadata edits** — Correct song, artist and album names for your own library. Export or import the saved corrections.
- **Last.fm integration** — Scrobble plays, share Now Playing independently, retry queued submissions and import past listens.
- **Local play logs** — Choose when a play counts, whether to include file paths or video IDs, and where to store logs and JSON caches.

### Windows and privacy

- **Recording privacy** — Hide your account name on the main screen before sharing it.
- **Portable app updates** — Keep encrypted preferences under your Windows account when the executable moves. Choose manual or automatic updates.

### Performance during video playback

With **video playing and an animated GIF theme active**, Task Manager showed **368.1 MiB of RAM**, **7.8% CPU** and **11% GPU** for 888Player. This is one snapshot. Usage varies with hardware, video resolution and theme.

![Windows Task Manager showing 888Player using 368.1 MiB of RAM, 7.8% CPU and 11% GPU](assets/4.png)

## Find music

| Where | What to try |
| --- | --- |
| Home | Browse shelves of songs and playlists. Use **Play all** to append a shelf and start at its first song. |
| Search | Choose **All**, **Songs**, **Channels**, **Playlists** or **Albums** and press **Enter**. Try a video, channel or playlist link with **Open URL**. |
| Explore | Browse recommendations and use the filters to narrow the results. Open a channel to see its uploads and playlists. |
| Liked | Sign in to browse liked songs. Right-click a track to like it, dislike it or remove a rating. |
| Radio | Right-click a YouTube song and choose **Start radio**. The seed plays first. Turn on **Discovery: only unheard songs** to filter the rest using available play counts. |
| Suggestions | Browse suggested songs separately from the original playlist. Add one or choose **Add all to queue**. |

## Queue and playlists

**Queue** controls this listening session. **Playlists** edits your YouTube library. Dragging a song in the queue leaves the source playlist alone.

1. Choose a song to play it. Use the add button to append another song or right-click **Play next** to put it immediately after the current track.
2. Open **Queue** and drag a row to its new position. Drag near the top or bottom to scroll. Moving the playing song keeps it playing.
3. Remove individual entries or clear the queue to stop playback. Duplicate entries can be moved independently.

### Edit a YouTube playlist

Sign in, open **Playlists** and right-click a playlist card or its sidebar entry. Choose **Edit YouTube playlist**. YouTube decides which playlists your account can edit.

| Task | How |
| --- | --- |
| Create | Choose **New YT playlist** to create a private playlist. You can also start from a song’s **Save to playlist** menu. |
| Add or remove | Right-click a song to save it to an existing playlist. Use **Remove** inside an editable playlist to remove that entry. |
| Reorder | Let the playlist finish loading. Drag a song to its new position. Rows slide into place immediately. If YouTube rejects the change, the previous order returns without reloading the playlist. |
| Rename | Edit the name and choose **Save to YouTube**. |
| Replace the description | Enable **Replace description** first. An empty replacement clears it. Leave it unchecked to preserve the existing text. |
| Change visibility | The editor reads the current setting. Choose **Public**, **Unlisted** or **Private**. If the lookup fails, use **Retry** before changing visibility. |
| Change the cover | With a YouTube Music session, choose **Change cover in 888Player**. Save in the private YouTube window and close it to refresh. With OAuth, select a square JPEG or PNG directly. YouTube must allow custom covers for the channel. |

## Sound and video

- **Playback** — Play, pause, skip, seek with the progress slider, adjust volume, shuffle and cycle repeat modes. Press **Space** to play or pause when you are outside a text field.
- **Equalizer** — Open **EQ** and choose Flat, Bass, Voice or Bright. Fine-tune the 60 Hz, 250 Hz, 1 kHz, 4 kHz and 12 kHz bands.
- **Transitions** — Enable preloading for neighboring tracks. Turn on audio crossfade and set its duration to overlap the end of one song with the beginning of the next.
- **Video** — Show or hide the video panel, move it, resize it and choose the playback resolution.
- **Windows integration** — Enable Windows media controls and Now Playing to control playback outside the app.
- **Downloads** — For media you have permission to save, choose **Download MP3** or **Download MP4** from the song menu. Set the destination in **Customize → General**. You can cancel an active download.

## Make it yours

Start with a [built-in theme](#themes), then open **Customize**. Try changing the buttons and typography first, or rebuild the whole layout.

| Area | Controls |
| --- | --- |
| Window and layout | Change window dimensions, transparency, always-on-top behavior, title bar and panel sizes. Drag panel dividers to adjust the available space. |
| Background | Pick a color, gradient, image or animated background. Adjust the insets to change where the artwork starts and ends. |
| Text | Each built-in theme has a Windows typeface. Load your own font and change sizes for headings, lists, controls and settings. |
| Buttons and panels | Change shapes, corner rounding, borders, custom images, colors, active states and animated effects. |
| Library | Adjust row height, text backgrounds, playlist presentation, recommendation count and the appearance of selected tracks. |
| Widgets | Style the search field, progress and volume sliders, including tracks, thumbs and selection colors. |
| Stickers | Add artwork as overlays, show or hide stickers and change their stacking order with **Up** and **Down**. |
| Video | Customize the floating player’s position, size, background, title and bar colors. |
| Theme files | Create a theme, load or export a theme file, apply and save changes, or reset the selected theme to its defaults. |

### Use current artwork as background

Enable **Use current artwork as background** to let each song supply the background. The player loads the YouTube thumbnail or a frame from local media, crops padded edges and fills the window while preserving the aspect ratio. The previous image fades into the next one.

Adjust **Tint** and **Opacity** for each theme separately. A darker tint helps keep light text readable over bright covers.

## Lyrics and song details

- Choose **View lyrics** from the song menu. **Follow** scrolls with the current line when timestamps are available. Click a timed line to seek or adjust **Offset** to correct synchronization. Captions provide a fallback.
- Open **Song details** to review and edit the track, artist and album. **Save metadata** stores your corrections in the song cache. These edits do not rename someone else’s YouTube upload.
- Use **Load cache** or **Export cache** to move saved metadata between setups.

## Last.fm and local history

Open **Last.fm** to connect your account. The web sign-in window is separate from API scrobbling. For scrobbling, enter your API key and secret, connect in the browser and confirm authorization in the player.

| Save | Local folder | Last.fm |
| --- | --- | --- |
| Play history | **Log plays** writes a local listening history. | **Scrobble** submits eligible plays. |
| Metadata | **JSON cache** stores track information locally. | **888Player Last.fm cache** keeps metadata used by the integration. |

Each checkbox is independent. Turning one off keeps existing files. Choose a folder, restore the default location or open it in Explorer.

- By default a play counts after half the track or four minutes, whichever comes first. Tracks of 30 seconds or less are skipped. Local logging can instead start immediately.
- Include the video ID or local path in local logs if desired. Toggle **Show Now Playing on Last.fm** independently.
- Send queued scrobbles, import Last.fm history into the local log, cancel an import or copy missing cache entries into the local folder. Unlink the account when needed.

## Accounts and privacy

Open **Google account** to sign in through the dedicated Windows YouTube Music window or use [Desktop OAuth](docs/LINUX.md#google-account) on either platform. Remembered Windows web sign-ins retain a separate WebView2 profile for renewal. Turning off **Remember new sign-ins** uses an incognito window for new web logins. Treat session exports like passwords.

Version 1.0.9 migrates saved accounts into encrypted `sessions.dat` alongside the preferences file. Keep the data directory when replacing the executable. Google can still revoke or expire sign-ins.

1. **Remember new sign-ins on this PC** defaults to on for new profiles. Older profiles with no saved accounts and both options off get both defaults once. You can turn them off again. Enable it before signing in to keep the account.
2. Leave **Reconnect last account on startup** enabled to resume automatically after updates. A revoked or expired session may require a new sign-in.
3. Switch between saved accounts, refresh playlists, open liked videos, sign out or use **Forget** to remove a saved entry. Use **Hide account name on main screen** before recording a showcase.

On Windows the player uses an encrypted preferences file under the current user’s local application data. Starting with 1.0.2 the selected profile stays the same when the executable moves. The first launch prefers the profile for the current executable, then the most recently modified previous profile.

## Themes

The default theme is **Obsidan**. Your custom font overrides the preset. The player falls back to its standard font if the Windows typeface is unavailable.

| Theme | Typeface | Theme | Typeface |
| --- | --- | --- | --- |
| Obsidan | Segoe UI Semibold | Frutiger Aero | Trebuchet MS |
| White | Segoe UI | Mirage | Georgia |
| Fjord | Calibri | Orbit | Bahnschrift |
| Carbon | Arial Bold | Merlot | Palatino Linotype |
| Blueprint | Consolas | Matcha | Candara |

Choose from nine presets. Fjord, Frutiger Aero, Mirage and Orbit include animated backgrounds.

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

Downloaded updates install when you close the player. Go to **Customize → Updates** to check manually or turn automatic installation off. New installations check shortly after launch and every six hours. Leave the repository set to `EuroMouse888/888Player`.

Settings, account data and caches live under `%LOCALAPPDATA%\888Player`. Keep that folder private. Downloads go to the location selected in **Customize → General**.

## Build from source

Install stable Rust with the MSVC toolchain, Visual Studio C++ Build Tools, the Windows SDK and FFmpeg. Run from the repository root in PowerShell.

```powershell
cargo test --locked --features distribution
cargo build --locked --release --features distribution
```

The executable is written to `target/release/888Player.exe`. See [Releasing a version](docs/RELEASING.md) for the GitHub Actions workflow.

[EuroMouse888](https://github.com/EuroMouse888) · Copyright © 2026 EuroMouse888 · [GNU GPL v3.0](LICENSE)
