# Kladde

**An encrypted, local-first notebook for macOS and iPhone.**

Pages, databases, attachments and the search index are stored encrypted on the device. Your own devices can optionally sync through a self-hosted relay that only ever sees encrypted data.

Runs on macOS 26 and iOS 26. Windows and Android are planned.

<a href="https://apps.apple.com/de/app/kladde-notizbuch/id6838024441"><img src="https://toolbox.marketingtools.apple.com/api/v2/badges/download-on-the-app-store/black/en-us" alt="Download on the App Store" width="220"></a>

(available only in Germany)

Available for Mac and iPhone, or [build it yourself](#building-the-app).

![A page in Kladde on the Mac](docs/screenshots/editor.png)

## Features

### Writing

- **Notebooks** with nested pages, tabs, favorites and a trash
- **Block editor** with a `/` menu, formatting bar, callouts, tables, checklists, page links and live page references
- **Templates**, including journal and meeting pages, or save your own
- **Version history** with a diff against the current page, named versions and restoring a whole page or single blocks

### Databases

- **Table, board, list, gallery and calendar** views, each with its own filters, sorting and grouping
- **Properties** for text, numbers, dates, select and status, relations, rollups, formulas, unique IDs and buttons
- **Filter groups** with AND/OR, multi-key sorting, summaries per column and color rules for rows
- **Automations** that set values when a row is created or changed, or when a button is pressed
- **Inline databases** inside any page, resizable by dragging

### Files and capture

- **Attachments** with a built-in viewer, cropping for images and drawing on images and PDFs
- **Quick notes**: global `⌘⌥⇧N` on the Mac, "Share → Kladde" on the iPhone
- **Web clips** from the share sheet or the browser extension, saved as readable articles
- **Audio notes**, recorded and transcribed on the device
- **Shortcuts, Siri and Spotlight** on the Mac and the iPhone: create a quick note or a page, append to a page, find pages and read their text without opening the app, or open a page, the search, the quick capture or an audio recording
- **Import** of Markdown, CSV, PDFs, images, Office files, whole folders and Notion exports
- **Export** of a notebook as Markdown and CSV, or as an encrypted backup including attachments; the Drive has its own encrypted backup with every file and its versions, which also fetches files that are only on the server
- **Drive in the Finder** (Mac, optional): the Drive appears as a location in the Finder like other cloud storage. Files are downloaded when you open them, and what you add, change, move or delete there is synced through Kladde. Deleted items go to the Drive's trash. What you mark as offline in the Drive stays downloaded in the Finder, other downloads are removed from the Mac after 7, 30 or 90 days without use (or never), and a cloud marks files that are not on the server yet. Kladde keeps syncing with its window closed and after ⌘Q, and shows an icon in the menu bar for it, from which you open or quit it; the Dock icon is gone while only the menu bar icon is left. While Kladde is quit, nothing is synced and the Finder says so; what you change there in the meantime is synced after the next start

### Search

- **Full-text search** (`⌘K`) across pages, databases and attachments, including PDFs, scans, images and Office files, with on-device text recognition
- **Semantic search** that finds pages and files by meaning, with EmbeddingGemma running on the device. Off by default, per notebook
- **Find in page** (`⌘F`), also inside a PDF or image in the viewer

### AI (optional, off by default)

- **On-device AI** with Gemma 4 on the Mac and the iPhone. You download the model once (E2B or E4B); after that nothing leaves the device
- **Cloud AI** with your own key through OpenRouter (any model it offers), Anthropic, OpenAI or any OpenAI-compatible server such as Ollama, optionally with web search on OpenRouter, Anthropic and OpenAI
- **Assistant** that searches, reads, writes and organizes pages and databases, with citations from your notebook. On the device it only creates drafts that you review before applying them
- **Inline AI** on selected text in the editor
- Pages can be **excluded from AI**, and changes made by the AI are saved as a version first, so you can undo them

With a cloud provider, the content the AI works with is sent in plaintext to that provider, and with OpenRouter also to the model's provider. With the on-device models it stays on the device.

### Sync

- **End-to-end encrypted sync** between your own devices through a relay you host yourself, see [How the encryption works](#how-the-encryption-works) and [Self-hosting the relay server](#self-hosting-the-relay-server)

## Screenshots

### Databases

<table>
  <tr>
    <td><img src="docs/screenshots/database-table.png" alt="Table view of a reading list database"></td>
    <td><img src="docs/screenshots/database-board.png" alt="Board view of the same database, grouped by status"></td>
  </tr>
  <tr>
    <td align="center">Table view</td>
    <td align="center">Board view, grouped by status</td>
  </tr>
</table>

### Dark mode

![The same page in dark mode](docs/screenshots/editor-dark.png)

### iPhone

<p align="center">
  <img src="docs/screenshots/iphone-home.png" alt="Home screen on the iPhone" width="280">
  &nbsp;&nbsp;
  <img src="docs/screenshots/iphone-page.png" alt="A page on the iPhone" width="280">
</p>

## Structure

| Path | Contents |
| --- | --- |
| `apps/kladde` | Tauri app: React renderer and Rust core |
| `crates/` | Cryptography, storage (SQLCipher), sync protocol, AI, web clips and attachment files |
| `server/` | Relay server (Rust, PostgreSQL) |
| `fuzz/` | Fuzz targets, seed inputs and dictionaries |
| `deploy/` | Dockerfile, Compose setup and Caddy |

## How the encryption works

Kladde works fully offline. Sync is optional, and the relay server is treated as untrusted: it stores and forwards data, but it can neither read it nor change it unnoticed. All cryptography lives in [`crates/kladde-crypto`](crates/kladde-crypto), account and key handling in [`crates/kladde-sync/src/account`](crates/kladde-sync/src/account).

### Primitives

| Purpose | Algorithm |
| --- | --- |
| Symmetric encryption | XChaCha20-Poly1305 (192-bit random nonces), STREAM construction for large files |
| Key derivation | HKDF-SHA256 with a separate label per purpose (`kladde/v1/doc`, `kladde/v1/file`, …) |
| Signatures | Ed25519 (strict verification) |
| Password login | OPAQUE (Ristretto255, 3DH, SHA-512) |
| Password hashing | Argon2id, 64 MiB, 3 iterations, 1 lane |
| Recovery phrase | BIP39, 24 words (256 bits) |
| Local database | SQLCipher |

Secrets are kept in zeroizing buffers and wiped from memory after use.

### On the device

- **Notebook database:** everything except the encrypted attachment contents (pages, databases, versions, search index, sync state, the account keys, the attachment keys) lives in a SQLCipher database. Its 256-bit key is generated randomly on first launch and stored in the Keychain. On the iPhone and in signed Mac builds it is marked "accessible when unlocked, this device only", so it never ends up in iCloud or device backups.
- **Attachments:** every file is split into parts of up to 8 MiB. Each part gets its own random 256-bit key and is encrypted in 64 KiB chunks (XChaCha20-Poly1305 STREAM). Truncating, reordering or swapping chunks makes decryption fail. The encrypted parts are stored as separate files (`0600`, excluded from backups) next to the database, while their keys stay in the database. Deleting an attachment deletes its key right away, so the leftover file can no longer be decrypted; the file itself is removed once no kept snapshot refers to it.
- **Quick capture inbox:** web clips and shared items that arrive while the app is closed are encrypted with a separate Keychain key and written with `0600` permissions until the app imports them.
- **Shortcuts:** the actions run inside the app, so nothing is stored outside the notebook database. Every action needs the device to be unlocked, and a shortcut only receives what the action returns: the title and notebook of a page, or its text when the shortcut asks for it.
- **Drive in the Finder:** the Finder extension holds no keys and never talks to the relay. It asks the running app over a local socket in the app group folder, and both sides check the other's code signature (same team, expected bundle ID) before answering. The extension never starts the app: on quitting, Kladde disconnects the Finder location with a note, and reconnects it on the next start. File contents pass through a private folder (`0700`, excluded from backups) in that group folder: a file from the Finder is removed once it is stored encrypted, a file for the Finder is handed to macOS, and leftovers are removed after an hour. Files you open in the Finder are stored by macOS in plaintext in its cloud storage folder, like with any other provider; the encrypted parts and their keys stay where they are.
- **Encrypted backups:** exported backups are encrypted with a key derived from a backup password (at least 12 characters) via Argon2id and a random salt. The file header is authenticated, so a backup cannot be relabelled for a different notebook.

### Account keys

Creating an account generates these keys on the device:

```
password ──OPAQUE──▶ export key ─┐
                                 ├─wraps─▶ master key ─wraps─▶ identity key (Ed25519)
recovery phrase (24 words) ──────┘                     └─────▶ workspace key sets
```

- **Password:** Kladde uses OPAQUE, so the password never leaves the device, not even as a hash. The server stores an OPAQUE record that it cannot use to log in itself. Guessing the password offline would require both a copy of the database and the server's OPAQUE key, and each guess still costs a full Argon2id run. The login also yields an *export key* that only the client knows.
- **Recovery phrase:** 24 random words, shown once when you create the account. The app asks you to confirm two of them. They are a second, independent way to unlock the master key.
- **Master key:** random, encrypted twice: once with the export key, once with the recovery phrase. The server only stores these encrypted copies.
- **Identity key:** signs device certificates. Its public half is stored on the server and must match the decrypted private key, otherwise login fails.

Every wrapped key is bound to its account or workspace ID and purpose as additional authenticated data. The server cannot move a key from one slot to another or hand you a key that belongs to a different account.

If you lose **both** the password and the recovery phrase, the data on the server cannot be decrypted by anyone. The copy on your devices stays readable.

### Workspaces, pages and updates

- Each workspace has a **key set**: a list of epochs, each consisting of a random 256-bit key and the public identity key that was valid at the time. New content is always encrypted with the latest epoch. Older epochs are kept so the history stays readable.
- Each page gets its own key, derived with HKDF from the epoch key and the page ID.
- Every change is sent as a signed **envelope**:
  - The content is padded with the Padmé scheme before encryption, so the server only learns approximate sizes.
  - The header (workspace, page, epoch, device, counter, hash of the previous envelope, nonce) is authenticated as additional data.
  - Header and ciphertext are signed by the device key.
- When receiving an envelope, the app checks the device certificate against the identity key, the signature, the expected workspace, page and epoch, the per-device counter and the hash chain. A server cannot forge, replay, reorder, drop single updates from the middle of a chain or move them to another page without the app noticing.
- Attachments uploaded to the relay contain the encrypted file plus its file key, encrypted with the page key. Shared page versions are stored the same way.
- The page lists the SHA-256 of every attachment part and shared version in its own signed content. A download has to match that hash before it is stored, shown or indexed, so replacing an attachment requires a device that can sign page changes; the workspace keys of a removed device are not enough. A download that neither the page nor its local history lists is refused.
- Text a device recognizes in an attachment (OCR, PDF and Office text) is uploaded as an extra encrypted attachment, so your other devices can search the file without downloading and recognizing it again. It is signed by the device key and carries the device certificate. Other devices only accept it if the certificate is valid for the current identity key and the signature covers this workspace, page, file and epoch; otherwise they recognize the text themselves. After a key rotation, devices upload their texts again under the new identity. Its ID is derived from the workspace key, so the relay cannot link it to the file by its ID.
- Deleting a page sends a request signed by the device key. The relay keeps that signature and passes it on with the deletion. Other devices only remove their copy if the signature comes from a device whose certificate is valid for the current identity key. A deletion the relay reports without such a signature is ignored: the page stays on the device and simply no longer syncs.
- A notebook can be removed from the relay on its own. The request has to be signed by a device key, like deleting pages and attachments, so a stolen session token is not enough. The relay then deletes the notebook's pages, history and attachments and frees their storage. The notebook the account was created with stays, because its key set is part of the account keys. Devices that still have the notebook keep their copy: their next sync is refused, and they show the notebook as one that only exists on that device. If it is uploaded again, it gets a new key set and every device merges its copy into it.

### Devices and sessions

- Every device generates its own Ed25519 key. The account's identity key signs a certificate for it at sign-in.
- The server issues a session token valid for 24 hours. It only stores a SHA-256 hash of the token. Devices renew their session by signing a fresh challenge with their device key.
- Login attempts are rate limited per username, and with `TRUST_FORWARDED_FOR=1` additionally per client IP.

### Changing the password, recovery and removing devices

Changing the password, recovering with the phrase or removing a device triggers a full key rotation on the device:

1. A new master key, identity key and recovery phrase are generated.
2. Every workspace key set gets a new epoch with a fresh key.
3. For every notebook, the device signs a **closing list** with the new identity key. For devices whose certificate it verifies against the current identity, it takes the last entry of their chain as the relay reports it. For older chains, it takes over exactly the entries of the closing lists that are valid now, never more, so the relay cannot slip in what a device removed earlier wrote after its removal.
4. The new key material and the closing lists are uploaded in a single signed request. The relay refuses it if a notebook changed after the chains were read; the device then starts over.
5. The server marks all devices as revoked and deletes all sessions.

The old phrase stops working and every device has to sign in again. When a device that already knows the account signs in again, it checks that the new key sets continue the old ones. A server that tries to swap in keys of its own is rejected. Until the server has confirmed a rotation, sync stays paused.

After a rotation, an entry certified under an earlier identity key is only accepted if its chain ends exactly at an entry on a closing list signed by the current identity. A removed device still knows the old identity key, but it cannot add anything to the history, not even together with the relay. Everything written before the rotation stays readable, also on a device that signs in for the first time, for example after recovering with the phrase. The relay only stores closing lists that name each chain end once and in order, and the lists a single device signs take at most 4 MiB across all notebooks.

### What the relay can see

The relay **cannot** see page content, titles, database entries, file names, attachments, search terms or the local search index.

To work, it **does** see: your username and IP address, public keys, device, workspace, page and file IDs, approximate sizes, when and how often something changes, and how much storage an account uses. When you remove a notebook from the server, the relay deletes what it stored for it, but it sees which workspace ID was removed and when. A notebook that is uploaded again keeps its ID, so the relay can tell it is the same one.

For the Drive, the relay can also tell the Drive apart from a notebook and sees how many 8 MiB parts each file has. The device that holds a file's parts derives its search data once (recognized text, image labels and a small thumbnail) and uploads it encrypted like the file itself, padded to a rounded size. The relay therefore sees one or two extra blobs per file, never the text, the labels or the picture.

## Self-hosting the relay server

You only need a relay if you want to sync between devices. One relay can serve any number of accounts.

### Requirements

- A Linux server with Docker and the Docker Compose plugin. A small VPS is enough.
- A domain or subdomain (for example `sync.example.org`) whose A/AAAA record points to the server.
- Ports 80 and 443 reachable from the internet. Caddy uses them to obtain and renew the Let's Encrypt certificate automatically.

The app only connects to `https://` addresses, so a valid certificate is required.

### Setup

There is no prebuilt image, so you build it yourself from the repository root:

```sh
git clone https://github.com/ldeutschland/kladde.git
cd kladde
docker build -f deploy/Dockerfile -t kladde-relay .
```

Create the configuration:

```sh
cd deploy
cp .env.example .env
```

Set your domain in `.env` and generate the database password:

```sh
sed -i "s/^DOMAIN=.*/DOMAIN=sync.example.org/" .env
sed -i "s/^POSTGRES_PASSWORD=.*/POSTGRES_PASSWORD=$(openssl rand -hex 32)/" .env
chmod 600 .env
```

Use a hex password like this one: it ends up in the database URL, where special characters would break the connection.

Generate the OPAQUE server key, once:

```sh
docker compose run --rm --no-deps setup
```

It is written to `/data/opaque.setup` in the `data` volume, with no network access during generation. The step refuses to overwrite an existing key. **Never regenerate it on a running relay:** all existing accounts would no longer be able to log in.

Start everything:

```sh
docker compose up -d
curl -i https://sync.example.org/health
```

The health check responds with `204 No Content`. The database schema is created automatically on first start.

### What the Compose setup runs

| Service | Role |
| --- | --- |
| `caddy` | TLS termination and reverse proxy, the only service with public ports (80, 443) |
| `relay` | The Kladde server, read-only file system, no capabilities, `no-new-privileges`, runs as an unprivileged user |
| `postgres` | Accounts, encrypted key bundles, encrypted updates. Only reachable on an internal network without internet access |
| `setup` | One-off job that generates the OPAQUE key |

Attachments are stored as files in the `data` volume (`/data/blobs`), everything else in PostgreSQL.

### Connecting the app

1. Open registration for the accounts you want to create, see [Registration](#registration).
2. In Kladde, open **Connect to sync server**.
3. Enter `https://sync.example.org` as the server address.
4. On the first device, choose **Create account**, pick a username (3 to 64 characters: letters, digits, `.`, `_`, `-`) and a password of at least 12 characters.
5. Write down the recovery phrase and keep it somewhere safe and offline. It is shown only once.
6. On every other device, choose **Sign in** with the same server, username and password.
7. Under **Sync → Notebooks**, choose which notebooks each device syncs.

Notebooks on the server sync to every signed-in device unless you switch them off there; switching a notebook off deletes nothing. A notebook that only exists on one device is uploaded once you switch it on. **Remove from server** (the crossed-out cloud next to a notebook) deletes it from the server, while the copies on your devices stay and stop syncing. The notebook you created the account with always stays on the server.

### Configuration

Variables in `deploy/.env`:

| Variable | Meaning |
| --- | --- |
| `DOMAIN` | Hostname of the relay, used by Caddy for the certificate |
| `POSTGRES_PASSWORD` | Password of the PostgreSQL user `kladde` |
| `OPEN_REGISTRATION` | `1` lets new accounts register, `0` refuses them (default) |

Variables of the `relay` service (set in `docker-compose.yml`, defaults come from the image):

| Variable | Default | Meaning |
| --- | --- | --- |
| `DATABASE_URL` | set by Compose | PostgreSQL connection string |
| `LISTEN_ADDR` | `0.0.0.0:7341` in the image, `127.0.0.1:7341` otherwise | Address the server listens on |
| `BLOB_DIR` | `/data/blobs` | Directory for encrypted attachments |
| `OPAQUE_SETUP_FILE` | `/data/opaque.setup` | OPAQUE server key |
| `TRUST_FORWARDED_FOR` | `0` (`1` in Compose) | Use the last `X-Forwarded-For` entry as client IP for rate limiting. Only set to `1` behind a proxy that overwrites this header, like the included Caddy config |
| `ACCOUNT_QUOTA_BYTES` | unlimited | Storage limit per account, at least `1048576` |
| `ACCOUNT_MAX_BLOBS` | `524288` | Most encrypted file parts one account may store, from `1024` to `16777216` |
| `BLOB_CHECK_DAYS` | `30` | How often the relay reads every stored attachment again and compares it with the checksum taken at upload, from `1` to `3650`; `0` switches the check off |
| `OPEN_REGISTRATION` | `0` (from `.env` in Compose) | `1` allows creating new accounts. Logins, recovery and sync work either way |

To set a quota of 5 GiB, add it to the `environment` of the `relay` service:

```yaml
ACCOUNT_QUOTA_BYTES: "5368709120"
```

### Registration

The relay refuses new accounts unless registration is open, including the very first one. To create accounts, set `OPEN_REGISTRATION=1` in `.env` and apply it:

```sh
sed -i "s/^OPEN_REGISTRATION=.*/OPEN_REGISTRATION=1/" .env
docker compose up -d
```

Create the accounts in the app, then close registration again the same way with `OPEN_REGISTRATION=0`. Logins, recovery and sync keep working while registration is closed. Anyone who can reach the server can register while it is open, and the storage quota is unlimited unless you set `ACCOUNT_QUOTA_BYTES`, so keep it open only as long as you need it.

### Backups

A complete backup consists of three things that belong together:

- the PostgreSQL database
- the `data` volume (attachments **and** `opaque.setup`)
- your `.env`

Without `opaque.setup`, nobody can log in after a restore. The data is end-to-end encrypted, but `opaque.setup` is the server's private key, so keep backups private.

`deploy/backup.sh` writes the first two into a folder of your choice while the relay keeps running:

```sh
cd deploy
sh backup.sh /srv/kladde-backup
cp .env /srv/kladde-backup/env
```

It always works in the same order: it dumps the database to `database.dump`, copies `opaque.setup`, and then mirrors the attachments into `blobs/`. Because the dump comes first, every attachment it names is still on the server when the copy runs, unless a device deleted it in between. The mirror is incremental: stored parts never change, so a later run copies only new ones and removes those the server no longer has. `complete` holds the time the last run finished. Run it from cron as often as you like and let your own tool (restic, borg, a snapshotting file system) keep older states of the folder.

`deploy/restore.sh` replaces everything on the server with the backup, so it wants that spelled out:

```sh
cd deploy
sh restore.sh /srv/kladde-backup replace-server-data
```

It stops the relay, restores the database, `opaque.setup` and the attachments, runs `check-blobs repair` and starts the relay again. `check-blobs` compares the attachments on disk with the database. With `repair` it drops entries whose part is missing or has the wrong size and deletes parts the database does not know, so the storage each account is charged for matches what is there. You can run the check at any time:

```sh
docker compose run --rm relay check-blobs
```

Your devices keep a full copy of their data, so the relay is not your only copy. After restoring an older server state, run **Repair sync** in the app on every device. It uploads what the server is missing.

Without Docker the same steps are `pg_dump --format=custom`, a copy of `opaque.setup` and `kladde-server mirror-blobs "$BLOB_DIR" <backup>/blobs`. To restore, stop the relay, then run `pg_restore --clean --if-exists --no-owner --single-transaction`, copy `opaque.setup` back, run `kladde-server mirror-blobs <backup>/blobs "$BLOB_DIR"` and `kladde-server check-blobs repair`. `scripts/test-relay.sh` runs exactly this round trip against a disposable database.

### Logs and stopping

The relay writes a few plain lines to its standard error, which `docker compose logs relay` shows. They never contain usernames, addresses, notebook or file identifiers:

- `listening on …` at start, with whether registration is open and the limits in force
- one `minute …` line per minute with traffic: requests, refused (4xx), throttled (429), full (507) and failed (5xx) answers, uploaded and downloaded bytes, damaged and unreadable parts the background check found, and how many sync connections and transfers are open
- `failed <method> <route> status=…` for a request the relay could not serve, with the route pattern only and at most 20 such lines per minute
- `stopping …` and `stopped` on shutdown

The relay takes a SHA-256 checksum of every attachment part as it arrives and reads all parts again in the background, at most 16 MiB a second and each part once per `BLOB_CHECK_DAYS`. A part whose bytes no longer match, confirmed by a second read, is removed and logged as `damaged blob removed …`; the next device that still holds the file notices within an hour that the part is gone and uploads it again. A part that is missing or cannot be read is never removed by the check, so an unmounted volume loses nothing; it only shows up as `unreadable_blobs` in the minute line and in `check-blobs`. Parts stored before this check existed get their checksum on the first pass.

On `docker compose stop`, `restart` or an update, the relay stops accepting connections, closes the sync connections and gives running requests such as uploads up to 30 seconds to finish. Compose waits 40 seconds before it ends the process.

### Updating

```sh
git pull
docker build -f deploy/Dockerfile -t kladde-relay .
cd deploy
docker compose up -d
```

Database migrations run automatically at startup. The relay keeps attachments in subfolders named after the first two characters of their id. The first start after an update from an older relay moves them there once; an older relay no longer finds them, so take a backup before you update and do not go back to an older image afterwards. If the app and the relay are too far apart in version, the app reports it and keeps your changes locally until both are updated, so update the relay together with the app.

### Running without Docker

You can also run the server behind your own TLS reverse proxy:

```sh
cargo build --release --locked -p kladde-server
./target/release/kladde-server init-setup /var/lib/kladde/opaque.setup
DATABASE_URL=postgresql://kladde:…@localhost/kladde \
BLOB_DIR=/var/lib/kladde/blobs \
OPAQUE_SETUP_FILE=/var/lib/kladde/opaque.setup \
./target/release/kladde-server
```

It listens on `127.0.0.1:7341` by default and needs PostgreSQL. The proxy must terminate HTTPS and support WebSockets (`/v1/sync`). Only set `TRUST_FORWARDED_FOR=1` if the proxy replaces `X-Forwarded-For` with the real client IP. Otherwise clients could choose their own IP for rate limiting. Start it with `OPEN_REGISTRATION=1` while you create accounts. Allow it enough open files, for example `ulimit -n 65536`: every connection, sync socket and attachment transfer holds one or two.

## Building the app

**Requirements:** macOS with Xcode, Node 24+, pnpm 11.25.0 and Rust via rustup.

```sh
pnpm install --frozen-lockfile
pnpm tauri dev
```

App builds download the [LiteRT-LM](https://github.com/google-ai-edge/LiteRT-LM) runtime for the on-device AI once, check its SHA-256 and keep it in `.tools/`. The AI models themselves are downloaded in the app.

**macOS app** (signed with your own identity):

```sh
APPLE_SIGNING_IDENTITY="Apple Development: Name (TEAMID)" APPLE_TEAM_ID=TEAMID sh scripts/build-macos-local.sh
open target/release/bundle/macos/Kladde.app
```

With `APPLE_TEAM_ID` the build includes the Finder extension for the Drive and the app group `TEAMID.de.kladde.notebook` it shares with the app; without it the app is built without the extension. The Finder integration is only offered when `Kladde.app` lies in `/Applications`: the sandboxed extension checks the app's signature and cannot read an app anywhere else. macOS also asks you to allow Kladde as a file provider in System Settings before it syncs. `KLADDE_MAC_IDENTIFIER` builds under another bundle ID, for example to try a build next to an installed Kladde.

**iPhone:** set your own development team in Xcode first.

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
pnpm tauri ios run --release --open
```

## Tests

```sh
pnpm lint && pnpm test
pnpm exec playwright install webkit && pnpm e2e
cargo test --locked --workspace
python3 scripts/licenses.py --check
```

The fuzz targets in `fuzz/fuzz_targets` cover the code that reads untrusted input: relay messages, envelopes and sync cursors, encrypted files and backups, web pages and addresses for clips, Yjs updates, notebook restores and searches, office documents, download names, and the texts, image labels and thumbnails that one device derives from a Drive file for the others. They need a nightly toolchain and cargo-fuzz:

```sh
rustup toolchain install nightly
cargo install --locked cargo-fuzz@0.13.2
FUZZ_SECONDS=300 sh scripts/fuzz.sh
sh scripts/fuzz.sh clip_html notebook
```

Without arguments the script runs every target for `FUZZ_SECONDS` (60 by default). New inputs land in `fuzz/corpus/`, which git ignores. Inputs worth keeping, such as past crashes, go into `fuzz/seeds/<target>/`; `fuzz/dicts/` holds the dictionaries.

## License

[AGPL-3.0](LICENSE)
