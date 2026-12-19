# Changelog

## [Unreleased]

- Rewrote Toolbench in Rust with all 114 main API endpoints and the existing CLI flags and output formats.
- Preserved configuration, rename history and encrypted vault files, including HOTP counters and notes. Added offline compatibility tests using a vault written by the Go implementation.
- Retained loopback binding, Host and Origin checks, request tokens, vault session controls and network destination restrictions.
- Kept the Material Design 3 UI and LAN Share client byte-for-byte identical. Cargo embeds both in the release binary.
- Replaced the Go build and CI jobs with Rust checks, tests and release smoke tests on Linux x64, Linux ARM64 and Windows.

- Added CSV and TSV filtering, sorting, column statistics and exports, plus Draft 2020-12 JSON Schema inference and subset validation in Studio.
- Added SVG color swatches with CSS export and downloadable favicon packs with PNG, ICO, web manifest and HTML links.
- Added the System HTTP API Tester with pinned public destinations and opt-in loopback access.
- Added six regex presets and an RE2 cheat sheet in Analyze, plus `--doctor` and `--list-tools`.

- Added bounded local File Search, SHA256SUMS generation and verification, and IPv4/IPv6 conversion in System.
- Added offline .gitignore and Nginx generators and data-only template expansion in Studio.
- Added offline User-Agent parsing in Analyze.

- Added Animated GIF Maker, pixel cropping in Image Converter and multi-page Markdown or text export to PDF 1.4 in Studio.
- Added HTML and SVG to JSX conversion, CSS formatting and minification, ten unit categories and expression, percentage and loan calculators.
- Added slug, Lorem ipsum and JSON or CSV test data generation in Studio and Entity Extractor in Analyze.

- Added JSON type generation for Go, TypeScript, Rust and Python, plus a ten-zone world clock and date differences in Studio.
- Added schema-less Protobuf wire decoding and in-memory PEM key inspection with certificate and CSR matching in Analyze. Smart Paste recognizes private and public PEM keys.
- Added MAC address analysis, offline vendor hints, modified EUI-64 conversion and random local unicast address generation in System.

- Added paged hex inspection, byte search and binary comparisons in Analyze.
- Added offline self-signed certificates and CSRs with direct X.509 decoding.
- Added Morse, NATO, Braille, Base58, ASCII85, Vigenère and gzip to Classic Encodings. Recipe now supports Morse, NATO, Base58, ASCII85 and gzip.
- Added XML formatting and validation, redacted .env comparisons and Docker run conversion in Studio. Smart Paste recognizes Docker run commands.

- Added DNS record lookup in System and public TLS certificate inspection in Analyze.
- Added offline HS256, HS384 and HS512 JWT signing and optional signature verification. Existing decode-only requests still work.
- Added Studio tools for SVG optimization and scanning, ASCII banners, string escaping and PDF metadata inspection. Image Converter now supports text watermarks.
- Added a header star and Home shortcuts for favorites and the six most recent tools. Only tool IDs are saved for these lists.

- Added QR Studio with PNG and SVG downloads, JSONPath queries, structural JSON comparisons and calculators for storage, transfer times, bitwise operations and IEEE-754 fields.
- Added offline HTTP header grading, status and MIME lookup, keypair generation with OpenSSH export, and HMAC computation and verification in Analyze.
- Added local FFmpeg transcoding and trimming with six fixed presets in Links → Media Fetcher.

- Added X.509 certificate and CSR decoding, a live RE2 tester with replacement previews, and a visual chmod calculator.
- Added cURL conversion for four languages, SQL formatting and minification, safe Markdown previews, text transforms, statistics and integer base conversion. Smart Paste recognizes PEM and cURL.
- Added encrypted Vault notes with search, tag filtering, editing and clipboard copy. Account-only vaults remain readable and encrypted backups include notes.

- Added Home Smart Paste with local detection and in-memory handoff to the existing workspaces.
- Added Studio tool search, offline structured data conversion, cron schedules, WCAG contrast checks and secure password, passphrase and ID generation.
- Added System IPv4/IPv6 subnet calculations and PowerRename with mandatory preview, collision checks, staged moves and persistent last-batch undo.

- Added isolated, time-limited LAN sharing with PIN pairing, offline QR codes, resumable downloads, streamed folder ZIPs, optional receive inboxes, peer discovery and a live transfer log.

- Added Studio image conversion, resizing, rotation, flips, grayscale and data URI export for PNG, JPEG, GIF and uncompressed BMP.
- Added ordered PDF 1.4 export with transparency, paper sizes, margins and fit controls.
- Added clipboard image pinning with browser Picture-in-Picture, native Win32 support and optional Python Tk support on Linux.

- Added Links (万链合一) with offline share parsing, tracking cleanup, BV/AV conversion, platform canonical links and QR codes.
- Added public page inspection and direct media downloads with DNS pinning, redirect validation and size limits.
- Added optional yt-dlp and ffmpeg discovery, format probing, queued downloads, progress, cancellation and private staging.

- Added a local encrypted Vault workspace with live TOTP and Steam Guard codes, durable HOTP counters, account search, explicit QR reveal, automatic locking, password changes and encrypted backups.
- Added local QR encoding (versions 1–10, level M), authenticator URI support and bounded Google Authenticator migration previews.

- Added seven embedded workspaces for system inspection, readiness checks, CTF recipes, disk analysis, log triage, security reviews and developer utilities.
- Added loopback-only serving, per-session request tokens and browser or standalone app launch on Linux and Windows.
- Added keyboard search, persistent Material 3 themes, file uploads and local file processing.
- Added a dedicated **Memory & Auto-Clean** workspace and background scheduler supporting live RAM pressure charts, top memory processes, dry-run previews, cooldown-guarded threshold/interval automatic cleanup, Windows `EmptyWorkingSet` trimming, Linux `sync` + `/proc/sys/vm/drop_caches`, opt-in stale temp cleanup, persistent policies, and `--autoclean` / `--clean-now` CLI flags.
- Added host RAM metrics, quick memory cleanup, and inline port/process filtering to the Overview workspace.
- Added standard-library tests and a Linux and Windows CI matrix.
