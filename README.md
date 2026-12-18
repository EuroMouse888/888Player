<p align="center">
  <img src="assets/icons/app.png" width="82" alt="">
</p>
<h1 align="center">888Player</h1>
<p align="center">A customizable YouTube Music player for Windows 10 and 11.</p>
<p align="center">
  <a href="https://github.com/EuroMouse888/888Player/releases/latest/download/888Player.exe"><strong>Download for Windows x64</strong></a>
  · <a href="https://github.com/EuroMouse888/888Player/releases/latest">ZIP &amp; release notes</a>
  · <a href="#themes">Themes</a>
  · <a href="#first-launch">Setup</a>
</p>

<p align="center">
  <img src="assets/1.gif" width="100%" alt="888Player in action on Windows">
</p>

<p align="center">
  <a href="#find-music">Discover</a> · <a href="#queue-and-playlists">Playlists</a> · <a href="#sound-and-video">Sound &amp; video</a> · <a href="#make-it-yours">Customization</a> · <a href="#lyrics-and-song-details">Lyrics</a> · <a href="#lastfm-and-local-history">Last.fm</a> · <a href="#accounts-and-privacy">Accounts</a>
</p>

**888Player** plays YouTube Music and local tracks on Windows. Search for a song, build a queue and keep its video beside your library. You can change the look of the player while the music continues.

