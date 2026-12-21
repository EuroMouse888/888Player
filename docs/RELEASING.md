# Releasing 888Player

Start from the current `main`. Update both Cargo files and the README.
Stage only reviewed source files. Keep profiles, exported themes and binaries
outside Git. Check the staged changes before creating a public commit.

```powershell
cargo test --locked --features distribution -- --test-threads=1
git diff --cached --stat
git diff --cached --check
git commit -m "Release v1.0.5"
git tag v1.0.5
git push --atomic origin HEAD:main refs/tags/v1.0.5
```

Replace the example version with the new Cargo version. GitHub Actions builds
the tagged source on Windows. The standalone executable is required by the
updater. The ZIP contains only the executable, LICENSE and installation guide.
Check both assets on GitHub Releases. Retry a failed job from Actions → Release.
