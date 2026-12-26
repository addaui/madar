# Madar (مدار)

Task manager: projects, tasks, pages, live updates. An open-source application built on [Nuah](https://github.com/addaui/nuah). Self-hosting is a first-class way to run it, and an official hosted service is planned.

## Run with Docker

Requirements for a minimal deployment:

- a Linux box (amd64) with Docker 24+ and the Compose plugin
- 1 vCPU, 256 MB RAM, 1 GB of disk for the image and a small database
- a domain and a reverse proxy for TLS (Nginx Proxy Manager, Caddy, Traefik), or use it on a LAN without TLS
- outbound internet only for link previews and pulling the image

Steps:

```bash
mkdir madar && cd madar && mkdir data && sudo chown 10001 data
curl -O https://raw.githubusercontent.com/addaui/madar/main/deploy/compose.yml
```

Replace `madar.example.com` in `compose.yml` with the name your proxy serves, then:

```bash
docker compose up -d
docker compose logs -f
```

The first start has no `data/nuah.json`, so it runs a setup page on port 3010 and prints a setup code in the log. Open the page, type the code and answer the questions (name, storage, sign-in, features); the first administrator is created there. When you save, Madar starts on its own. Point the proxy at `127.0.0.1:3010`.

Everything it runs is in `data/nuah.json`: the plugins that are on, their settings and what they are allowed to do. Sign in, open `/faces/console/` and use "Plugins and settings" to change it; the change takes effect after a restart (a button there). A setting can read an environment variable instead of holding a value: `{"$env": "NAME"}`.

Locked out: stop the container, then `docker compose run --rm madar reset-password NAME` (reads the new password on stdin).

Backup: stop the container and copy `data/`. Update and going back: see below.

| Variable | Meaning |
|---|---|
| `NUAH_HOME` | the folder with `nuah.json` (`/data` in the image) |
| `NUAH_LISTEN` | address inside the container, default `0.0.0.0:3000` |
| `NUAH_ALLOW_HOSTS` | host names for the setup page, comma separated |
| `NUAH_FACES` | where the Faces are (`/app/faces` in the image) |
| `NUAH_LOG_LEVEL` | `error`, `warn`, `info`, `debug`, `trace` |

Health: `GET /healthz` (alive) and `GET /readyz` (can read its data).

### Update

An older Madar cannot read data a newer one has upgraded, so first write down the image you run now. You need its name to go back:

```bash
docker image inspect --format '{{index .RepoDigests 0}}' ghcr.io/addaui/madar:latest
```

Stop Madar, copy `data/` to another disk, then:

```bash
docker compose pull && docker compose up -d
docker compose logs -f
```

With SQLite, the first start that upgrades the data saves a copy of the database in `data/backups/` before it changes anything, and the earlier settings as `data/nuah.json.before-upgrade`. The disk needs room for one more copy of the database; without it Madar refuses to start and changes nothing. If it is stopped in the middle, start it again: it goes on where it was.

With PostgreSQL **no copy is saved**. Make your own dump before you update.

0.7.0 keeps the PIN of a link only so that it can be checked. The links and their PINs go on working, but nobody can look a PIN up any more. Write down the ones you still need before you update.

A Madar set up before 0.6.0 keeps its own choice of plugins. For the console's map and its storage page, switch on Inspection and Storage in the console, under "Plugins and settings", and restart.

### Go back

#### From 0.6.0 to 0.5.0

If you updated from 0.5.0, your data was not changed, so **keep the database**. Do not bring back a copy from `data/backups/`: it is from an earlier update, and everything written since then would be lost. All you wrote in 0.6.0 stays. These steps were tried with SQLite.

1. Stop Madar and copy `data/`:

   ```bash
   docker compose down
   sudo cp -a data data-0.6.0
   ```

2. Take Inspection and Storage out of the settings. 0.5.0 does not have them:

   ```bash
   sudo python3 -c 'import json; p="data/nuah.json"; c=json.load(open(p)); [c["plugins"].pop(k,None) for k in ("@nuah/inspect","@nuah/storage")]; json.dump(c,open(p,"w"),indent=2)'
   ```

3. In `compose.yml`, replace `ghcr.io/addaui/madar:latest` by the image you wrote down (`ghcr.io/addaui/madar@sha256:...`).

4. Before 0.5.0 starts, it asks for a backup that was tried out, and for your yes to run it in place of 0.6.0:

   ```bash
   docker compose run --rm madar backup /data/before-going-back.backup
   docker compose run --rm madar rehearse /data/before-going-back.backup
   docker compose run --rm madar apply --accept-release --yes
   docker compose up -d
   ```

   The backup file holds what people wrote: keep it private.

#### From an update that saved a copy

**Use these steps only if the update saved a new copy:** `ls -l data/backups` shows one dated at the update. If it shows none, the newest copy is from an earlier update, and using it loses everything written since then.

**What was written after the update is lost.** Decide soon after an update whether you keep it. These steps are for SQLite.

1. Stop Madar, and choose the copy this update saved: the newest one in `data/backups/` that is not newer than the update. Put its name in place of the one here.

   ```bash
   docker compose down
   ls -l data/backups
   COPY=data/backups/before-migration-1790000000.db
   ```

2. List what was written since. Keep the list: it is what has to be typed in again.

   ```bash
   curl -O https://raw.githubusercontent.com/addaui/madar/main/deploy/written_since.py
   sudo python3 written_since.py "$COPY" data/madar.db
   ```

3. Put the upgraded data aside, **all of it**: `madar.db`, `madar.db-wal` and `madar.db-shm`. An old `-wal` left beside the restored database destroys it.

   ```bash
   sudo mkdir data/upgraded
   sudo sh -c 'mv data/madar.db* data/nuah.json data/upgraded/'
   ```

4. Bring back the copy and the earlier settings (`-p` keeps the owner, which Madar needs to write to them).

   ```bash
   sudo cp -p "$COPY" data/madar.db
   sudo cp -p data/nuah.json.before-upgrade data/nuah.json
   ```

   If `nuah.json.before-upgrade` is older than the update, the update did not change the settings: copy `data/upgraded/nuah.json` instead.

5. In `compose.yml`, replace `ghcr.io/addaui/madar:latest` by the image you wrote down (`ghcr.io/addaui/madar@sha256:...`), then let the earlier Madar run in place of the newer one. It asks for a backup that was tried out, and for your yes:

   ```bash
   docker compose run --rm madar backup /data/before-going-back.backup
   docker compose run --rm madar rehearse /data/before-going-back.backup
   docker compose run --rm madar apply --accept-release --yes
   docker compose up -d
   ```

   The backup file holds what people wrote: keep it private. Sign in and look at your projects before you delete `data/upgraded`.

The way from 0.7.0 back to 0.6.0 was tried with SQLite and made-up data. Madar before 0.4.0 does not have these three commands: there, `docker compose up -d` is enough.

Back on 0.3.0, do not run `files.sweep`: it deletes pictures that older page versions and shared links still show.

## Develop

```bash
cargo test --workspace
cargo run -p madar -- serve   # setup runs first; the Faces are looked for in ./faces/nuah and ./faces/madar
```

## Layout

- `crates/madar-plugins`: the plugins
- `crates/madar`: the program (only `main`)
- `crates/madar-cli`: the `madar-cli` command
- `web`: the web app (React), built into `faces/madar/web-react` (`pnpm build` in `web/`, with nuah-plugins checked out beside this repository; CI does this before the image). The console and the setup page come from Nuah: copy its `faces/nuah` to `faces/nuah` for a run from source
- `faces/elements`: the browser modules of Madar's element plugins (task, mention, picture, link card, comments), built into `crates/madar-plugins/browser/` (`pnpm build` in `faces/elements/`); the editor itself is `@nuah/editor` from nuah-plugins
- `scripts/deploy.sh`: builds a commit and runs it on your own server over SSH; `scripts/deploy.sh install` does so for every commit on `main`
- `deploy`: compose file, `server/` for that script, and `written_since.py`, which lists what going back would lose

## License

[Apache License 2.0](LICENSE). Self-host it, change it, fork it and use it commercially. Fonts and the bundled editor keep their own licenses, listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). The names and logos are covered separately, see [TRADEMARK.md](TRADEMARK.md). To contribute, see [CONTRIBUTING.md](CONTRIBUTING.md).

## TODO

- [ ] docs
- [ ] arm64 image
- [ ] overview page
- [ ] light theme
- [ ] share by link
- [ ] backup command
- [ ] raw text mode
- [ ] otlp
