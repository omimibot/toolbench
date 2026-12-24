# toolbench

A local workbench for Linux and Windows. Check a service, compare two files, hunt through a log or inspect an archive from one browser window. The Rust binary embeds the HTML, CSS, JavaScript and icons. It runs offline and needs no frontend build.

## Run it

Build from the repository root with stable Rust, Cargo and a native C toolchain. Copy the release binary wherever you want to run it.

### Linux

```sh
cargo build --locked --release
./target/release/toolbench --app
```

### Windows PowerShell

```powershell
cargo build --locked --release
.\target\release\toolbench.exe --open
```

With no flags, toolbench prints a loopback URL with an available port. Open that exact URL and keep the terminal running. Press Ctrl+C to shut down.

| Flag | Behavior |
| --- | --- |
| `--addr 127.0.0.1:8088` | Choose a fixed port. The default is `127.0.0.1:0`. |
| `--port 8088` | Set the loopback port. Use `0` for an available port. |
| `--open` | Open the default browser. Linux uses `xdg-open`. |
| `--app` | Try a Chrome, Chromium or Edge app window, then the default browser if no launcher starts. |
| `--no-open` | Override both launch options. |
| `--autoclean` | Enable background automatic memory cleanup on startup. |
| `--mem-threshold 80` | Trigger auto-clean when host RAM usage reaches this percentage (`50`–`95`). |
| `--mem-interval 30` | Run periodic auto-clean every N minutes (`1`–`1440`). |
| `--clean-now` | Run once and exit. Redirected output retains the original formatted JSON. |
| `--dry-run` | Preview `--clean-now` without modifying memory or deleting files. |
| `--doctor` | Report OS, architecture, Rust compiler version, config directory, companion status and memory usage. |
| `--list-tools` | Print the seven workspaces and their registered tool IDs. |
| `--clean-link URL` | Print the canonical or cleaned link offline. Quote URLs containing shell characters. |
| `--inspect-pdf PATH` | Inspect a local PDF up to 32 MiB for page objects, metadata and encryption. |
| `--json` | Emit compact JSON with `--doctor`, `--list-tools`, `--clean-now`, `--clean-link` or `--inspect-pdf`. |
| `--version` | Print the version and exit. |

Run `toolbench --help` for usage. Exit codes are `0` for success, `1` for runtime errors and `2` for usage errors.

## Workspaces

| Workspace | What you can do | Related CLI |
| --- | --- | --- |
| Home | Inspect host details, favorites and recently used tools | All seven |
| System | Monitor memory, inspect disks, find duplicates, probe services and send API requests | waitkit, dupsweep |
| Vault | Generate codes, store encrypted notes and manage encrypted backups | Built in |
| Links | Clean URLs, generate QR codes, inspect pages and fetch authorized media | Optional yt-dlp and ffmpeg |
| Studio | Explore tables, infer schemas, convert images and documents and format code | Built in |
| Analyze | Inspect logs, binary data, certificates and archives, run recipes and test regexes | ctfkit, siftlog, reproof, unpackguard, ignoreproof |
| Share | Pair nearby devices, send files or folders and optionally receive uploads | Built in |

The overview checks PATH for companion commands. The regex checker runs `reproof --format json` when available. If it cannot obtain a JSON report, it checks for nested repetitions and overlapping alternatives locally.

Use **Ctrl+K** to jump directly to a tool. For example, select Recipe, paste `SGVsbG8=`, add `b64d` and `to_hex`, then run the recipe to get `48656c6c6f`. Click a step to remove it. Edit the operation field to supply a rotation or XOR key. End binary recipes with `to_hex` or `b64e` to preserve arbitrary bytes in text output.

The Material Design 3 interface uses a navigation rail, tonal surfaces, pill indicators, filter chips, outlined inputs and inline SVG icons. Choose Google Blue, Teal, Forest Green or Violet and switch between light and dark mode. The browser stores these preferences per origin. Use a fixed port to keep them across restarts.

Select the star in a workspace header to add or remove the current tool from **Home → Favorites**. Home also shows the six most recently opened tools. Both lists store only registered IDs in browser local storage. Inputs, filenames, JWTs and secrets stay out of these lists.

## Exploring data and testing APIs

