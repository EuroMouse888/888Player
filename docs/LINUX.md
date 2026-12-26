# 888Player 1.1.0 · Linux x64

En Debian, Ubuntu o Linux Mint de 64 bits (amd64), abre una terminal en la carpeta de descarga e instala el paquete:

```sh
sudo apt install ./888Player-v1.1.0-linux-x64.deb
```

Abre **888Player** desde Aplicaciones. Para instalar yt-dlp y Deno, usa **Personalizar → General → Herramientas de reproducción → Reparar herramientas de reproducción**. Para actualizar, instala el nuevo `.deb` sin borrar los datos de usuario.

On Debian-based amd64 desktops, run the command above from the download directory and launch **888Player** from Applications. Use **Customize → General → Playback tools → Repair playback tools** for yt-dlp and Deno. Install the next `.deb` to upgrade.

## Google account

Pulsa **Cuenta de Google → Iniciar sesión con Google en el navegador**. La ventana se cierra al detectar la sesión de YouTube Music. Si Google rechaza el navegador integrado, usa **Avanzado: OAuth y JSON** con tu cliente OAuth de escritorio.

Select **Google account → Sign in with Google in browser**. The WebKitGTK window closes when it detects the session. If Google rejects embedded browsers, use **Advanced: OAuth and JSON** with your Google Desktop OAuth client.

Keep **Remember new sign-ins on this PC** and **Reconnect last account on startup** enabled. Encrypted sessions and the local key live in `$XDG_DATA_HOME/888Player` (default `~/.local/share/888Player`). Keep this directory private across updates.
