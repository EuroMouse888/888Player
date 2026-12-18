# Releasing 888Player

The Windows workflow starts when a tag matching `v*` is pushed. The tag must match the package version in `Cargo.toml`. A push to `main` alone only updates the source and README.

## First release

From the prepared repository, check the remote, branch and tags. Confirm that GitHub Actions is enabled, then publish the prepared commit and its tag together.

```powershell
git status
git remote -v
git tag --points-at HEAD
git push --atomic -u origin main refs/tags/v1.0.0
```

If Git rejects the push because the remote has changed, fetch and inspect the new commits before proceeding. Keep published tags immutable.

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