- **Studio → CSV / TSV Explorer** accepts pasted text or a file with a unique header row. Choose comma, tab, semicolon or pipe, or let Toolbench detect it. Search across columns or enter a header name to scope the filter. Sort by a column in either direction. The preview shows up to 200 matches. Statistics and CSV, JSON or Markdown downloads cover all matches among the first 5,000 data rows. Unique counts exclude empty cells. JSON keeps cell values as strings.
- **Studio → Dominant Color Palette** ranks up to eight RGB groups by visible pixel share. Transparent pixels contribute nothing. Copy the CSS `:root` variables or read HEX, RGB and HSL beside each swatch.
- **Studio → Favicon ZIP & ICO** fits one image onto transparent squares. Extract the ZIP at the site root, customize `site.webmanifest` and paste `links.html` into the page head. The bundle includes PNGs at 16, 32, 180, 192 and 512 pixels and a two-entry PNG-based `favicon.ico`. Both image tools accept PNG, JPEG, GIF or BMP up to 16 MiB, 8,192 pixels per side and 25 million pixels.
- **Studio → JSON Schema** infers Draft 2020-12 types and shared required keys from a sample. Edit the input or schema and choose **Validate** for JSON-path errors. The subset covers `type`, `required`, `properties`, `additionalProperties`, `items`, `enum`, `const`, `minimum`, `maximum`, `minLength`, `maxLength`, `pattern` (RE2), `minItems` and `maxItems`. Other keywords are ignored.
- **System → HTTP API Tester** sends GET, POST, PUT, PATCH, DELETE or HEAD with optional JSON-formatted headers and a text body. Toolbench pins the connection to a public address on port 80 or 443, bypasses proxies, returns redirects directly and keeps no cookie jar. **Allow loopback** (`allow_loopback=true`) additionally permits `127.0.0.1`, `[::1]` and `localhost` on custom ports. Use it only with trusted local servers. Private LAN, link-local, metadata and CGNAT addresses remain blocked. Requests time out after ten seconds and responses are limited to 2 MiB. Review generated curl commands before sharing them because they include supplied credentials.
- **Analyze → Regex Tester** includes a collapsible RE2 cheat sheet. Select Email, IPv4, SemVer, UUID, ISO Date or URL to populate the pattern and preview matches.

## Local search and file verification

- **System → File Search** searches each line for literal text or a regular expression. Use a filename glob such as `*.rs` and turn on **Ignore case** as needed. Results use one-based line numbers and byte columns. Hidden names are skipped by default. The search excludes `.git`, `node_modules`, symlinks and files containing a NUL in the first 4 KiB. Lower the limits under **Search limits** to scan fewer than 5,000 candidate files, 4 MiB per file or 500 matches. Partial results indicate a limit or read error.
- **System → SHA256SUMS Manifest** hashes regular files, including hidden files, in a directory on the machine running Toolbench. Copy the generated lines or select **Use for verification**. To check an existing manifest, select **Verify** and paste it. Each row reports `OK`, `MISMATCH`, `MISSING` or `UNSAFE`. Use slash-separated relative paths. Absolute paths, traversal and symlinks are unsafe. Generation skips symlinks and rejects names containing backslashes, colons or line breaks. Limits are 5,000 files, 1 GiB of file content and 2 MiB of generated text.

Both directory walks stop at 100,000 entries. Use a stable directory while scanning. The tools read files without writing a manifest to disk.

## Offline generators and network tools

- **Studio → .gitignore Generator** combines any of 12 language, operating system, container and editor presets. Shared patterns appear once under the first matching group.
- **Studio → Nginx Config Generator** builds a reverse proxy, single-page app or static site. Proxy mode accepts a host and port such as `127.0.0.1:8080`. TLS assumes certificates under `/etc/letsencrypt/live/<domain>/`. Static and single-page sites use `/var/www/<domain>`. Review paths and run `nginx -t` before reloading.
- **Studio → Template Expander** substitutes `{{user.name}}` from JSON or `${NAME}` from lines such as `NAME=Ada`. Substitution runs once, with no evaluation or shell access. Missing keys remain in the result unless **Require every key** is selected. Output is limited to 4 MiB.
- **Analyze → User-Agent Parser** estimates the browser, rendering engine, OS, device type and architecture from common tokens. User-Agent strings can omit or misrepresent these details.
- **System → IPv4/IPv6 Converter** accepts an address or an unsigned 32-bit decimal number. Inspect address scope, alternate representations and the reverse DNS name offline. The tool does not perform DNS lookups.

## Offline code, time and inspection tools

- **Studio → JSON to Types** accepts a JSON sample, an optional root name (default `Root`) and a language. Select **All languages** to switch between Go structs, TypeScript interfaces, Rust structs with Serde derives and Python 3.10+ dataclasses. Object arrays combine fields across samples. Missing or null fields become optional, mixed numbers widen to floating point and empty arrays use a generic element type. Review inferred names and types against your schema.
- **Studio → World Clock & Date Diff** converts `now`, an ISO 8601 date or timestamp, or Unix time across ten zones. Zone-free dates use UTC. Integers longer than ten digits use milliseconds. Embedded timezone rules cover machines without zone files. A fixed offset is flagged if rules cannot load. Business hours are weekdays from 09:00 until 18:00 local time. A second timestamp shows absolute elapsed time. Whole days are 24 hours each. Business days count complete days starting on UTC weekdays, without adjusting for holidays.
- **Analyze → Protobuf Wire Decoder** reads hex or Base64 without a schema. It shows possible interpretations of wire types 0, 1, 2 and 5. Nested messages are guesses. Previews cover up to 64 bytes. Limits are 1 MiB decoded, 16 levels and 1,000 fields. Decimal strings preserve 64-bit integers in the browser.
- **Analyze → PEM Key Inspector & Cert Matcher** accepts unencrypted RSA, ECDSA and Ed25519 keys. Smart Paste recognizes key headers. Copy the derived public PEM, OpenSSH line or SHA-256 fingerprint of the DER SubjectPublicKeyInfo. Add a certificate or signed CSR to compare public keys. A match does not establish certificate trust. The server handles keys in memory and never saves them to disk.
- **System → MAC Address, EUI-64 & OUI** accepts colon, hyphen, Cisco dotted and bare hex forms. Inspect address flags, modified EUI-64 and the derived IPv6 link-local address, or generate a random locally administered unicast address. The offline vendor list covers selected prefixes. Locally assigned prefixes are only hints.