**First time here?** [Download the player](https://github.com/EuroMouse888/888Player/releases/latest/download/888Player.exe), run the [playback tools check](#first-launch), then paste a YouTube link into the search bar. Right-click a song for more actions.

## Find music

| Where | What to try |
| --- | --- |
| Home | Browse shelves of songs and playlists. Use **Play all** to append a shelf and start at its first song. |
| Search | Enter a title and press **Enter**. Try a video, channel or playlist link with **Open URL**. |
| Explore | Browse recommendations and use the filters to narrow the results. Open a channel to see its uploads and playlists. |
| Liked | Sign in to browse liked songs. Right-click a track to like it, dislike it or remove a rating. |
| Radio | Right-click a YouTube song and choose **Start radio**. The seed plays first. Turn on **Discovery: only unheard songs** to filter the rest using available play counts. |
| Suggestions | Browse suggested songs separately from the original playlist. Add one or choose **Add all to queue**. |

## Queue and playlists

**Queue** controls this listening session. **Playlists** edits your YouTube library. Dragging a song in the queue leaves the source playlist alone.

1. Choose a song to play it. Use the add button to append another song or right-click **Play next** to put it immediately after the current track.
2. Open **Queue** and drag a row to the insertion line. Drag near the top or bottom to scroll. Moving the playing song keeps it playing.
3. Remove individual entries or clear the queue to stop playback. Duplicate entries can be moved independently.

![Songs entering the queue in Obsidan](docs/queue.gif)

### Edit a YouTube playlist

Sign in, open **Playlists** and right-click a playlist card or its sidebar entry. Choose **Edit YouTube playlist**. YouTube decides which playlists your account can edit.

| Task | How |
| --- | --- |
| Create | Choose **New YT playlist** to create a private playlist. You can also start from a song’s **Save to playlist** menu. |
| Add or remove | Right-click a song to save it to an existing playlist. Use **Remove** inside an editable playlist to remove that entry. |
| Reorder | Let the playlist finish loading. Drag a song to its new position. The order is sent directly to YouTube and the list reloads after confirmation. |
| Rename | Edit the name and choose **Save to YouTube**. |
| Replace the description | Enable **Replace description** first. An empty replacement clears it. Leave it unchecked to preserve the existing text. |
| Change visibility | The editor reads the current setting. Choose **Public**, **Unlisted** or **Private**. If the lookup fails, use **Retry** before changing visibility. |
| Change the cover | With a YouTube Music session, choose **Change cover in 888Player**. Save in the private YouTube window and close it to refresh. With OAuth, select a square JPEG or PNG directly. YouTube must allow custom covers for the channel. |

## Sound and video

- **Playback** — Play, pause, skip, seek with the progress slider, adjust volume, shuffle and cycle repeat modes. Press **Space** to play or pause when you are outside a text field.
- **Equalizer** — Open **EQ** and choose Flat, Bass, Voice or Bright. Fine-tune the 60 Hz, 250 Hz, 1 kHz, 4 kHz and 12 kHz bands.
- **Transitions** — Enable preloading for neighboring tracks. Turn on audio crossfade and set its duration to overlap the end of one song with the beginning of the next.
- **Video** — Show or hide the floating window, move it, resize it, maximize it or enter fullscreen. Choose the playback resolution. Use **Bring video back to main window** if it moves out of reach.
- **Windows integration** — Enable Windows media controls and Now Playing to control playback outside the app.
- **Downloads** — For media you have permission to save, choose **Download MP3** or **Download MP4** from the song menu. Set the destination in **Customize → General**. You can cancel an active download.

## Make it yours

Start with a [built-in theme](#themes), then open **Customize**. Try changing just the buttons and typography first, or rebuild the whole layout as in this example.

<p align="center">
  <img src="assets/2.gif" width="100%" alt="A custom 888Player layout with personalized artwork, controls and styling">
</p>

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

Enable **Use current artwork as background** to let each song supply the background. The player loads the YouTube thumbnail or a frame from local media, trims paired black bars and stretches the artwork across the whole window. The previous image fades into the next one.

<p align="center">
  <img src="assets/3.gif" width="100%" alt="The player background changing with the current song’s artwork">
</p>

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

Open **Google account** to sign in through the private YouTube Music window. Other options include a session JSON file, pasted session data and Google OAuth. Treat session exports like passwords.

1. Enable **Remember new sign-ins on this PC** before signing in if you want to keep the account.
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

Choose from nine more presets. Click any preview to see it at full size. Fjord, Frutiger Aero, Mirage and Orbit include animated backgrounds.

| Fjord | Frutiger Aero | Mirage |
| :---: | :---: | :---: |
| [![Fjord](docs/themes/fjord.png)](docs/themes/fjord.png) | [![Frutiger Aero](docs/themes/frutiger-aero.png)](docs/themes/frutiger-aero.png) | [![Mirage](docs/themes/mirage.png)](docs/themes/mirage.png) |
| **Orbit** | **Carbon** | **Matcha** |
| [![Orbit](docs/themes/orbit.png)](docs/themes/orbit.png) | [![Carbon](docs/themes/carbon.png)](docs/themes/carbon.png) | [![Matcha](docs/themes/matcha.png)](docs/themes/matcha.png) |
| **White** | **Blueprint** | **Merlot** |
| [![White](docs/themes/white.png)](docs/themes/white.png) | [![Blueprint](docs/themes/blueprint.png)](docs/themes/blueprint.png) | [![Merlot](docs/themes/merlot.png)](docs/themes/merlot.png) |

## First launch

Download **888Player.exe** or extract the Windows x64 ZIP to a writable folder and run the executable. Both downloads contain the same player. Rust is only needed to build from source.

When **Playback tools** appears, review the missing components and choose **Install missing tools**. Setup needs internet access and uses WinGet and pip. Windows may ask for permission. Reopen this check under **Customize → General → Playback tools**.

<details>
<summary>Runtime dependencies and troubleshooting</summary>

- FFmpeg and ffprobe handle audio, video, downloads and media inspection.
- yt-dlp and Deno resolve YouTube streams. Python 3.11+ with the yt-dlp module supports streams requiring authentication.
- WebView2 handles integrated sign-in. Windows supplies curl.exe.
- If WinGet is missing, install [App Installer](https://apps.microsoft.com/detail/9nblggh4nns1). Restart 888Player and select **Check again** after a manual install.

</details>

## Updates and local data

Go to **Customize → Updates** to check manually or turn automatic installation off. New installations check shortly after launch and every six hours. Leave the repository set to `EuroMouse888/888Player`.

Settings, account data and caches live under `%LOCALAPPDATA%\888Player`. Keep that folder private. Downloads go to the location selected in **Customize → General**.

## Build from source

Install stable Rust with the MSVC toolchain, Visual Studio C++ Build Tools, the Windows SDK and FFmpeg. Run from the repository root in PowerShell.

```powershell
cargo test --locked --features distribution
cargo build --locked --release --features distribution
```

The executable is written to `target/release/888Player.exe`. See [Releasing a version](docs/RELEASING.md) for the GitHub Actions workflow.

[EuroMouse888](https://github.com/EuroMouse888) · [MIT License](LICENSE)
