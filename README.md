<div align="center">

<img src="apps/kladde/icon.svg" width="96" alt="Kladde app icon">

# Kladde

**An encrypted, local-first notebook and file storage for Mac and iPhone.**

![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-2f6f9f)

<a href="https://apps.apple.com/de/app/kladde-notizbuch/id6838024441"><img src="https://toolbox.marketingtools.apple.com/api/v2/badges/download-on-the-app-store/black/en-us" alt="Download on the App Store" width="200"></a>

Available in the App Store in Germany only, or [build it yourself](#building-the-app).

</div>

Pages, databases, files and the search index are stored encrypted on the device. Your own devices can sync through a relay you host yourself or through iCloud, which only ever see encrypted data.

Kladde runs on Macs with macOS 26 or later and on iPhones with iOS 26 or later, in German and English. Windows and Android are planned.

![A page in Kladde on the Mac](docs/screenshots/editor.png)

## Contents

- [Features](#features)
  - [Writing](#writing)
  - [Databases](#databases)
  - [Files and capture](#files-and-capture)
  - [Drive](#drive)
  - [Drive in the Finder](#drive-in-the-finder)
  - [Search](#search)
  - [AI](#ai)
  - [Sync](#sync)
- [Screenshots](#screenshots)
- [How the encryption works](#how-the-encryption-works)
  - [Primitives](#primitives)
  - [On the device](#on-the-device)
  - [Account keys](#account-keys)
  - [Workspaces, pages and updates](#workspaces-pages-and-updates)
  - [Devices and sessions](#devices-and-sessions)
  - [Changing the password, recovery and removing devices](#changing-the-password-recovery-and-removing-devices)
  - [What the relay can see](#what-the-relay-can-see)
  - [iCloud sync](#icloud-sync)
- [Self-hosting the relay server](#self-hosting-the-relay-server)
  - [Requirements](#requirements)
  - [Setup](#setup)
  - [What the Compose setup runs](#what-the-compose-setup-runs)
  - [Connecting the app](#connecting-the-app)
  - [Configuration](#configuration)
  - [Registration](#registration)
  - [Backups](#backups)
  - [Logs and stopping](#logs-and-stopping)
  - [Updating](#updating)
  - [Running without Docker](#running-without-docker)
- [Building the app](#building-the-app)
  - [Mac app](#mac-app)
  - [iPhone app](#iphone-app)
  - [iCloud](#icloud)
- [Tests](#tests)
  - [Fuzzing](#fuzzing)
- [Repository layout](#repository-layout)
- [License](#license)

## Features

### Writing

- **Notebooks** with nested pages, favorites and a trash, and tabs on the Mac
- **Block editor** with a `/` menu, formatting bar, headings, callouts, toggle lists, code blocks, tables, checklists, text colors and dates
- **Links** to pages, single blocks and Drive files that always show the current title. Each page lists the pages that link to it.
- **Page options**: cover image and icon, full width, outline, word count, print or save as PDF
- **Templates**: Meeting and Journal are built in, and any page can be saved as a template
- **Version history** for pages, databases and rows: versions are saved automatically, can be named and compared with the current state, and a whole page or single blocks can be restored
- **Snapshots** of all notebooks on the device, kept for up to five weeks. A restored snapshot wins over sync and keeps the device's current sign-in.

On the Mac, `⌘?` lists every keyboard shortcut.

### Databases

- **Views**: table, board, list, gallery and calendar, each with its own filters, sorting and grouping
- **Properties**: text, number, select, multi-select, status, date, checkbox, URL, email, phone, person, relation, rollup, formula, created and edited time, unique ID and button
- **Filters and summaries**: filter groups with AND/OR, sorting by several properties, summaries per column and color rules for rows
- **Formulas** with a live preview, and number formats with currencies, percent and bars
- **Automations** that run when a row is created or changed, or when a button is pressed. They can set, clear, copy, shift or increment values, toggle checkboxes, append text, add or remove options and compute formulas.
- **Inline databases** below the text of any page, resizable on the Mac

### Files and capture

- **Attachment viewer** for images, PDFs, audio and video. Draw, highlight and add arrows, boxes and text on images and PDFs; crop, rotate and flip images; rotate, move and delete PDF pages. PDFs larger than 256 MiB open read-only.
- **Quick notes**: `⌘⌥⇧N` opens a capture box anywhere on the Mac, for text, links, files and voice notes
- **Share sheet** on the iPhone for up to 20 files, images or videos, text or a web page. Kladde saves them to quick notes, web clips, a new page, the end of an existing page, a new database row or a Drive folder, and suggests the places you used last.
- **Web clips** from the iPhone share sheet or from a browser extension for Chrome, Edge, Brave and Vivaldi on the Mac: the article, the whole page, a selection or a link, and in the browser also images and screenshots. Clips become rows in a "Web clips" database.
- **Audio notes**, recorded and transcribed on the device with live text. Existing audio files can be transcribed too.
- **Shortcuts, Siri and Spotlight** on Mac and iPhone: create a quick note or a page, append to a page, find pages and get their text without opening the app, or open a page, the search, the quick capture or an audio recording
- **Import**: Markdown as pages, CSV as databases, Notion exports as zip or folder, whole folders with their structure, and PDFs, images, text and Office files as attachments
- **Export**: a notebook as Markdown and CSV, a single page as Markdown, or an encrypted backup with all attachments

### Drive

The Drive stores files of any kind next to the notebooks, encrypted like everything else. It works without an account and syncs like a notebook, through the relay or iCloud. On the Mac it opens from the sidebar (`⌘⇧D`), on the iPhone from its own tab.

- **Browse** all files, recent files, files available offline and the trash, as a list or a grid, grouped by kind or date, with a folder tree, an info panel, drag and drop and undo
- **Search** by name, by text in PDFs, scans, images and Office files, and by what photos show, with filters for kind, date and size. Drive results also appear in `⌘K`.
- **Previews and thumbnails** are made on the device. On the Mac, Quick Look opens Office, iWork and other formats.
- **Versions**: upload a new version of a file, restore or delete older ones. Older versions are kept for a set time, 30 days by default.
- **Conflicts**: when two devices change the same file, keep one of the two or both
- **PDF editing** in the viewer saves a new version of the file
- **Offline**: the Mac keeps all files by default, the iPhone keeps the files you mark and a cache of limited size. Downloads over mobile data can be limited.
- **On the iPhone**: add photos and files, or scan documents into a searchable PDF. Uploads continue in the background.
- **In pages**: link to a Drive file or insert a copy of it. The Drive shows where a file is linked.
- **Transfers** with progress per file, pause, cancel and retry
- **Backup** to a password-encrypted file with every file and its versions, including files that are only on the server
- **Files up to 64 GiB**

### Drive in the Finder

On the Mac, the Drive can appear as a location in the Finder, like other cloud storage. This is optional.

- Files are downloaded when you open them. What you add, change, move or delete in the Finder is synced through Kladde. Deleted items go to the Drive's trash.
- Files marked as available offline stay downloaded. Other downloads are removed after 7, 30 or 90 days without use (30 by default), or never.
- A cloud marks files that are not on the server yet.
- Kladde keeps syncing with its window closed and after `⌘Q`, and shows an icon in the menu bar from which you open or quit it. While only the menu bar icon is left, the Dock icon is hidden.
- While Kladde is quit, nothing is synced and the Finder says so. What you change there in the meantime is synced after the next start.

The setting appears when `Kladde.app` is in `/Applications` and the Mac has a Drive. Kladde must then be allowed as a file provider in System Settings, which the app links to.

### Search

- **Full-text search** (`⌘K`) across pages, databases, attachments and the Drive, including PDFs, scans, images and Office files. Text recognition runs on the device, and photos are also found by what they show.
- **Semantic search** that finds pages and files by meaning, with EmbeddingGemma 2 running on the device. Off by default, switched on per notebook and for the Drive.
- **Find and replace** in a page (`⌘F`), and find inside a PDF or image in the viewer

### AI

AI is optional and off by default. It is switched on per notebook.

- **On-device AI** with Gemma 4 on Mac and iPhone. You download the model once (E2B, 2.6 GB, or E4B, 3.7 GB); after that nothing leaves the device.
- **Cloud AI** with your own key through OpenRouter, Anthropic, OpenAI or any OpenAI-compatible server such as Ollama. Web search works with OpenRouter, Anthropic and OpenAI.
- **Assistant** that searches, reads, writes and organizes pages and databases, with citations from your notebook. You choose whether it only reads, suggests changes for you to review, or applies them. The on-device model only reads or suggests. With your permission it can also search, read and sort files in the Drive.
- **Inline AI** on selected text or an empty line (`⌘J`): improve, fix spelling, shorten, expand, simplify, change the tone, translate, explain, find action items or outline
- **Instructions, templates and memories** for the AI are pages of their own in each notebook
- **Control**: pages and their subpages can be excluded from AI. Changes made by the AI are saved as a version first and can be undone. Runs stop at a step limit and a cost limit.

> [!NOTE]
> With a cloud provider, the content the AI works with is sent in plaintext to that provider, and with OpenRouter also to the model's provider. On OpenRouter, Kladde uses only providers without data retention by default. With the on-device models the content stays on the device.

### Sync

Sync is optional and end-to-end encrypted (see [How the encryption works](#how-the-encryption-works)). An account syncs through one of two backends:

- **Own Kladde server:** a relay you host yourself, which only stores and forwards encrypted data. See [Self-hosting the relay server](#self-hosting-the-relay-server).
- **iCloud:** Kladde's private CloudKit database in your iCloud account, without a server of your own. Builds offer it only when they were made with an iCloud container. See [iCloud sync](#icloud-sync).

Both sync notebooks, databases and the Drive. Each device chooses which notebooks it syncs and whether it syncs the Drive. Devices can be listed and removed, notebooks removed from sync, and the account deleted together with its synced data. Signing out ends sync on a device: its notebooks stay or are removed, as you choose, and the Drive leaves the device with the account. After deleting the account, the notebooks and the Drive files already on the device stay. An account cannot be moved between the relay and iCloud yet.

## Screenshots

### Files in the Drive

![A Drive folder with photos, a PDF and an audio file on the Mac](docs/screenshots/drive.png)

### One search for pages and files

![Search results from a page, a photo and a PDF in the Drive](docs/screenshots/search.png)

### Database views

<table>
  <tr>
    <td><img src="docs/screenshots/database-table.png" alt="Table view of a projects database"></td>
    <td><img src="docs/screenshots/database-board.png" alt="Board view of the same database, grouped by status"></td>
  </tr>
  <tr>
    <td align="center">Table view</td>
    <td align="center">Board view, grouped by status</td>
  </tr>
</table>

### Dark mode

![The same page in dark mode](docs/screenshots/editor-dark.png)

### On the iPhone

<p align="center">
  <img src="docs/screenshots/iphone-home.png" alt="Home screen on the iPhone" width="250">
  &nbsp;
  <img src="docs/screenshots/iphone-page.png" alt="A page on the iPhone" width="250">
  &nbsp;
  <img src="docs/screenshots/iphone-drive.png" alt="A Drive folder on the iPhone" width="250">
</p>

## How the encryption works

Kladde works fully offline. Sync is optional, and the relay server is treated as untrusted: it stores and forwards data, but it can neither read it nor change it unnoticed. All cryptography lives in [`crates/kladde-crypto`](crates/kladde-crypto), account and key handling in [`crates/kladde-sync/src/account`](crates/kladde-sync/src/account).

### Primitives

| Purpose | Algorithm |
| --- | --- |
| Symmetric encryption | XChaCha20-Poly1305 (192-bit random nonces), STREAM construction for files and backups |
| Key derivation | HKDF-SHA256 with a separate label per purpose (`kladde/v1/doc`, `kladde/v1/file`, …) |
| Signatures | Ed25519 (strict verification) |
| Password login | OPAQUE (Ristretto255, 3DH, SHA-512) |
| Password hashing | Argon2id, 64 MiB, 3 iterations, 1 lane |
| Recovery phrase | BIP39, 24 words (256 bits) |
| Local database | SQLCipher |
| iPhone share extension | ChaCha20-Poly1305 for shared items, AES-256-GCM for the place catalog (CryptoKit) |

Key material in the Rust core is kept in zeroizing buffers and wiped from memory after use.

### On the device

- **Notebook database:** everything except the encrypted attachment contents (pages, databases, versions, search index, sync state, the account keys, the attachment keys) lives in a SQLCipher database. Its 256-bit key is generated randomly on first launch and stored in the Keychain. On the iPhone and in Mac builds with a provisioning profile, such as the App Store version, it is marked "accessible when unlocked, this device only". Other Mac builds keep it in the file-based login keychain.
- **Backups of the device:** on the iPhone the whole data folder is excluded from iCloud and computer backups, because the database could not be opened on another device without its key. On the Mac, Time Machine includes the encrypted database but not the attachment parts and snapshots.
- **Attachments:** every file is split into parts of up to 8 MiB. Each part gets its own random 256-bit key and is encrypted in 64 KiB chunks (XChaCha20-Poly1305 STREAM). Truncating, reordering or swapping chunks makes decryption fail. The encrypted parts are stored as separate files (`0600`, in a `0700` folder excluded from backups) next to the database, while their keys stay in the database.
- **Deleting attachments:** deleting an attachment removes its key from the database. Local snapshots are copies of the encrypted database and still hold the key, so the encrypted parts are kept until no snapshot refers to them.
- **Share sheet (iPhone):** the share extension cannot open the database. It encrypts what you share with its own key from the shared Keychain ("this device only") and writes it to the app group folder, protected by iOS file protection and excluded from backups, until the app files it. While the extension reads a shared file, a plaintext copy sits in its temporary folder. To offer places, the app writes a catalog with the titles of notebooks, pages, databases and folders to the app group, encrypted under another Keychain key. The extension itself only remembers the IDs of the places you used.
- **Browser clips (Mac):** the browser extension talks to Kladde through native messaging. Kladde checks the browser's code signature and the extension ID, then encrypts the clip with a separate Keychain key and writes it with `0600` permissions until the app imports it.
- **Shortcuts:** the actions run inside the app, so nothing is stored outside the notebook database. Every action needs the device to be unlocked, and a shortcut only receives what the action returns: the title and notebook of a page, or its text when the shortcut asks for it.
- **Drive in the Finder:** the Finder extension holds no keys and never talks to the relay. It asks the running app over an XPC connection that the app opens to it through macOS's File Provider service. macOS checks the code signature of the other side (same team, expected bundle ID) for every message and ends the connection if it does not match, so another program can neither pose as the extension nor as the app. When the extension needs the connection, it only sends a signal without content. The extension never starts the app: on quitting, Kladde disconnects the Finder location with a note and reconnects it on the next start. File contents pass through a private folder (`0700`, excluded from backups) in that group folder: a file from the Finder is removed once it is stored encrypted, a file for the Finder is handed to macOS, and leftovers are removed after an hour. Files you open in the Finder are stored by macOS in plaintext in its cloud storage folder, as with any other provider; the encrypted parts and their keys stay where they are.
- **Quick Look (Mac):** to preview a Drive file with Quick Look, Kladde writes a plaintext copy to a private folder (`0700`, excluded from backups) and removes it again.
- **Background uploads (iPhone):** when you leave the app, waiting Drive parts are handed to iOS to upload in the background. They are written to a private folder in the same encrypted form the relay receives, and iOS gets the session token for these requests.
- **AI keys:** API keys for cloud AI are stored in the Keychain.
- **Encrypted backups:** exported backups of a notebook or the Drive are encrypted with a key derived from a backup password (12 to 1024 bytes) via Argon2id and a random salt. The file header is authenticated, so a backup cannot be relabelled for a different notebook.

### Account keys

Creating an account generates these keys on the device:

```
password ──OPAQUE──▶ export key ─┐
                                 ├─wraps─▶ master key ─wraps─▶ identity key (Ed25519)
recovery phrase (24 words) ──────┘                     └─────▶ workspace key sets
          └──derives──▶ recovery proof key (Ed25519)
```

- **Password:** Kladde uses OPAQUE, so the password never leaves the device, not even as a hash. The server stores an OPAQUE record that it cannot use to log in itself. Guessing the password offline would require both a copy of the database and the server's OPAQUE key, and each guess still costs a full Argon2id run. The login also yields an *export key* that only the client knows.
- **Recovery phrase:** 24 random words, shown once when you create the account. The app asks you to confirm two of them. They are a second, independent way to unlock the master key. The phrase also derives a signing key whose public half the server stores, so a recovery has to be signed by someone who knows the phrase.
- **Master key:** random, encrypted twice: once with the export key, once with the recovery phrase. The server only stores these encrypted copies.
- **Identity key:** signs device certificates. Its public half is stored on the server and must match the decrypted private key, otherwise login fails.

Every wrapped key is bound to its account or workspace ID and purpose as additional authenticated data. The server cannot move a key from one slot to another or hand you a key that belongs to a different account.

> [!IMPORTANT]
> If you lose **both** the password and the recovery phrase, the data on the server cannot be decrypted by anyone. The copy on your devices stays readable.

### Workspaces, pages and updates

- Each workspace (a notebook or the Drive) has a **key set**: a list of epochs, each consisting of a random 256-bit key and the public identity key that was valid at the time. New content is always encrypted with the latest epoch. Older epochs are kept so the history stays readable.
- Each page gets its own key, derived with HKDF from the epoch key and the page ID.
- Every change is sent as a signed **envelope**:
  - The content is padded with the Padmé scheme before encryption, so the server only learns approximate sizes.
  - The header (version, kind, workspace, page, epoch, snapshot, device, counter, hash of the previous envelope, nonce) is authenticated as additional data.
  - Header and ciphertext are signed by the device key.
- When receiving an envelope, the app checks the device certificate against the identity key, the signature, the expected workspace, page and epoch, the per-device counter and the hash chain. A server cannot forge, replay, reorder, drop single updates from the middle of a chain or move them to another page without the app noticing.
- Attachments uploaded to the relay contain the encrypted file plus its file key, encrypted with the page key. Shared page versions are stored the same way.
- A page lists the SHA-256 of the attachment parts and shared versions it refers to, and a Drive file lists the hash of every part of each of its versions. A part listed with a hash has to match it before it is stored, shown or indexed, so replacing it requires a device that can sign page changes; the workspace keys of a removed device are not enough. A download that neither the page nor its local history lists is refused.
- Text a device recognizes in an attachment (OCR, PDF and Office text) is uploaded as an extra encrypted attachment, so your other devices can search the file without downloading and recognizing it again. It is signed by the device key and carries the device certificate. Other devices only accept it if the certificate is valid for the current identity key and the signature covers this workspace, page, file and epoch; otherwise they recognize the text themselves. After a key rotation, devices upload their texts again under the new identity. The relay can read which page and file a text belongs to, but not the text.
- Deleting pages sends a request signed by the device key, with a signature for each page. The relay keeps these signatures and passes them on with the deletion. Other devices only remove their copy if the signature comes from a device whose certificate is valid for the current identity key. A deletion the relay reports without such a signature is ignored: the page stays on the device and no longer syncs.
- A notebook can be removed from the relay on its own. The request has to be signed by a device key, like deleting pages and attachments, so a stolen session token is not enough. The relay then deletes the notebook's pages, history and attachments and frees their storage. The notebook the account was created with stays, because its key set is part of the account keys. Devices that still have the notebook keep their copy: their next sync is refused, and they show the notebook as one that only exists on that device. If it is uploaded again, it gets a new key set and every device merges its copy into it.

### Devices and sessions

- Every device generates its own Ed25519 key. The account's identity key signs a certificate for it at sign-in.
- The server issues a session token valid for 24 hours. It only stores a SHA-256 hash of the token. Devices renew their session by signing a fresh challenge with their device key.
- Sign-in attempts for an existing username are limited to 10 per 15 minutes. With `TRUST_FORWARDED_FOR=1`, this limit applies to each client IP (one /64 network for IPv6), and all networks the account has not used in the last seven days share another limit of 50 per 15 minutes. Someone who only knows your username can therefore not lock you out where your devices sync. The relay keeps up to 16 such networks per account in memory only. Without `TRUST_FORWARDED_FOR`, it cannot tell clients apart, and all of them share the 10 attempts.
- With `TRUST_FORWARDED_FOR=1`, the relay also allows at most 30 sign-in, registration, recovery and session starts per minute from one client IP.

### Changing the password, recovery and removing devices

Changing the password, recovering with the phrase or removing a device triggers a full key rotation on the device. All three need a new password; when you change it or remove a device, the app refuses the current one, so a removed device cannot sign in again with a password it may know.

1. A new master key, identity key and recovery phrase are generated.
2. Every workspace key set gets a new epoch with a fresh key.
3. For every notebook, the device signs a **closing list** with the new identity key. For devices whose certificate it verifies against the current identity, it takes the last entry of their chain as the relay reports it. For older chains, it takes over exactly the entries of the closing lists that are valid now, never more, so the relay cannot slip in what a device removed earlier wrote after its removal.
4. The new key material and the closing lists are uploaded in a single request, signed with the old identity key, or with the recovery proof key when you recover with the phrase. The relay refuses it if a notebook changed after the chains were read; the device then starts over. Meanwhile the relay accepts no changes to the account for up to three minutes, so a device that is being removed cannot keep getting in the way.
5. The server marks all devices as revoked and deletes all sessions.

The old phrase stops working and every device has to sign in again. When a device that already knows the account signs in again, it checks that the new key sets continue the old ones. A server that tries to swap in keys of its own is rejected. Until the server has confirmed a rotation, sync stays paused.

After a rotation, an entry certified under an earlier identity key is only accepted if its chain ends exactly at an entry on a closing list signed by the current identity. A removed device still knows the old identity key, but it cannot add anything to the history, not even together with the relay. Everything written before the rotation stays readable, also on a device that signs in for the first time, for example after recovering with the phrase. The relay only stores closing lists that name each chain end once and in order, and the lists a single device signs take at most 4 MiB across all notebooks.

### What the relay can see

The relay **cannot** see page content, titles, database entries, file names, file contents, recognized text, search terms or the local search index.

To work, it **does** see:

- your username and IP address, public keys and device certificates
- device, workspace, page and file IDs, whether a workspace is a notebook or the Drive, and which attachment parts and texts belong to which page or file
- the size of every attachment part (parts are not padded) and the approximate size of every page change
- when and how often something changes, when a device was last active, and how much storage an account uses

When you remove a notebook from the server, the relay deletes what it stored for it, but it sees which workspace ID was removed and when. A notebook that is uploaded again keeps its ID, so the relay can tell it is the same one.

For the Drive, the relay also sees how many 8 MiB parts each file has. The device that holds a file's parts derives its search data once (recognized text, image labels and a small thumbnail) and uploads it encrypted like the file itself, padded to a rounded size. The relay therefore sees one or two extra blobs per file, never the text, the labels or the picture.

### iCloud sync

Instead of a relay, devices can sync through Kladde's private CloudKit database in your iCloud account. An account uses either a relay or iCloud; the relay works exactly as described above. Builds offer iCloud only when they were made with an iCloud container (see [iCloud](#icloud)).

- **Same data:** iCloud receives the same encrypted updates, snapshots, attachment parts, texts, signed deletions and closing lists the relay would. Each notebook and the Drive get two record zones of their own, plus one zone for the account. Besides the encrypted data, record names and fields only hold IDs, sequence numbers, sizes, digests, certificates and signatures, never content, titles or file names.
- **Password and recovery phrase:** without a server there is no OPAQUE, so the master key is stored in iCloud wrapped twice: with a key derived from your Kladde password via Argon2id (128 MiB, 4 passes, random salt) and with the recovery phrase. Whoever obtains this record, Apple or someone with access to your Apple Account, can try passwords offline at the cost of one Argon2id run per guess. Choose a long password; the app requires at least 12 characters.
- **Checks on the devices:** what the relay enforces, each device does itself with conditional, atomic CloudKit saves: one sequence number per change, no duplicated pushes, history kept from the last checkpoint on, deletions and notebook removals only with a device signature. As with the relay, a change is only accepted if it is signed by a device whose certificate is valid for the current identity key, and a device only accepts notebook keys that continue the keys it already holds.
- **Changing the password, recovery and removing devices** work as described above; the device writes the closing lists and the new keys to iCloud itself. Remove a device from your Apple Account before you remove it in Kladde: while it is signed in there, it can keep writing records and block the key change. The other devices discard what it writes, but an affected page stops syncing. Every device checks on each connect whether it was removed.
- **Your Apple Account:** Kladde remembers which Apple Account iCloud sync was set up with and checks it before it talks to CloudKit. If another Apple Account signs in, sync stops instead of uploading into it. Signing in with the earlier account resumes sync; to move to the new account, sign out and set up iCloud sync again.
- **Changes from other devices** arrive through silent pushes from a CloudKit subscription. Their delivery is not guaranteed, so while the app is open it also asks CloudKit every 2 to 30 seconds which notebooks and which Drive changed, and syncs only those. A push that reaches the iPhone while Kladde is in the background syncs the changed notebooks and the Drive right away.
- **Pausing and resuming:** when you leave the app on the iPhone or quit it on the Mac, Kladde first sends what is not uploaded yet (on the Mac for at most five seconds) and pauses longer syncs at the next safe point. They continue where they stopped when you return, the Mac wakes, the network comes back or iCloud is available again. Long change lists are saved page by page, so an interrupted read continues from the last page, even after a restart. While iCloud is only temporarily unavailable, for example until you confirm your Apple Account password, sync pauses instead of reporting that you are signed out.
- **Background uploads (iPhone):** waiting Drive parts are handed to long-lived CloudKit operations that keep running after you leave the app, following the cellular and Low Data Mode settings. When you return, Kladde checks which parts arrived.
- **Deleted iCloud data:** if Kladde's data in iCloud is deleted, for example in the iCloud settings, everything stays on the device and Kladde asks whether to upload it again or turn sync off.

Apple, or anyone with access to your Apple Account, **cannot** read anything the relay cannot read. They **can** see the same kind of metadata (IDs, sizes, when something changes, how much is stored), and they can delete or damage records. Kladde rejects records it cannot verify, and the copies on your devices stay.

## Self-hosting the relay server

You only need a relay if you want to sync between devices. One relay can serve any number of accounts.

### Requirements

- A Linux server with Docker and the Docker Compose plugin. A small VPS is enough.
- A domain or subdomain (for example `sync.example.org`) whose A/AAAA record points to the server.
- Ports 80 and 443 reachable from the internet. Caddy uses them to obtain and renew the Let's Encrypt certificate.

The app only connects to `https://` addresses, so a valid certificate is required.

### Setup

There is no prebuilt image. Build it from the repository root:

```sh
git clone https://github.com/ldeutschland/kladde.git
cd kladde
docker build -f deploy/Dockerfile -t kladde-relay .
```

Create the configuration, set your domain and generate the database password:

```sh
cd deploy
cp .env.example .env
sed -i "s/^DOMAIN=.*/DOMAIN=sync.example.org/" .env
sed -i "s/^POSTGRES_PASSWORD=.*/POSTGRES_PASSWORD=$(openssl rand -hex 32)/" .env
chmod 600 .env
```

Use a hex password like this one. It ends up in the database URL, where special characters would break the connection.

Generate the OPAQUE server key once:

```sh
docker compose run --rm --no-deps setup
```

The key is written to `/data/opaque.setup` in the `data` volume, without network access. The step refuses to overwrite an existing key.

> [!WARNING]
> Never regenerate `opaque.setup` on a running relay. No existing account could log in afterwards.

Start everything and check that the relay answers:

```sh
docker compose up -d
curl -i https://sync.example.org/health
```

The health check responds with `204 No Content`. The database schema is created on first start.

### What the Compose setup runs

| Service | Role |
| --- | --- |
| `caddy` | TLS termination and reverse proxy, the only service with public ports (80, 443) |
| `relay` | The Kladde server: read-only file system, no capabilities, `no-new-privileges`, runs as an unprivileged user |
| `postgres` | Accounts, encrypted key bundles, encrypted updates. Only reachable on an internal network without internet access |
| `setup` | One-off job that generates the OPAQUE key |
| `upkeep` | One-off jobs of `backup.sh` and `restore.sh` that copy the key and the attachments, without network access |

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

Each account can hold at most 16 sync connections, 8 uploads and 16 downloads at the same time. Apart from the sign-in limits described under [Devices and sessions](#devices-and-sessions), the relay does not limit how many requests a client sends. If you need that, set it up in your reverse proxy.

### Registration

The relay refuses new accounts unless registration is open, including the very first one. To create accounts, set `OPEN_REGISTRATION=1` in `.env` and apply it:

```sh
sed -i "s/^OPEN_REGISTRATION=.*/OPEN_REGISTRATION=1/" .env
docker compose up -d
```

Create the accounts in the app, then close registration again the same way with `OPEN_REGISTRATION=0`. Logins, recovery and sync keep working while registration is closed.

> [!CAUTION]
> Anyone who can reach the server can register while registration is open, and the storage quota is unlimited unless you set `ACCOUNT_QUOTA_BYTES`. Keep it open only as long as you need it.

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

Your devices keep a full copy of their data, so the relay is not your only copy. After restoring an older server state, run **Repair sync** in the app on every device. It uploads what the server is missing. A backup from before you removed a device still lists that device as signed in, so remove it again.

Without Docker the same steps are `pg_dump --format=custom`, a copy of `opaque.setup` and `kladde-server mirror-blobs "$BLOB_DIR" <backup>/blobs`. To restore, stop the relay, then run `pg_restore --clean --if-exists --no-owner --single-transaction`, copy `opaque.setup` back, run `kladde-server mirror-blobs <backup>/blobs "$BLOB_DIR"` and `kladde-server check-blobs repair`. `scripts/test-relay.sh` runs this round trip against a disposable database.

### Logs and stopping

The relay writes a few plain lines to its standard error, which `docker compose logs relay` shows. They never contain usernames, addresses, notebook or file identifiers:

- `listening on …` at start, with whether registration is open and the limits in force
- one `minute …` line for every minute with traffic: requests, refused (4xx), throttled (429), full (507) and failed (5xx) answers, uploaded and downloaded bytes, damaged and unreadable parts the background check found, and how many sync connections and transfers are open
- `failed <method> <route> status=…` for a request the relay could not serve, with the route pattern only and at most 20 such lines per minute
- `stopping …` and `stopped` on shutdown

The relay takes a SHA-256 checksum of every attachment part as it arrives and reads all parts again in the background, at most 16 MiB a second and each part once per `BLOB_CHECK_DAYS`. A part whose bytes no longer match, confirmed by a second read, is removed and logged as `damaged blob removed …`; the next device that still holds the file notices within an hour that the part is gone and uploads it again. A part that is missing or cannot be read is never removed by the check, so an unmounted volume loses nothing; it only shows up as `unreadable_blobs` in the minute line and in `check-blobs`.

On `docker compose stop`, `restart` or an update, the relay stops accepting connections, closes the sync connections and gives running requests such as uploads up to 30 seconds to finish. Compose waits 40 seconds before it ends the process.

### Updating

```sh
git pull
docker build -f deploy/Dockerfile -t kladde-relay .
cd deploy
docker compose up -d
```

Database migrations run automatically at startup. Take a backup before you update, because an older image may not read data that a newer one has migrated. If the app and the relay are too far apart in version, the app reports it and keeps your changes locally until both are updated, so update the relay together with the app.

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

It listens on `127.0.0.1:7341` by default and needs PostgreSQL. The proxy must terminate HTTPS and support WebSockets (`/v1/sync`). Only set `TRUST_FORWARDED_FOR=1` if the proxy replaces `X-Forwarded-For` with the real client IP; otherwise clients could choose their own IP for rate limiting. Start it with `OPEN_REGISTRATION=1` while you create accounts. Allow it enough open files, for example `ulimit -n 65536`: every connection, sync socket and attachment transfer holds one or two.

## Building the app

**Requirements:** macOS with Xcode, Node 24 or newer, pnpm 12.29.0 and Rust via rustup.

```sh
pnpm install --frozen-lockfile
pnpm tauri dev
```

App builds download the [LiteRT-LM](https://github.com/google-ai-edge/LiteRT-LM) runtime for the on-device AI once, check its SHA-256 and keep it in `.tools/`. The AI models themselves are downloaded in the app.

### Mac app

Signed with your own identity:

```sh
APPLE_SIGNING_IDENTITY="Apple Development: Name (TEAMID)" APPLE_TEAM_ID=TEAMID sh scripts/build-macos-local.sh
open target/release/bundle/macos/Kladde.app
```

| Variable | Effect |
| --- | --- |
| `APPLE_SIGNING_IDENTITY` | Required. The identity the app is signed with |
| `APPLE_TEAM_ID` | Builds the Finder extension for the Drive and the app group `TEAMID.de.kladde.notebook` it shares with the app. Without it, the app is built without the extension |
| `KLADDE_MAC_PROVISIONING_PROFILE` | Provisioning profile of the app. With it, the database key is stored in the Data Protection keychain, without it in the login keychain. Needs `APPLE_TEAM_ID` |
| `KLADDE_MAC_DRIVE_PROVISIONING_PROFILE` | Provisioning profile of the Finder extension |
| `KLADDE_MAC_IDENTIFIER` | Another bundle ID, for example to run a build next to an installed Kladde. Needs `APPLE_TEAM_ID` |
| `KLADDE_ICLOUD_CONTAINER` | Offers [iCloud sync](#icloud-sync) with this CloudKit container, for example `iCloud.de.kladde.notebook`, and adds the iCloud and push entitlements. Needs `APPLE_TEAM_ID` and a provisioning profile that allows the container |
| `KLADDE_ICLOUD_ENVIRONMENT` | `Development` or `Production` (the default): the CloudKit environment of this build. The push environment comes from the provisioning profile, so a build with a development profile can use Production too |

The Finder integration is only offered when `Kladde.app` is in `/Applications`: the sandboxed extension checks the app's signature and cannot read an app anywhere else.

### iPhone app

Set your own development team in Xcode first.

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
pnpm tauri ios run --release --open
```

### iCloud

1. In your Apple Developer account, create an iCloud container, for example `iCloud.de.kladde.notebook`, enable iCloud with CloudKit and Push Notifications for the app IDs, and create the provisioning profiles again.
2. On the Mac, build with `KLADDE_ICLOUD_CONTAINER` set to the container in the environment of the build, and add `KLADDE_ICLOUD_ENVIRONMENT=Development` while testing. On the iPhone, add the capabilities iCloud (CloudKit, with the container), Push Notifications and Background Modes → Remote notifications to the app target in Xcode; the build takes the container from the app's entitlements, because `tauri ios` does not pass other environment variables on to Xcode. `scripts/release-ios.sh` adds them by itself for store builds when `KLADDE_ICLOUD_CONTAINER` is set. In the Development environment, CloudKit creates Kladde's record types on first use.
3. Before the first release with iCloud, and before every release that adds record types or fields, deploy the schema to Production in the CloudKit Console. Production only accepts additions: record types and fields cannot be removed there, and saving a field it does not know fails.

## Tests

```sh
pnpm lint && pnpm test
pnpm exec playwright install webkit && pnpm e2e
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
python3 scripts/licenses.py --check
```

| Script | What it tests |
| --- | --- |
| `scripts/test-relay.sh` | The relay against an empty, disposable PostgreSQL database given as `TEST_DATABASE_URL`, including a backup and restore |
| `scripts/test-postgres-container.sh` | The same against a throwaway PostgreSQL container (needs Docker) |
| `scripts/test-cloud.sh` | The sync engine's scenarios against the CloudKit relay of iCloud sync, backed by an in-memory CloudKit fake |
| `scripts/test-simulator.sh` | The iPhone tests in a booted simulator given as `SIMULATOR_ID` |
| `scripts/build-native-pair.sh`, `scripts/test-native-pair.sh` | Offline sync and encrypted restore between the Mac app and an iPhone simulator through a local relay |

### Fuzzing

The 24 fuzz targets in `fuzz/fuzz_targets` cover the code that reads untrusted input: relay messages, headers and handshakes, CloudKit records of iCloud sync, envelopes, sync cursors and key sets, wrapped keys, encrypted files and backups, items from the share extension, web pages, addresses and messages for clips, Yjs updates and snapshots, notebook restores and searches, Office documents, download names, Drive file versions, and the texts, image labels and thumbnails that one device derives from a Drive file for the others. They need a nightly toolchain and cargo-fuzz:

```sh
rustup toolchain install nightly
cargo install --locked cargo-fuzz@0.13.2
FUZZ_SECONDS=300 sh scripts/fuzz.sh
sh scripts/fuzz.sh clip_html notebook
```

Without arguments the script runs every target for `FUZZ_SECONDS` (60 by default). New inputs land in `fuzz/corpus/`, which git ignores. Inputs worth keeping, such as past crashes, go into `fuzz/seeds/<target>/`; `fuzz/dicts/` holds the dictionaries.

## Repository layout

| Path | Contents |
| --- | --- |
| `apps/kladde/src` | React renderer |
| `apps/kladde/src-tauri` | Rust core, native Apple code, the share extension and the Finder extension |
| `apps/kladde/browser-extension` | Browser extension for web clips |
| `crates/kladde-crypto` | Encryption, key derivation, OPAQUE and backups |
| `crates/kladde-store` | Local database (SQLCipher), search and Drive storage |
| `crates/kladde-sync` | Accounts, keys, the sync engine and the CloudKit relay for iCloud sync |
| `crates/kladde-protocol` | Messages between app and relay |
| `crates/kladde-files` | Text, image labels and thumbnails from PDFs, images and Office files |
| `crates/kladde-clip` | Fetching web pages and turning them into clips |
| `crates/kladde-ai` | Clients for the cloud AI providers |
| `server/` | Relay server (Rust, PostgreSQL) |
| `deploy/` | Dockerfile, Compose setup, Caddy, backup and restore |
| `fuzz/` | Fuzz targets, seed inputs and dictionaries |
| `tests/` | End-to-end tests (Playwright) and native tests |
| `vendor/yrs` | Vendored copy of yrs with local fixes |
| `scripts/` | Build, release and test scripts |

## License

[AGPL-3.0](LICENSE)