## Network inspectors

**System → DNS Inspector** queries the system resolver for A, AAAA, CNAME, MX, TXT and NS records within six seconds. The CNAME result is the canonical name returned by the resolver. Each record type can report its own error.

**Analyze → TLS Inspector** accepts a public hostname on port 443 or 8443. It checks all resolved addresses, connects directly to a validated IP and uses the hostname for TLS. The eight-second connection and handshake budget includes DNS. Review the negotiated version, cipher suite, ALPN and certificate chain, including SANs, expiration and SHA-256 fingerprints. Inspection shows invalid chains alongside the verification error. These two tools send queries to your resolver and TLS inspection contacts the selected server.

## Offline developer tools

### Binary analysis, certificates and encodings

- **Analyze → Hex Viewer & Binary Diff** accepts pasted text, an upload or a regular file path on the machine running Toolbench. Files can be up to 64 MiB each. Set a decimal byte offset and page size up to 16 KiB. ASCII and hex searches cover the current page and include overlapping matches. Hex search text is limited to 64 KiB including whitespace. Expand the comparison panel to see absolute offsets of changed or extra bytes.
- **Analyze → Dev Certificate & CSR Generator** creates an Ed25519 or ECDSA P-256 key and a self-signed server certificate or signing request offline. Supply comma-separated DNS names and IPs for SANs. A blank list uses the common name. Certificates default to 365 days and accept 1–825 days. Save the unencrypted PKCS#8 key securely before opening the public PEM in the X.509 decoder. Toolbench never writes the key to disk. The SHA-256 fingerprint covers the DER certificate or CSR.
- **Analyze → Classic Encodings** supports ITU Morse, NATO phonetics, uncontracted English Braille, Bitcoin Base58, ASCII85, Vigenère with a letter key and gzip with Base64 or hex transport. Morse and NATO use a slash between words and decode to uppercase. Base58 accepts up to 12,000 source bytes or 16,384 digits. Gzip decompression stops at 4 MiB.
- **Recipe** accepts `b58e`, `b58d`, `b85e`, `b85d`, `morse_e`, `morse_d`, `nato_e`, `nato_d`, `gzip_e` and `gzip_d`. Gzip defaults to Base64. Use `gzip_e:hex` and `gzip_d:hex` for hex.

### Studio conversions

- **Animated GIF Maker** assembles 2–30 PNG, JPEG, BMP or GIF files in list order. Only the first frame of each GIF is used. Frames retain their aspect ratio and are centered on a black canvas without upscaling. Set a delay of 20–5000 ms (default 250, rounded to 10 ms) and a repeat count (zero loops forever). Each dimension defaults to a 640 px limit and can go up to 1280 px. Limits include 16 MiB per file, 64 MiB combined, a 512 MiB image processing budget and 25 million total output pixels. The `/api/convert/gif` endpoint accepts Base64 `frames`, `delay_ms`, `loop_count`, `max_width` and `max_height`. It returns `data_url` and `base64`.
- **Image Converter** crops before resizing, flipping or rotating. Enter both crop dimensions in pixels (`crop_w`, `crop_h`). The offsets (`crop_x`, `crop_y`) start at zero in the upper left. The full rectangle must fit inside the source.
- **Markdown / Text to PDF** creates a downloadable PDF 1.4 with A4 or Letter pages, margins in points and numbered footers. Markdown supports three heading levels, wrapped paragraphs, lists, fenced code and horizontal rules. Plain text keeps markup literal. The built-in fonts support printable ASCII and Latin-1 text. Unsupported characters may appear as `?`. Limits are 1 MiB of text and 500 pages.
- **HTML / SVG to JSX** converts common React and SVG attributes, HTML void tags and inline styles. Use well-formed snippets and review the output before embedding it. The converter does not sanitize untrusted markup. **CSS Formatter** beautifies or minifies CSS while retaining comments and quoted strings, and compares UTF-8 byte counts.
- **Unit Converter** shows the selected target and every equivalent in length, mass, temperature, area, volume, speed, time, angle, pressure or energy.
- **Math, Percentage & Loan Calculator** evaluates expressions locally with a 4096-byte limit and bounded nesting. Try `sqrt(81) + max(2^3, sin(pi/2))`. Angles use radians and `%` means remainder. Percentage mode shows X% of Y, the change from X to Y and X as a percentage of Y. Loan mode estimates fixed monthly payments, total payments and interest for 1–1200 months at a constant annual rate, excluding fees.
- **Slugifier & Mock Data Generator** turns titles into lowercase, hyphenated slugs, generates 1–20 Lorem ipsum paragraphs or creates 1–200 JSON or CSV records with UUIDs, example.com emails and UTC timestamps.

