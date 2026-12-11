# Making a release

A release is a version tag. Pushing it starts the
[release workflow](.github/workflows/release.yml), which builds Terminaal on
GitHub and publishes the release; every Terminaal out there then offers the
update at its next start ([Updates](docs/guides/updates.md)).

## Steps

1. **Pick the version.** `MAJOR.MINOR.PATCH`, higher than the last one –
   Terminaal compares the numbers (`0.10.0` is newer than `0.9.0`). Tags with a
   suffix (`1.0.0-rc1`) are never offered as updates.
2. **Bump it** in `Cargo.toml` (`version = "0.2.0"`), then `cargo build` so
   `Cargo.lock` follows, and run `cargo test` and `cargo clippy --all-targets`.
   The workflow runs them again on Linux and Windows, but finding a failure
   there costs a new tag.
3. **Commit and merge** that into `main` as usual (a PR "Release 0.2.0").
4. **Tag and push the tag** from an up-to-date `main`:

   ```sh
   git switch main && git pull
   git tag v0.2.0
   git push terminaal v0.2.0
   ```

   The tag must be `v` plus exactly the version in `Cargo.toml`; otherwise the
   workflow stops before building.
5. **Watch it** under *Actions* on GitHub. It lints and tests Linux and Windows
   (the SFTP tests against a real `sftp-server` on both), builds both, and only
   when all of that passed publishes the release – about 10 minutes with the
   dependencies from the [build cache](#build-cache), about 40 without. It
   publishes the release with notes generated from the merged pull requests –
   their titles are what users see in the update dialog, so give PRs readable
   titles. Edit the notes on the release page afterwards if you like.

## Build cache

Most of a cold release goes into compiling the dependencies – on Windows above
all OpenSSL, built from source twice (for the tests and for the release). A
tag's run can only use build caches made on `main`, so the
[Warm release cache](.github/workflows/warm-cache.yml) workflow builds them
there: whenever `Cargo.toml`, `Cargo.lock` or the workflows change on `main`,
and every Tuesday and Friday – GitHub deletes a cache that goes unused for a
week, and a new stable Rust (every six weeks, on a Thursday) needs a new one.
When nothing changed it only touches the cache and builds nothing. The release
workflow only reads it.

A release is slow again when the cache doesn't fit: tagged right after a new
Rust came out, or before the run for changed dependencies finished. Nothing
fails, it just takes the 40 minutes. GitHub pauses the Tuesday/Friday runs in a
repository without any activity for 60 days; *Actions → Warm release cache*
turns them back on.

## What a release contains

| File | For |
| --- | --- |
| `terminaal-x86_64-linux` | The program. Terminaal's updater downloads exactly this name |
| `terminaal-x86_64-linux.sha256` | Its checksum; without it, no update is offered |
| `terminaal-x86_64-linux.tar.gz` | First installs: program, `install.sh`, desktop entry, icons, man page |
| `terminaal-x86_64-linux.tar.gz.sha256` | Its checksum |
| `terminaal-x86_64-windows.exe` | The bare Windows program; a copy of it outside the setup's folder updates itself from exactly this name |
| `terminaal-x86_64-windows.exe.sha256` | Its checksum |
| `terminaal-x86_64-windows-setup.exe` | The Windows setup (`installer/terminaal.iss`): first installs, and what installed copies update through (run silently once Terminaal ends) |
| `terminaal-x86_64-windows-setup.exe.sha256` | Its checksum |

Built on Ubuntu 22.04, so the program runs with glibc 2.35 or newer – practically
every current distribution. It uses OpenSSL 3, zlib and libxkbcommon from the
system.

## If something goes wrong

- **The workflow failed**: fix it on `main`, then delete the tag and push it again
  (`git tag -d v0.2.0 && git push terminaal :v0.2.0`, then step 4). Delete a
  half-made release on GitHub first.
- **A broken release went out**: publish a fixed one with a higher version.
  Deleting the release only stops new updates to it.

## Trying an update before releasing

`TERMINAAL_UPDATE_URL` makes Terminaal ask another address instead of GitHub,
and makes development builds check at start too. Serve a file in the format of
GitHub's API (`tag_name`, `html_url`, `body`, `assets` with `name` and
`browser_download_url`) next to a binary and its checksum:

```sh
mkdir -p /tmp/rel && cp target/release/terminaal /tmp/rel/terminaal-x86_64-linux
(cd /tmp/rel && sha256sum terminaal-x86_64-linux > terminaal-x86_64-linux.sha256)
cat > /tmp/rel/latest.json <<'JSON'
{"tag_name": "v99.0.0", "html_url": "http://127.0.0.1:8765/", "body": "* Test",
 "assets": [
  {"name": "terminaal-x86_64-linux", "browser_download_url": "http://127.0.0.1:8765/terminaal-x86_64-linux"},
  {"name": "terminaal-x86_64-linux.sha256", "browser_download_url": "http://127.0.0.1:8765/terminaal-x86_64-linux.sha256"}]}
JSON
python3 -m http.server 8765 --bind 127.0.0.1 --directory /tmp/rel &
cp target/debug/terminaal /tmp/terminaal-old
TERMINAAL_UPDATE_URL=http://127.0.0.1:8765/latest.json /tmp/terminaal-old
```

**Update now** then replaces `/tmp/terminaal-old`, not your installed Terminaal –
the updater always replaces the program that's running.

Where no test server can be reached (a Windows VM with a read-only shared
folder), the release can sit in a folder: `TERMINAAL_UPDATE_URL` also takes
`file:///` URLs, for `latest.json` and in its `browser_download_url`s
(`file:///Z:/rel/terminaal-x86_64-windows-setup.exe`). A Terminaal installed by
the setup asks for `terminaal-x86_64-windows-setup.exe`, a bare copy for
`terminaal-x86_64-windows.exe`.
