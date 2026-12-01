# Changelog — agent

All notable changes to `shibals-agent` (the PC agent) are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[SemVer](https://semver.org/). Spanish version: [`docs/es/CHANGELOG.md`](../es/CHANGELOG.md).

## [Unreleased]

### Added

- Set up the game from the phone: reads the client's available queues (once per session) and
  online friends (only on request), creates a queue lobby or a custom game from four fixed
  templates, sets both roles, invites friends and starts or cancels matchmaking. It only accepts
  queues and friends it read itself: friends go out with a random opaque id and the
  `summonerId` never leaves the PC. It follows the lobby through its event (only fired while in a
  lobby) and does not listen to chat.
- Tray agent in Rust + Tauri 2: starts with no window, in Windows efficiency mode and
  at low priority. Grey icon with no client, green when connected and dark green in game; menu
  with "Diagnóstico" (diagnostics) and "Salir" (quit).
- Detects the LoL client without polling: reads the install folder from Riot's
  `product_settings.yaml` and watches the `lockfile`. If the folder is unknown, it looks for the
  client process every 10 s.
- Connects to the LCU over HTTPS and WebSocket trusting only Riot's root and only for
  `127.0.0.1`; retries with growing back-off while the client is still starting.
- Sleep mode in game: drops everything except the phase, trims its memory and only wakes up when
  the game ends.
- Diagnostics window with the live mode and phase; created when opened and destroyed when
  closed.
- Logs in `%LOCALAPPDATA%\Shibals\logs` (daily, 3 files, at most 1 MB per day, never the LCU
  password). `SHIBALS_LOG=debug` for more detail.
- PC pairing with a code, like a smart TV: with no stored token, the agent asks
  the server for a code, opens the web page to confirm it and shows the big code in a pairing
  window. The token is stored encrypted with DPAPI in `%LOCALAPPDATA%\Shibals\device.bin`; the
  tray says "Vinculada a <PC name>" (linked to).
- Live channel with the server: outgoing WebSocket over `wss://`, greeting
  (`hello`), LoL client state on change (the first one with no delay, 50 ms bursts merged),
  heartbeat every 30 s (60 s in game), reconnection with growing back-off and jitter (1 s to
  60 s) and a reply to the `ping` command. If the PC is unlinked from the web, it deletes its
  token and asks for a new code.
- `SHIBALS_SERVER_URL` variable with the server address. `http://` is only accepted for this very
  PC (the PC token never travels unencrypted over the internet).
- "Vinculación" (pairing) item in the tray menu.
- Match found: `accept-ready-check` and `decline-ready-check` commands, and the state
  now carries the ready check (the player's answer and the seconds left) and the time in queue.
- Auto-accept: with the account preference on (the server's `settings` message), the PC accepts
  on its own 2 s after the match pops if nobody answered, even with the phone off. The tray
  shows "auto-aceptar activo".
- Champ select: sends the server the stage, the time left (corrected with the
  LCU clock), the player's current action, the teams (cell, position and champion only),
  the bans and the allowed champions, without banned or already locked ones.
- `hover-champion` and `lock-champion` commands: the agent finds the player's action
  itself, checks the LCU list and rejects with `not-your-turn` or `champion-not-allowed`
  without touching the client.
- Windows installer: `Shibals-Setup-<version>.exe` (NSIS, < 10 MB), in Spanish
  and Shibals-branded, per user with no admin rights; downloads WebView2 only if missing. Starts
  with Windows ("Arrancar con Windows" in the tray menu) and the uninstaller removes
  `%LOCALAPPDATA%\Shibals`.
- Single instance: opening Shibals while the agent runs brings up the pairing window.
- Signed updates: on start and every 6 h (never in game) the agent checks the server
  for a new version, verifies its signature with the project's public key and installs it on its
  own with the client closed, idle or in the lobby. It rejects and logs one without a valid
  signature or downloaded from another host.
- `npm run release` and `npm run release:upload`: build the signed installer, its
  signature and `latest.json`, and copy them to `DOWNLOADS_DIR`.
- Summoner spells and runes: `set-summoner-spells` and `set-rune-page` commands, only
  in champ select. Runes always go to the agent's own "Shibals" page (edited or created); with no
  room left it answers `rune-pages-full` and never deletes a player's page.
- Skins and chromas: once the champion is locked in, the agent reads the client's
  carousel **once per champion** (again if it changes, as with an ARAM reroll) and sends the
  unlocked skins and chromas (`mySkins`, ids and colors only) and the chosen one
  (`selectedSkinId`) in the state. `select-skin` command: only with an unlocked id; otherwise
  `skin-not-owned` without touching the client (the client answers 2xx to a locked skin and does
  nothing).
- Recommended runes: with the player's champion (intent, hovered or locked), the agent
  asks the client **once per combination** of champion, position and map for its recommended
  runes and sends them in the state (`recommendedRunes`, up to 3, ids only). The map is read once
  per selection; the cache keeps the last 8 combinations and is cleared when the selection ends.
  New command `apply-recommended-runes { index }`: writes the recommendation from the agent's own
  state into "Shibals" (summoner spells untouched); without that recommendation it answers
  `recommendation-not-found`.
- Open source under the MIT license.
- Signed Windows installer (publisher "SignPath Foundation"): built and signed on GitHub Actions
  with SignPath (the agent, the uninstaller, the NSIS plugins and the installer), so Smart App
  Control no longer blocks it. Free code signing provided by SignPath.io, certificate by SignPath
  Foundation.
- `npm run release:from-ci -- <installer>`: checks the Windows signature, version and size of the
  CI-signed installer, signs it for the updater and builds `release\<version>\`.
- `verify` workflow on GitHub (every push and PR) and tests for the release scripts in
  `npm run verify`.

### Changed

- `npm run release` is now for testing only: it builds the installer without a Windows signature.
