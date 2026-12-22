# Releasing 888Player

Start from the current `main`. Update both Cargo files and the README.
Stage only reviewed source files. Keep profiles, exported themes and binaries
outside Git. Check the staged changes before creating a public commit.

```powershell
cargo test --locked --features distribution -- --test-threads=1
git diff --cached --stat
git diff --cached --check
$version = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
git commit -m "Release v$version"
git tag -a "v$version" -m "888Player v$version"
git push --atomic origin HEAD:refs/heads/main "refs/tags/v$version"
```

These commands assume a new, unused tag. GitHub Actions builds
the tagged source on Windows. The standalone executable is required by the
updater. The ZIP contains only the executable, LICENSE and installation guide.
Check both assets on GitHub Releases. Retry a failed job from Actions → Release.
