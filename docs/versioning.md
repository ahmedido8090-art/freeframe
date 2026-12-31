# Versioning

Freeframe stays on 0.x for a long time. 1.0 is kept for the version we consider as good as it
can get, and only a deliberate decision releases it.

| Change | Number | Example |
|---|---|---|
| Fixes and small improvements | last | 0.5.4 to 0.5.5 |
| A big feature or a redesign | middle | 0.5.x to 0.6.0 |

The numbers count on past nine: 0.9.0 is followed by 0.10.0, never by 1.0.0.

## Releasing

1. Set the version in `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and `Cargo.lock`.
2. Add a `## x.y.z` section to `CHANGELOG.md`.
3. Commit, then push the tag `vx.y.z`. GitHub Actions builds and publishes the installer.

The release stops if the tag does not match the app's version or is not 0.x. When 1.0 is
decided, remove that check in `.github/workflows/release.yml`.
