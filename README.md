# SC Bookmarks

**0.0.14-alpha — Rust portable for Windows x64.** Save and share locations, record mining scans, and receive on-screen navigation and scan-reference guidance from visible game pixels.

**Tested game build: Star Citizen 4.10.2-LIVE.12913470.** Other builds have not been validated; changes to debug text, HUD layout, or scanning values may affect results.

**Fully independent project:** SC Bookmarks was developed independently by DrDronez. Cloud Imperium Games (CIG), Roberts Space Industries (RSI), and their affiliates had no involvement in this project's development. They do not sponsor, endorse, publish, or support this application. Star Citizen and related names and trademarks belong to their respective owners and are used solely to identify compatibility. No official artwork or logos are included.

## Download and run (recommended)

Download **SC-Bookmarks-0.0.14-alpha-windows-x64.zip** from the [0.0.14-alpha release](https://github.com/DrDronez/sc-bookmarks/releases/tag/0.0.14-alpha). Extract all ZIP contents into a writable folder and run **SC-Bookmarks.exe**. No Python, Rust compiler, administrator access, or separate OCR download is needed. Keep the runtime and licenses folders alongside the executable. Requires Windows 10/11 x64, Windows Graphics Capture and an OpenGL-capable driver. Borderless/windowed mode is recommended; desktop overlays are not guaranteed in exclusive fullscreen.

Enable `r_displayinfo 3` in Star Citizen, capture starts automatically when the game window is available. Read [portable instructions](rust/PORTABLE.md) for migration, controls and limitations. Back up `navigator-data-rust` before updating; the portable download contains no personal bookmarks or settings.

The Rust source is in [rust/](rust/). The original Python 0.0.3-alpha source remains here as a legacy reference. New controls include **F10** to hide/show all overlays, manufacturer-inspired themes (including Argo), and an optional **3D bookmark test**, off by default. The experimental marker uses manually configured vertical FOV and still needs live alignment validation; it is not a verified landing aid.

On launch, the Rust app checks public GitHub releases in the background, including
alpha releases. A newer version shows a dismissible notice with up to three short
release-note bullets and a link to the repository. The check sends no bookmarks
or settings, times out after 15 seconds, and stays quiet if unavailable. Updates
are downloaded and installed manually; dismissal lasts until the next launch.

Optional **5.0 Telemetry** reads the game's local TelemetryStream on `127.0.0.1`
(default port 2942) when you enable it. Fresh telemetry can supply shard, star
system and quantum-travel state; OCR remains the fallback, and position plus
camera direction stay on OCR. The passphrase is entered for the session or saved
in Windows Credential Manager; it is never written to app config files. **QT
Auto-Drop** is a separate opt-in, off on every launch: after you arm it for a
jump it can send one official telemetry action to leave QT, then disarms. See
[portable instructions](rust/PORTABLE.md).

## System map

The Map tab shows bookmarks, cataloged QT points, an approximate star reference,
and the selected destination's suggested route. Click a bookmark to show its
route; click a QT point to highlight its name. Drag to orbit, Shift-drag to pan,
and use the mouse wheel to zoom. Top, Side, System, and Fit route frame the view.
The bookmark library retains editing, organization, sharing, and guidance controls.

Planet rings are static orientation guides centered on the system origin.
Stanton has four primary-planet rings; Pyro has six. Nyx's current catalog lacks
its primary planets, so no planet rings are drawn there. Stations and moons have
no orbit rings. The visible Stanton star is offset from the system origin.

Stanton's Aaron Halo has ten textured bands, independent visibility controls,
and a band selector. Band labels gain detail with zoom. Boundaries use the
Cornerstone 3.16.1 survey and are approximate, not validated in the current build.
Asteroid texture is illustrative, not individual detected rocks. Layers are
cached and redraw on view changes; the map adds no OCR sampling.

## Suggested QT routes

Each bookmark row shows two suggested QT markers. If the bookmark lies inside
a cataloged planet or moon's region, only that celestial is shown. The interface
shows marker names only, without distance or uncertainty figures. This does not
add anything to the flight overlay or control the ship.
The calculation compares all marker pairs in the bookmark's system using a
bundled 70-marker community catalog. It uses finite segments and QT arrival
radii, and rejects segments intersecting cataloged bodies. It does not check
live routing restrictions, fuel, or obstacles absent from the catalog.

Some stations are represented by their container centers because their local
orientation has not been verified. ROI uses the source container radius, with
the physical body radius as a minimum when the source radius is inconsistent.
Body centers are not actual ship departure positions. Suggestions are estimates
for manual route selection, not guaranteed optimal in-game routes. The catalog
snapshot is dated 2026-10-21 and uses Wiki build 4.10.2-LIVE.12881860.

## Observe, overlay, and optional 5.0 telemetry

By default the application captures the rendered Star Citizen window through Windows screen-capture APIs, reads visible text with OCR, and draws its own desktop overlay. You remain in control of the game.

- No keystrokes or mouse actions are sent to the game.
- No game-process memory is read or written, and no code is injected into the game.
- No game files, logs, or configuration files are read or modified.
- Optional 5.0 Telemetry, when enabled, reads the game's local TelemetryStream on `127.0.0.1` only. It does not upload bookmarks or settings.
- Optional QT Auto-Drop, when you opt in and arm a jump, sends one official `TriggerGameAction` on `127.0.0.1`. While that opt-in is unchecked the app stays read-only.
- Bookmarks, settings, and diagnostic captures are written only to the application's own data folder.
- Optional `scbm://` registration changes a Windows per-user URL association, not the game.

These are descriptions of the implementation, not claims of approval or guaranteed compatibility with anti-cheat systems. This project does not grant permission under the game's terms. Review the current [RSI terms](https://robertsspaceindustries.com/en/tos). OCR and navigation estimates can be wrong.

## Legacy Python installation

Requirements: **64-bit Windows**, **64-bit Python 3.14 with Tcl/Tk and pip**, and an internet connection for the initial dependency installation. Development testing used Windows 11. Other Python versions and Windows configurations have not been validated. The legacy 0.0.3-alpha release is Python source; the current Rust portable does not require Python. Tesseract is not required.

1. Install Python from [python.org](https://www.python.org/downloads/windows/), including the Python launcher, pip, and Tcl/Tk.
2. Download `sc-bookmarks-0.0.3-alpha.zip` from Releases and extract it into a writable folder. Do not run it inside the ZIP or put it in the game's installation directory.
3. Run **Setup.cmd**. It creates a local `.venv` and installs the packages listed in `requirements.txt` from PyPI.
4. Run **Start SC Bookmarks.cmd**. Setup is only needed once per installation or when dependencies change.

Manual equivalent, from the extracted folder:

```powershell
py -3.14 -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt
.\.venv\Scripts\python.exe SCBookmarks.py
```

## Game setup and first bookmark

**`r_displayinfo 3` is required for bookmarking and location detection.** Open the game's console yourself and enter:

```text
r_displayinfo 3
```

Keep the coordinate/debug text visible and unobstructed. Orientation guidance also needs readable CamDir information. Keep the cockpit camera centered with freelook off when using ship guidance. The app never enters console commands for you.

Start the game and the application, then wait for Root XYZ readings. Use **Bookmark here**, **Bookmark asteroid**, or manual bookmark entry. Single-click selects a bookmark; double-click opens its editor. Review OCR-populated data before saving. Use the navigation action to start guidance. QT alerts are audible cues: **you must exit quantum travel manually**. Outside QT, arrows and estimated arrival time help with the approach.

Windowed and borderless layouts use the game client area's dimensions, with automatic coordinate cropping. The game may be unfocused but must continue rendering. Minimized windows, exclusive fullscreen, unusual scaling, HUD overlap, and mixed-DPI monitors can affect capture or OCR; not every configuration has been tested. Overlay placement uses normalized coordinates, with named presets in Settings.

## Features

- Create, edit, rename, delete, categorize, filter, and share bookmarks; free-form notes.
- UTC creation timestamps displayed in local PC time. Shard IDs provide context without restricting navigation; verify them after server changes.
- Mining scans: mass, resistance, instability, total SCU, repeated ore entries, percentages, quality, estimated SCU, and inert materials. Filter by ore and minimum quality.
- Asteroid capture estimates the target position from ship coordinates, camera direction, and displayed range. This is an approximation, not an exact game entity position.
- QT closest-approach cue and normal-flight direction, distance, and ETA.
- Three offline scanning reference charts and contextual RS labels. Signal signatures may have multiple explanations and can change with game updates.
- Adjustable overlay position and named ship presets.

## Share and open links

Use the copy/import controls to share `scbm://` text. Links can include coordinates, system, shard, creation time, category, notes, and mining data. Review what you share; recipients can read this information.

Run **Enable SCBM Links.cmd** once to associate the URI scheme with this installation for your Windows user. A link pasted into Windows Run or opened by a browser can then load a bookmark into SC Bookmarks. No administrator rights are required. Some chat clients do not make custom URI schemes clickable; copying and importing the text still works. Re-register after moving the installation. Opening a link does not start game capture automatically.

## Local data and troubleshooting

Personal files are stored in `navigator-data/` beside the application. Back up that entire folder before upgrading. Extract a new release separately, copy your data folder into it, run Setup, and re-register links if used. Releases contain no personal bookmarks or captures.

The application does not upload bookmarks, settings, or diagnostic data. Optional 5.0 Telemetry talks only to the game's local service on `127.0.0.1`. Diagnostic captures and logs can contain visible game text, coordinates, shard identifiers, and chat: inspect and redact them before sharing. Dependency installation uses internet access; normal capture and OCR run locally.

If readings stop, check `r_displayinfo 3`, capture status, the correct game window, and text visibility. Avoid placing the overlay over debug text. Stale position estimates are temporary and should not be treated as fresh measurements. If startup fails, run `.venv\Scripts\python.exe SCBookmarks.py` from a terminal to see the error. Include the app version, Windows/Python versions, display resolution/scaling, window mode, and a redacted error in a GitHub issue.

## License and releases

Copyright (c) 2026 DrDronez. Licensed under [PolyForm Noncommercial 1.0.0](LICENSE). Personal and other permitted noncommercial uses are free under its terms. Commercial use requires separate permission from DrDronez; open a licensing inquiry on this repository. This is source-available software, not an unrestricted open-source license. Third-party components retain their own licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Version numbers change for intentional public releases containing significant updates, not for every local test or modification. The initial prerelease is **0.0.1-alpha**. See [CHANGELOG.md](CHANGELOG.md).

## Community bookmarks and capture controls

The Community tab contains 2,901 researched POIs, kept separate from your personal library. Search, sort, or filter by system, type, verified QT status and navigability. Placeholder/uninitialized entries and entries within 1 km in comparable coordinate frames have been removed. Data is a snapshot and may be outdated. Entries with supported coordinates can be navigated to or copied without capture. Planet-local coordinates retain their container and use a clock-based rotation estimate. Entries missing coordinates or using unsupported frames explain why actions are unavailable.

Capture starts automatically when the game window becomes available. Capture-dependent buttons are disabled until usable. Settings offers **Hide yellow capture border (if Windows allows)**, applied on the next capture start; unsupported configurations fall back to normal capture.

Portable ZIP layout: `SC-Bookmarks.exe`, runtime libraries, README and notices are at the archive root; `runtime/` and `licenses/` remain required support folders. Extract everything into your chosen application folder. GitHub-generated Source code archives retain GitHub's standard enclosing directory; use the Windows x64 release asset to run the app.

Arrival ETA uses `hh:mm:ss`. With fresh current coordinates, the interface also shows **Closest approach via [QT marker] (from here)** when a finite jump leg improves the approach by more than 1 km and catalog uncertainty. The catalog route remains visible; the map shows that catalog route. Suggestions are geometric and do not verify game QT availability, spool-up or minimum jump distance. The title bar identifies the running application version.

In Settings, enable **3D bookmark marker (experimental)** and **Also show beyond 5 km (same system only)** for a distant projected diamond. The extension defaults off. It requires a known matching system and fresh position/camera readings; it is hidden in QT, behind the camera and offscreen. Manual FOV alignment remains experimental. Distance labels switch from meters to kilometers at range.

Community destinations now support source system coordinates and supported container-local positions. Container-local destinations use a clock-based rotation estimate, refreshed once per second; validate them in game because source data and clock accuracy affect alignment. Version-3 links preserve the container and local coordinates and require 0.0.10-alpha or newer. Copy and queue navigation without capture. Missing coordinates and unsupported tilted frames cannot provide valid destinations and display a reason. Editing XYZ of a container-relative bookmark converts it to a fixed system-coordinate bookmark.

## Support development

If SC Bookmarks is useful to you, you can [buy me a coffee](https://buymeacoffee.com/dronezchanj) to support continued development. Contributions are entirely optional. The app remains free for personal use under its existing PolyForm Noncommercial license.

### Refinery comparison (local preview)

The Refineries tab compares reported ore bonuses for a manually entered load or
an estimated load from a mining bookmark. Use **Compare refineries** on a mining
bookmark, or **Use selected mining bookmark** in Refineries. Duplicate quality
batches stay separate; inert materials are excluded. A rock estimate is not a
measurement of extracted cargo. Unknown bonus records are not treated as zero.

Choose closest, best reported SCU-weighted bonus, or best bonus within a maximum
straight-line distance. Same-system results are the default when an origin is
known. Cross-system comparisons never calculate distances between unrelated
coordinate frames. Map/navigation actions use named approach points; Levski,
Orbituary and Ruin Station use Delamar, Bloom and Terminus respectively. Use the
in-game starmap for final docking/landing. These comparisons are not profit,
final-output or journey-time predictions.

The bundled UEX snapshot works offline. **Refresh data** downloads only public
bonus/method tables over HTTPS using Windows' built-in curl.exe; no coordinates,
bookmarks or cargo are uploaded. Downloads run off the UI thread with time/size
limits. A failed download leaves existing data usable. Preferences and the last
valid cache are stored alongside other user data. No Python or account token is
needed. Relative method ratings are community reports, not terminal job quotes.

### Refinery work orders

Choose **Add refinery job** on a refinery result. Enter actual ore quantities,
method, optional fee, and either a duration or local completion date/time.
Completion and snooze timestamps are stored as absolute UTC seconds in
`navigator-data-rust/refinery-work-orders.json`. The local display follows your
PC timezone. Ambiguous/nonexistent daylight-saving times are rejected; use a
duration instead. Queue changes save immediately with a last-good `.json.bak`.
A damaged queue blocks saving instead of overwriting it with an empty file.

A lightweight background timer checks once per second while the app is running,
including when minimized. Due jobs request taskbar attention, optionally sound,
and appear in a grouped in-app reminder. Jobs completed while closed trigger a
catch-up reminder on the next launch. Delivered reminder flags and 15-minute
snoozes persist. The app cannot remind you while completely closed. Ready jobs
stay visible until marked collected, which can be undone.

Output is either unknown, a user-entered terminal quote per batch, or a **manual
estimate** using a recovery percentage supplied by the user. No station bonus
alone is interpreted as final yield. Saved raw batches, quality, output and
recovery inputs are not changed by public refinery-data refreshes. No game
terminal is read or operated by this work-order feature.
