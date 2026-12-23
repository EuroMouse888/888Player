import tarfile,pathlib,sys,io
import base64,hashlib,urllib.request,zipfile,tempfile
p=pathlib.Path(sys.argv[1])
version=sys.argv[2]
data=p.read_bytes()
assert data.startswith(b'\x7fELF') and not any(s in data for s in [b'ProgramasDesarrollados',b':\\Users\\',b'@gmail.com'])
pathlib.Path('dist').mkdir(exist_ok=True)
def dependency(name,url,digest):
    cache=pathlib.Path(sys.argv[3] if len(sys.argv)>3 else tempfile.gettempdir())
    path=cache/name
    content=path.read_bytes() if path.exists() and len(sys.argv)>3 else urllib.request.urlopen(url,timeout=90).read()
    actual=hashlib.sha256(content).hexdigest() if len(digest)==64 else base64.b64encode(hashlib.sha512(content).digest()).decode()
    if digest!=actual:raise ValueError('Checksum mismatch: '+name)
    return content

def runtime():
    root='usr/lib/player888/'
    for location,digest in [
        ('c8/b0/648ddb4e9c0a03af66f85e363f8034def1ca281c48e73118238e00676299/yt_dlp-2026.12.12-py3-none-any.whl','76b13e5485f34841bf10807be1103bb9d8e0551c0aef9aedbfd0e8eb69d9d974'),
        ('96/5b/283da7401a1450e3da44781dc95c6877ffb66769094e4cccf2a3f5443a66/yt_dlp_ejs-0.9.0-py3-none-any.whl','26645e3c6ef8cf9fe1ecd99fbbc56c4e2571ee00d0e405bf042b8ceeed55659b')]:
        wheel=dependency(location.split('/')[-1],'https://files.pythonhosted.org/packages/'+location,digest)
        with zipfile.ZipFile(io.BytesIO(wheel)) as z:
            for name in z.namelist():
                if not name.endswith('/'):
                    yield root+'python/'+name,z.read(name),0o644
    yield root+'bin/yt-dlp',b'''#!/usr/bin/python3 -I
import sys
sys.path.insert(0,"/usr/lib/player888/python")
from yt_dlp import main
main()
''',0o755
    yield 'usr/share/doc/player888/deno-license.txt',dependency('deno-license.txt',
        'https://raw.githubusercontent.com/denoland/deno/v2.9.10/LICENSE.md',
        'f62497fffecc0852960c8d3e6934b9db86d16396e9b604072e923892cae3a588'),0o644
    tgz=dependency('deno.tgz','https://registry.npmjs.org/@deno/linux-x64-glibc/-/linux-x64-glibc-2.9.10.tgz',
        'Tb1+MxuGrPT3T7E+tiG0C9W/hbgakzvbkJHI9xPEWlmafODo8S+3FSHxpAQcrXG67/MCpTpB2TR6Lye1xT9S/w==')
    with tarfile.open(fileobj=io.BytesIO(tgz)) as t:
        yield root+'bin/deno',t.extractfile('package/deno').read(),0o755
def archive(entries):
    buf=io.BytesIO()
    with tarfile.open(fileobj=buf,mode='w:gz',format=tarfile.GNU_FORMAT) as tar:
        directories=set()
        for name,content,mode in entries:
            for parent in reversed(pathlib.PurePosixPath(name).parents):
                if parent == pathlib.PurePosixPath('.') or parent in directories:
                    continue
                directory=tarfile.TarInfo(f'./{parent}/')
                directory.type=tarfile.DIRTYPE
                directory.mode=0o755
                tar.addfile(directory)
                directories.add(parent)
            info=tarfile.TarInfo('./'+name)
            info.mode=mode
            info.size=len(content)
            tar.addfile(info,io.BytesIO(content))
    return buf.getvalue()
control=f"""Package: player888
Version: {version}-9
Architecture: amd64
Maintainer: 888Player <player888@localhost>
Section: sound
Priority: optional
Depends: libc6 (>= 2.28), libasound2t64 | libasound2, libgl1, libx11-6, libxkbcommon0, libwayland-client0, ffmpeg, curl, zenity, xdg-utils, python3 (>= 3.10), python3-venv, python3-gi, ca-certificates, python3-brotli, python3-requests, python3-websockets, gir1.2-webkit2-4.1 | gir1.2-webkit-6.0
Description: 888Player music and video player
""".encode()
desktop=b"""[Desktop Entry]
Type=Application
Name=888Player
Exec=/usr/bin/888Player
Icon=multimedia-player
Terminal=false
Categories=AudioVideo;Player;
"""
with open(f'dist/888Player-v{version}-linux-x64.deb','wb') as deb:
    deb.write(b'!<arch>\n')
    for name,payload in [('debian-binary',b'2.0\n'),('control.tar.gz',archive([('control',control,0o644)])),
                         ('data.tar.gz',archive([('usr/bin/888Player',data,0o755),
                         ('usr/share/applications/888Player.desktop',desktop,0o644),
                         ('usr/share/doc/player888/copyright',pathlib.Path('LICENSE').read_bytes(),0o644),*runtime()]))]:
        deb.write(f'{name:<16}{0:<12}{0:<6}{0:<6}100644  {len(payload):<10}`\n'.encode())
        deb.write(payload)
        if len(payload)%2:deb.write(b'\n')