- **XML Formatter & Validator** formats, minifies or checks XML. It reports element and attribute counts and the decoder’s line and byte column on failure. Mixed content and namespace prefixes are preserved. Validation checks well-formedness without fetching schemas or external entities.
- **.env Diff & Redactor** compares one assignment per line, with optional quotes and an `export` prefix. The last duplicate wins. Missing, added and changed keys are relative to the original file. Copy the combined `.env.example` with every value masked, including secrets with unexpected names.
- **Docker Run to Compose** accepts a command directly or through Home → Smart Paste. It parses quoted arguments without running Docker or expanding shell variables. Check unmapped flag warnings, image and command arguments before using the YAML. Environment values and other credentials remain visible.

### Other developer tools

**Analyze → Entity Extractor** groups unique emails, URLs, IPv4 and IPv6 addresses, hashtags, mentions and phone-like strings with counts. Phone matches are approximate. Review the results before using them to redact logs.

**Analyze** decodes PEM certificate chains and certificate signing requests. Inspect SANs, key details and fingerprints locally. Issuer, serial and validity apply only to issued certificates. Decoding does not establish trust. **Regex Tester** uses Rust’s `regex` syntax with `i`, `m` and `s` flags. It shows byte offsets and previews replacements such as `$1` or `$name` for the first 500 matches. **Check ReDoS** sends the pattern to the existing checker.

**System → Chmod** accepts octal or symbolic permissions and updates a checkbox grid. Try `4755` or `-rwsr-xr-x`. The optional umask shows permissions at file creation. The calculator never changes files.

**Analyze → HTTP Header Grader** accepts response headers with or without a status line. Remove secret values before pasting. The offline checklist gives up to 25 points for CSP, 15 for HSTS and 10 each for framing, MIME sniffing, referrer policy, permissions, opener isolation and cookie attributes. Responses without cookies receive full cookie points. The grade is a heuristic and cannot verify browser behavior or HTTPS deployment. Switch modes to look up a status code or common MIME type.

**Analyze → Keypair Generator** creates Ed25519, ECDSA P-256 or RSA-2048 keys. Copy the OpenSSH public line, SHA-256 fingerprint or PKIX public PEM. Reveal the unencrypted PKCS#8 private PEM only in a private setting. Toolbench never saves generated keys to disk. **HMAC Studio** uses UTF-8 keys and messages and accepts hex or Base64 for verification. SHA-1 is included for compatibility.

**Studio** includes these offline tools.

- **JWT Sign & Verify** decodes tokens with an optional shared secret. Signing accepts a JSON object and a nonempty secret. HS256, HS384 and HS512 run locally. Signature verification uses a constant-time MAC comparison. Check expiry separately and validate issuer and audience before trusting claims.
- **SVG Optimizer** removes comments, metadata, editor markup, empty unadorned groups and definitions, and redundant whitespace. Optionally round geometry to 0–8 decimal places. It removes and reports scripts, foreign objects, event attributes and JavaScript links. Output appears as text. Other active content, including CSS and external resources, can remain. Review untrusted files before rendering.
- **ASCII Banner** renders up to 256 printable ASCII characters in block, compact, boxed or double style. **String Escaper** reverses its own JSON, Go, URL query, HTML, regex, POSIX shell and unpadded Base64URL encodings.
- **PDF Inspector** accepts one upload or local file up to 32 MiB. It reports version, byte size, approximate page count, encryption indicators and visible document information. Inspection skips streams and strings when counting page objects. Limits are 100,000 objects, two million token reads, 48 nesting levels and 64 KiB per metadata string. Compressed objects, incremental edits and encryption can hide or distort results.

- **QR Studio** previews the encoded payload and exports PNG or SVG. Choose text, URL, Wi-Fi, email, phone or MeCard. The 213-byte limit includes escaping and prefixes. Anyone with a secured Wi-Fi QR code can read its password.
- **JSONPath Query** starts at `$`. Try `$.items[-1]['unit price']`, `$.items[*].name` or `$..id`. **Structural JSON Diff** compares object keys and array positions and shows added, removed and changed paths. Both tools limit nesting to 64 levels and results to 1,000 entries.
- **Bytes, Bitwise & IEEE-754** converts SI and IEC sizes and estimates transfer seconds without overhead. Enter a custom rate in Mbps or include units such as `2 Gbps`. Inspect 64-bit integers in decimal or with `0x`, `0b` or `0o` prefixes, apply bitwise operations or inspect floating-point fields at both precisions.

