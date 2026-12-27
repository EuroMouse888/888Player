Name: player888
Version: %{player_version}
Release: 1
Summary: 888Player desktop player for YouTube Music
License: GPL-3.0-only
URL: https://github.com/EuroMouse888/888Player
Requires: glibc >= 2.28, alsa-lib, libglvnd-glx, libglvnd-egl, libX11, libxkbcommon
Requires: libwayland-client, libwayland-cursor, libwayland-egl
Requires: /usr/bin/ffmpeg, /usr/bin/ffprobe, /usr/bin/curl, zenity, xdg-utils
Requires: python3 >= 3.10, python3-gobject, webkitgtk6.0, gtk4, ca-certificates
Requires: python3-brotli, python3-requests, python3-websockets
AutoReqProv: no
%global __os_install_post %{nil}
%global _build_id_links none

%description
888Player desktop player for YouTube Music.

%install
mkdir -p "%{buildroot}"
cp -a "%{player_root}/usr" "%{buildroot}/"

%files
/usr/bin/888Player
/usr/lib/player888
/usr/share/applications/888Player.desktop
/usr/share/doc/player888
