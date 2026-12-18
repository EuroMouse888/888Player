# Releasing 888Player

For v1.0.2, push the updated source, Cargo files, workflow and both distribution files to main. The workflow derives the tag from Cargo.toml, checks the ZIP against the executable, LICENSE and docs/INSTALL.md, and creates the GitHub release or replaces its matching assets. Do not also push a tag for this route. To retry, open Actions → Release → Run workflow on main.

```powershell
git add Cargo.toml Cargo.lock src README.md docs .github/workflows/release.yml dist
git commit -m "Release v1.0.2"
git push origin main
```

For a build from source instead, push a new version tag matching Cargo.toml without pushing distribution changes. The tag workflow tests and builds on Windows. Never package the whole working directory or a user profile.



## Next release

For example, start a feature branch for version 1.1.0 from a clean, current main branch.

```powershell
git switch main
git pull --ff-only
git switch -c develop-1.1.0
```

Make your changes, update the package version in `Cargo.toml` to `1.1.0` and refresh the lockfile with `cargo check`. Update the README and screenshots as needed. Run the tests and review the staged files, including any new source files, before committing.

```powershell
cargo check
cargo test --locked --features distribution
git add -u
# Stage any new source files explicitly before committing.
git status
git diff --cached --stat
git commit -m "Prepare 888Player 1.1.0"
git switch main
git merge --ff-only develop-1.1.0
git tag v1.1.0
git push --atomic origin main refs/tags/v1.1.0
```

## Verify publication

Open **Actions → Release**. After the Windows job succeeds, verify the release has both `888Player.exe` and the versioned Windows ZIP. The updater requires the standalone executable. Test the download on a clean Windows profile and check for the new version from an older installation. Keep local credentials, runtime data and the entire development repository out of release assets.