- **cURL to Code** converts one HTTP(S) command to Go, Python with Requests, JavaScript Fetch or PowerShell 7. It never executes the command or reads upload files. Snippets may contain credentials. Browser Fetch enforces header and TLS restrictions, including certificate verification even with `-k`.
- **SQL Formatter** formats or minifies common Standard SQL, PostgreSQL, MySQL and SQLite statements. Select the dialect for quoting and comment rules. Review dialect-specific syntax before use.
- **Markdown Preview** renders a safe subset locally, escapes raw HTML and permits only HTTP and HTTPS links.
- **Text & Number Bases** transforms case and lines, counts words, characters, lines and UTF-8 bytes, and converts integers between bases 2, 8, 10 and 16.

## Smart Paste and productivity tools

On **Home**, paste or type into **Smart Paste**, then choose the suggested tool. Smart Paste recognizes cURL commands, PEM certificates and CSRs. Detection runs locally on input. It never reads the clipboard in the background or fetches a pasted link. Only the destination goes in the route. The text passes through memory without entering local storage or tool history. Unlock Vault within one minute to prefill **Add / Import** for an authenticator or Steam URI.

**System → CIDR** accepts IPv4 and IPv6 prefixes and an optional address to test. Both endpoints count as usable on IPv4 /31 and /32 and on IPv6. Address totals are decimal strings to preserve all 128 bits.

**System → PowerRename** starts with files in one absolute directory. Recursion and directory renaming are opt-in. The preview rejects symlinks and special files and checks up to 10,000 entries. It checks destinations case-insensitively on both platforms.

1. Enter a literal replacement or a regular expression with replacements such as `$1`. An optional template then runs on every eligible entry. For example, `{n:03}-{name}{ext}` produces `001-report.txt`. The extension includes its dot. Use `{n}` for unpadded numbering. Case conversion runs last.
2. Review **Preview**. Apply requires the latest conflict-free preview token and rechecks the directory. Changing a rule requires another preview.
3. **Undo last batch** uses the last successful batch recorded in `toolbench/rename-undo.json` under the user config directory. This file contains local paths. Undo checks file sizes and modification times before moving files back.

Keep the directory idle and use one toolbench instance during a batch. The renamer stages siblings under random names in their own directory to support swaps, then moves them to their destinations. It rolls back completed moves on errors, including journal write failures. Atomicity applies to individual filesystem renames where supported. Concurrent writers, process termination or power loss can interrupt the batch and leave temporary names. Keep backups of important files.

In **Studio**, use the tool selector or **Search tools**.

- **Cron** evaluates five fields in UTC with lists, ranges, steps, weekday and month names, Sunday 0 or 7, and `@hourly`, `@daily`, `@weekly`, `@monthly`. The next ten runs show UTC and host-local time.
- **Color & Contrast** accepts `#rgb`, `#rrggbb`, `#rrggbbaa`, comma-separated RGB and HSL. It composites transparency over the second color and that background over white. WCAG 2.1 checks use the unrounded ratio.
- **Password / IDs** uses the operating system’s random number generator. The entropy estimate counts independent random bits per item, excluding timestamps and counters. Passphrases default to ten independent draws from a compact built-in word list. UUIDv7 uses a process-local monotonic millisecond timestamp and counter. Use passwords or passphrases for secrets.
- **Data Converter** processes up to 1 MiB offline. Output keys and columns sort lexically. Use JSON for general structures. The following formats have narrower representations.

| Format | Supported input and output |
| --- | --- |
| CSV and GFM Markdown | A flat map or nonempty array of maps with matching columns. Input cells become strings. CSV accepts a UTF-8 BOM, normalizes line endings and supports quoted newlines and doubled quotes. Markdown requires a delimiter row, supports escaped pipes and uses single-line cells. |
| .env | Flat `KEY=value` assignments with identifier keys. Values read as strings. Double quotes use JSON escapes. No shell evaluation or variable expansion. |
| YAML subset | Space-indented block maps and lists, plain or quoted strings, JSON numbers, booleans, null and JSON flow values. Use explicit values. Anchors, aliases, tags, block scalars and multiple documents are unsupported. |
| TOML subset | Single-line assignments, named tables such as `[server.tls]`, JSON-compatible double-quoted strings, decimal numbers, booleans and arrays of these values. No dates, null, inline tables or arrays of tables. |

Use ASCII identifiers starting with a letter or underscore for YAML and TOML map keys. Later characters can include digits and hyphens. Put comments on separate lines. Quote ambiguous strings. The subsets are designed for data conversion and do not preserve comments or original formatting.

## Studio

