# Releasing 888Player

Start from the current `main`. Update both Cargo files and the README.
Stage only reviewed source files. Keep profiles, exported themes and binaries
outside Git. Check the staged changes before creating a public commit.

```powershell
python tools/check_release.py
cargo test --locked --features distribution -- --test-threads=1
git diff --cached --stat
git diff --cached --check
$version = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
git commit -m "Release v$version"
git tag -a "v$version" -m "888Player v$version"
git push --atomic origin HEAD:refs/heads/main "refs/tags/v$version"
```

These commands assume a new, unused tag and a reviewed Git history. GitHub
Actions publishes the standalone Windows executable and the Linux DEB and RPM.
For a source snapshot without Git history, run
`python tools/check_release.py --export ../888Player-source.zip` from the root.
Review the archive before sharing it. This exports current files from disk,
including allowed untracked sources, and excludes `.git` and `dist`.
