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
  <img src="assets/1.gif" width="800" alt="888Player playing a music video with the Frutiger Aero theme">
</p>

## Playlists and account privacy

Right-click a playlist card or its sidebar entry and choose **Edit YouTube playlist** to change its name, description or privacy on YouTube. On Windows, choose **Change cover in 888Player** to use YouTube’s own cover editor in a private window with your current YouTube Music session. Close that window to refresh the library. OAuth accounts can also upload a square JPEG or PNG directly. Custom covers require an eligible channel.

Google sign-in opens a private window. **Remember new sign-ins on this PC** is off by default. Windows saves opted-in accounts in an encrypted profile specific to the executable path. This build ignores earlier account files and preferences.

## Try it in three steps

1. **Find a track.** Search by title, paste a YouTube URL or open a playlist. Right-click a song and choose **Start radio** to build a mix around it.
2. **Shape the sound.** Open **EQ** for the five-band equalizer. In **Customize → General**, turn on preloading and set how long songs overlap during a crossfade.
3. **Make it yours.** Pick a theme under **Customize → Themes**. Try the current cover as a background and adjust the tint and opacity independently for each theme.

## Customize every detail

Want to turn the blue skies above into a neon pink Touhou player? Start with your own background, change the fonts and button artwork, adjust each panel’s opacity, then add stickers and position the video window wherever you like.

![Custom Touhou theme with neon pink panels, illustrated buttons, a floating video window and a character sticker](assets/2.jpg)

## Features

| | What you can do |
| --- | --- |
| Discover | Browse Home and Explore, open channels and see playlist suggestions separately from the original tracks. Use Last.fm play counts to limit a radio mix to unheard songs. |
| Organize | Queue tracks, shuffle, repeat one song or the whole queue, and create or edit YouTube playlists with a connected account. |
| Listen | Play local files and online streams, switch EQ presets, preload adjacent tracks and use Windows media controls. |
| Watch | Show or hide the video window, move and resize it, and select playback quality. |
| Follow along | Right-click a track for lyrics or song details. Use timed lyrics when available, with a caption fallback. |
| Personalize | Change fonts, buttons, panels, layout and sticker overlays. Import and export themes or use your own background. |
| Last.fm | Connect an account for scrobbling and listening history. |
| Save | Choose a download folder and save permitted media as MP3 or MP4 using yt-dlp and FFmpeg. |
| Maintain | Check playback tools, manage automatic updates and hide the account name on the main screen. |

## Themes

The default theme is **Obsidan**. Here is a sample queue filling up and advancing from one song to the next.

![Sample queue in the default Obsidan theme](docs/queue.gif)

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