**Image Converter** can stamp up to 128 printable ASCII characters after resizing and rotation. Choose bottom-right, center or tiled placement and 10–100% opacity. The built-in bitmap font needs no external files. The converter accepts PNG, JPEG, GIF (first frame) and BMP. Resize before flipping or rotating clockwise. A single dimension preserves proportions. JPEG uses a white background and quality 1–100. GIF uses binary transparency. Re-encoding removes metadata, including EXIF orientation, so rotate manually when needed. Download the result or copy its Base64 data URI.

BMP support covers uncompressed BI_RGB with a 40-byte BITMAPINFOHEADER, DWORD-aligned BGR24 or BGRA32 rows and either row direction. Output is bottom-up, with 24 bits for opaque pixels and 32 bits for transparency. The fourth byte carries straight alpha, which some BMP readers ignore. RLE and bitfields are unsupported.

**Images to PDF** uses the displayed order for 1–50 pages. Fit (also accepted as `auto`) uses one point per pixel plus margins. JPEG orientation is applied before sizing. Choose A4 or Letter for fixed paper, then contain to show the whole image or fill to crop at the margins. Upright JPEG streams can pass through unchanged when quality, resizing and metadata stripping are omitted from the API request. The UI defaults to stripping metadata and JPEG quality 90.

**Pin Image** accepts a file or Ctrl+V. Adjust the preview and choose Document Picture-in-Picture in a supporting browser, or use the native window. Windows uses Win32. Linux needs Python 3 with Tk and a working display. Native pins use a private temporary PNG, removed when the helper exits while the server is running. Drag to move, scroll to zoom and use Esc, right-click or double-click to close. Use + and − to adjust opacity. Linux rounds zoom to Tk’s integer magnification or subsampling steps. The internal helper accepts `--pin-window` with a staged path, `--pin-opacity` (20–100) and `--pin-title`.

Each input and staged pin PNG is limited to 16 MiB. Images and resize targets are limited to 8192 pixels per side and 25 million pixels. PDF uploads allow 64 MiB total and a 512 MiB processing budget calculated from encoded size plus eight bytes per source and output pixel. One Studio job runs at a time, separately from the small tools.

## Links · 万链合一

**Clean & Parse** extracts the first HTTP(S) link from pasted share text. Try `av170001`, `BV17x411w7KC`, `ep123` or `ss123`. Use **Clean lines** for up to 50 nonempty lines, one link per line. Cleaning preserves unknown query parameters and skips recognized signed URLs. Review tokens before sharing. **Copy canonical URL** keeps recognized playback parameters and preserves signed URLs in full. Short links need an online inspection to reveal their destination.

**Inspect & QR** generates a PNG locally from the original or cleaned URL. Long URLs can exceed QR capacity. Inspect sends a GET to the original URL, returns its redirect chain and reads static HTML metadata. The heading uses the first nonempty Open Graph title, then a Twitter card title, then the HTML title. Remote images appear as text. Each hop requires public addresses on ports 80 or 443. The client pins the connection to an approved IP, bypasses proxies and allows five redirects, 32 KiB of headers, 1 MiB of content and ten seconds total.

**Media Fetcher** saves only media you have permission to download. Use Direct for public media files up to 1 GiB within the same ten-second timeout. For other presets, put a trusted current `yt-dlp` on PATH before starting Toolbench. Add `ffmpeg` for merging, resolution limits and audio conversion. Best can use a single combined stream without ffmpeg. Optional subtitles depend on the source. Toolbench checks the initial public address, then companions handle their own DNS, redirects and secondary requests outside the pinned HTTP client. Use trusted links. There is no sign-in, cookie import or DRM bypass.

**Links → Media Fetcher → Local Transcode** uses a trusted FFmpeg executable on PATH. Enter the absolute path of a regular local media file. Symlinks, network protocols and playlist formats are excluded. Choose `audio-mp3`, `audio-m4a`, `audio-wav`, `video-720p`, `video-480p` or `gif`. Optional start and end positions are measured from the beginning in seconds or `HH:MM:SS`. For example, start at `5` and end at `12.5` for a 7.5-second clip. The installed FFmpeg build must provide the selected codecs. Local conversions share the download queue and cancellation controls.

Two jobs can run and ten can wait. Leaving the tab stops polling while downloads continue. Cancel from Media Fetcher or stop the server. Completed files use random IDs under `~/Downloads/Toolbench` (`%USERPROFILE%\Downloads\Toolbench` on Windows). The filesystem must support hard links for atomic publication without overwrites. The last 32 jobs are kept in memory.

## Vault

Open **Vault** and create a unique master password. Keep a separate copy of your recovery codes. There is no password reset. The CLI saves the vault under the user configuration directory at `toolbench/vault/vault.json` (normally `~/.config` on Linux or `%AppData%` on Windows).

- **Add / Import** accepts Base32 or Base64 secrets. Select Steam Guard for a Base64 `shared_secret` (20 decoded bytes), or open or paste a Steam maFile JSON document. Only the account name and shared secret are imported. For a URI, paste `otpauth://`, `steam://` or one Google Authenticator `otpauth-migration://offline` export at a time. Review the preview and choose **Import accounts**. Each migration payload is limited to 64 KiB decoded and 100 accounts. The summary counts new accounts and skipped duplicates. Reimporting a matching HOTP account keeps its current counter.
- **Codes** refreshes time-based codes from the server clock. **Next** consumes one HOTP counter and saves the increment before displaying the code. **Reveal QR** exposes the shared secret to anyone who can see or scan the image. QR export supports up to 213 URI bytes at error correction level M.
- **Reveal URI** shows one unencrypted account. **Export accounts** creates one Google Authenticator migration URI for selected 6- or 8-digit HOTP and 30-second TOTP accounts. Use individual URIs for Steam Guard, seven digits, custom TOTP periods or HOTP counters above 2⁶³−1. Treat exported URIs like passwords. The corresponding authenticated POST routes are `/api/vault/export/uri` with `id` and `/api/vault/export/migration` with an `ids` array. Both return `uri`.
- **Notes** stores titles, tags and snippets in the encrypted vault. Save before switching tabs or locking. Locking clears the editor and search results. Copied text remains on the system clipboard. Existing account-only vaults open directly. Use this version or newer for backups containing notes.
- **Backup & Security** lets you change the password or download encrypted JSON. Restoring replaces the entire vault, including notes, the password and HOTP counters. A stale backup can repeat codes or require resynchronization. Earlier exports remain accessible with their original passwords.
- Choose **Lock now** when finished. The server locks on shutdown, after five minutes without active vault requests, or after 30 minutes unlocked. Passive refresh, local searches and copying codes do not extend the session. Passwords, secrets and vault session tokens stay out of browser local storage.

The vault uses PBKDF2-HMAC-SHA256 with a random salt and 600,000 iterations to derive a key that wraps a random 256-bit data key. Both layers use AES-256-GCM with authenticated headers. Use one running instance per vault. If another instance changes the file, restart before writing again. Keep the configuration directory private. Encryption cannot protect an unlocked session on a compromised machine.

## Share on a trusted LAN

Open **Share** and choose a specific IPv4 address on your Wi-Fi or Ethernet network. The default loopback address works on this device only. **All interfaces** exposes the temporary listener on every IPv4 interface. Use a trusted network. HTTP sends the PIN, credentials and contents in clear text.

1. Drop files onto the page or choose them to stage temporary copies. Each staged copy is limited to 1 GiB and 15 minutes. For larger files and folders, add absolute paths to avoid copying. Folder downloads stream as ZIPs. Membership is fixed at startup, but edits to a shared file can still change its contents. Keep shared directories under your control.
2. Leave the session read-only or enable **Send & receive**, choose an absolute directory and set a per-file limit (default 1024 MiB). Received files remain in `session-<id>` under generated names. The inbox table maps them to sender filenames. Save that mapping before starting another session or quitting. Treat all uploads as untrusted and monitor free disk space.
3. Choose **Start share**. Scan the QR code or open the displayed URL on another device and enter the six-digit PIN. The PIN lasts two minutes. Five incorrect attempts per IP in a minute block further attempts, and 20 total failures lock pairing. **Rotate PIN** resets pairing without disconnecting existing clients. Use **Refresh** on the receiving device to see files added during a session.
4. **Stop share** revokes access and removes staged copies. Sessions expire after 15 minutes by default (5–120 minutes). Closing the tab leaves the session running until expiry or application shutdown.

For individual files the first download or HEAD request reads the file once to calculate SHA-256. The manifest then shows the digest. Compare it with the completed download. The `X-Content-SHA256` and quoted `ETag` headers describe the entire file, including on partial responses. Resume with one byte range and the original `ETag` in `If-Range`. A mismatched tag yields the full file. Streamed folder ZIPs do not support ranges or digests.

Optional **LAN peer discovery** broadcasts only the device name, URL and session ID on UDP port 47853. Both peers must enable discovery on a broadcast-capable LAN. Firewalls and Wi-Fi client isolation can prevent discovery. Verify peer identity separately and pair with the PIN.

The loopback API uses GET `/api/share/status` and POST `/api/share/{start,stage,rotate-pin,stop}`. Start accepts JSON fields `interface`, `paths`, `allow_upload`, `receive_dir`, `ttl_minutes`, `max_upload_mb` and `discoverable`. Stage sends raw file bytes with a percent-encoded `X-File-Name`. The separate LAN server requires its exact HTTP Origin on POST. POST `{"pin":"123456"}` to `/pair` and use the returned `token` as `X-Share-Token` for GET `/files`, GET `/files/<id>` and POST `/upload` (same body and filename format as staging).

## Data and limits

- The main UI listener accepts only `127.0.0.1`. Requests must match the listener's Host and any supplied Origin. Each server start generates a 32-byte random token. The page sends it as `X-Toolbench-Token` on all API requests. This protects browser requests from other sites. Other local processes can fetch the index too. Run as an ordinary user on a trusted machine.
- For the general analysis tools, local paths resolve on the server relative to its working directory. Paths take precedence over uploads and pasted text. Browser uploads are limited to 4 MiB in the UI. The request body limit is 6 MiB. Binary and archive inspection accept local files up to 64 MiB. Logs and hashes stream from local files. Logs are limited to 64 MiB before and after decompression, one million lines and 2 MiB per line.
- Probes contact the target you enter. HTTP uses GET and follows redirects. Each sample has a three-second network timeout. The success rate is a fraction and percentiles include failures. Try `file:Cargo.toml`, `tcp://127.0.0.1:8088` or `dns://localhost`.
- Disk scans skip symlinks. Duplicate detection groups by size, compares the first 4 KiB and confirms matches with full SHA-256. Savings are logical bytes and may overstate recoverable space for hard links. No files are deleted.
- Archive inspection reads ZIP, TAR, gzip TAR and bzip2 TAR without extracting files. Limits include 10,000 entries and 16 MiB of expanded entry data. Encrypted ZIP and XZ compression are unsupported.
- Ignore comparison uses root-level files, common glob rules and a check for explicitly excluded parent directories. It approximates the different ignore dialects. Regex warnings, flag detection, XOR rankings and log indicators are heuristics. JWT signatures remain unverified unless you supply a secret.
- Linux port ownership depends on access to procfs. Windows uses `netstat -ano` and shows PIDs when available. Disk and process metrics are best effort.
- Automatic memory cleanup always enforces a configurable cooldown window to prevent thrashing and never deletes files unless opt-in stale temp cleanup is enabled (restricted to old regular files owned by the current user directly inside the OS temp directory; symlinks and subdirectories are skipped). On Windows it trims working sets of accessible user processes via `EmptyWorkingSet`; on Linux, kernel `/proc/sys/vm/drop_caches` runs `sync` first and requires root/`CAP_SYS_ADMIN`, reporting a clear manual command when unprivileged.
- On Linux ARM64 with rustc 1.100.0, the stripped release binary measured 8,922,736 bytes (8.51 MiB). The idle server used 6,352 KiB RSS (6.20 MiB) five seconds after startup with `--no-open`, before any requests. Memory usage varies with workload. Browser memory is separate.

## Architecture and checks

`src/main.rs` starts Tokio and calls `src/cli.rs` for flags, launch and shutdown. `src/server/` checks incoming requests and routes them to `src/tools/` and the other modules under `src/`, including memory, vault, links and media. `build.rs` embeds the main UI from `web/` and the LAN Share client from `assets/lanshare/`. Both use vanilla JavaScript and local assets.

GET `/api/system`, `/api/ports` and `/api/memory/status` return live telemetry. Vault uses GET for `/api/vault/status`, `/api/vault/codes` and `/api/vault/notes`. POST `title`, `tags` (an array) and `body` to `/api/vault/notes` to create a note. Include its `id` to update it or POST the `id` to `/api/vault/notes/delete` to remove it. Unlocked operations require the additional `X-Vault-Session` header returned as `session` by the unlock endpoint. Send secrets and URIs only in JSON bodies. Links uses GET for `/api/links/media/status`. Under `/api/links/`, POST to `parse` with `input` and optional `qr` (original or cleaned), `inspect` or `media/probe` with `url`, `media/download` with `url`, `preset` and optional `subtitles`, or `media/cancel` with `id`. Other API routes (including `/api/memory/policy` and `/api/memory/clean`) accept JSON POST requests with the session token. For example, send `{"target":"file:Cargo.toml","samples":5}` to `/api/probe` or `{"input":"hello","steps":["b64e"]}` to `/api/ctf/chain` with the session token. Use `path` for a local file or `data` for a Base64 upload.

### Developer tool API

These POST endpoints accept JSON bodies up to 512 KiB and require the same local token and host checks.

| Endpoint | Fields |
| --- | --- |
| `/api/security/x509` | `input` with PEM blocks |
| `/api/security/regex-test` | `pattern`, `flags`, `input`, `replacement` |
| `/api/system/chmod` | `input` or a `bits` object, optional `umask` |
| `/api/dev/curl`, `/api/dev/markdown` | `input` |
| `/api/dev/sql` | `input`, `dialect`, `mode` (format or minify), `case` (upper or lower) |
| `/api/dev/text` | `input`, `mode`, numeric `base` for base conversion |

### Verification

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo run --locked -- --version
```

The tests check the 114 main API endpoints against the route inventory and read a vault written by the original Go implementation. The fixture is checked in, so the tests need no Go toolchain.

MIT licensed. See [LICENSE](LICENSE).
