# Changelog

## 0.0.14-alpha — 2026-12-26

- Add an optional, read-only Star Citizen 5.0 Telemetry sidecar. When enabled, the app subscribes to the game's local `TelemetryStream` on `127.0.0.1` (default port 2942) and prefers fresh telemetry for shard, star system and quantum-travel state, falling back to OCR when telemetry is off, stale or unavailable. Position and camera direction stay on OCR.
- Keep the telemetry passphrase out of app config, logs and git. Enter it for the current session, or save it in Windows Credential Manager under `sc-bookmarks/telemetry-passphrase`. `SC_TELEMETRY_PASSPHRASE` remains a development override.
- Add opt-in QT Auto-Drop using only official `ListTriggerableActions` / `TriggerGameAction` calls on `127.0.0.1`. The opt-in is off on every launch and is never saved. Arming is per jump and fires at most once, then disarms. Nav-Guided mode drops at closest approach to the selected bookmark; Manual mode drops at a remaining QT distance. Requires Game Telemetry Actions enabled in Star Citizen.

Telemetry and Auto-Drop need a Star Citizen 5.0 telemetry service and have not been validated against a live 5.0 client in this release. OCR capture and overlay guidance remain available when telemetry is off. Auto-Drop sends no keystrokes or mouse input; while the opt-in is unchecked the app stays read-only.

## 0.0.13-alpha — 2026-10-24

- Check GitHub releases on launch and show newer versions, including alpha releases, with up to three short change bullets and a repository link. Checks run in the background, time out, and stay quiet when unavailable.
- Improve RS scan responsiveness with shorter retry/read intervals and earlier reacquisition of lost badges while keeping bounded workers and agreement checks.
- Make RS cards smaller and translucent, omit unmatched reference contexts, and suppress readings without a catalog match.

Updates are downloaded and installed manually. No bookmarks or settings are sent to GitHub. Faster empty-scene searches can use more CPU; scanning accuracy still depends on visible game pixels.

## 0.0.12-alpha — 2026-10-24

- Add an all-systems overview for Stanton, Pyro and Nyx with schematic jump connections and system detail navigation.
- Add Nyx planet rings, additional asteroid-belt references and a major-stations map layer. Survey bands and illustrative widths remain reference estimates.
- Reorganize overlay settings and capture controls. Clean setups default to Classic, centered placement, hidden capture border where Windows permits, and nearby/distant same-system 3D markers; existing preferences are preserved.
- Add refinery comparison using bundled UEX ore-bonus and method data, optional public-data refresh, load entry, mining-bookmark prefill, range/system filtering, and map/navigation approaches.
- Add refinery work orders with ore batches, fees, methods, UTC completion timestamps, local-time entry/display, persistent advance/completion reminders, snooze and collected status.
- Add ready-for-pickup map/tab badges, terminal-quoted output, and explicitly labeled manual recovery estimates. Station bonuses are not presented as final yield.

Reminders require the app running or minimized; missed reminders are delivered on reopening. Refinery data and map references may differ from live servers. Observe-and-overlay-only behavior is unchanged.


## 0.0.11-alpha — 2026-10-24

- Preserve map zoom, pan and orientation during QT-route and moving-bookmark updates. Only system changes and manual controls reframe the map.
- Add an original SC bookmark icon to the title bar and Windows executable.
- Add optional Buy Me a Coffee support through GitHub funding configuration and the README.


## 0.0.10-alpha — 2026-10-24

- Fix community actions being restricted to exact matches in the small QT catalog.
- Resolve source system coordinates and supported container-relative coordinates; enable Navigate, Copy link and Copy to personal without capture.
- Preserve local coordinates/container in version-3 bookmark links and personal storage; refresh estimated system positions each second. Older apps reject v3 instead of silently freezing a moving target.
- Explain missing coordinates and unsupported containers in the interface.

Planet-relative positions use the community snapshot rotation period/phase, a 2020-01-01 UTC epoch and the PC clock. This is an estimate requiring live validation; stale source data or clock differences can offset a destination. Tilted containers are not guessed.


## 0.0.9-alpha — 2026-10-24

- Format arrival ETA as hours:minutes:seconds, including durations longer than 24 hours.
- Add closest-approach suggestions from fresh current coordinates toward same-system QT markers, alongside the catalog route. Recalculate at most once per second.
- Bound suggestions to the finite leg before the marker arrival zone, reject celestial intersections and negligible gains, and rank by closest approach then travel distance.
- Show the application version in the title bar.
- Add an opt-in distant 3D bookmark marker, restricted to the same known system, outside QT, with fresh location/camera readings. Nearby-only behavior remains the default.

Current-position routes are geometric suggestions; actual game QT availability, spool-up and minimum jump distance are not known. The map continues to show the catalog route.


## 0.0.8-alpha — 2026-10-24

- Label community and personal-library filters clearly, including their purpose when a value is selected.
- Add community parent-container filtering and sorting, and show each entry's parent.
- Add inline clear buttons to text inputs, including names, filters, notes, imports and preset names.
- Add community Copy link and explicit queued-destination feedback without capture; planet-local reference entries still require compatible root coordinates for navigation/sharing.
- Place the executable and support files directly at the portable ZIP root, without a wrapper folder.


## 0.0.7-alpha — 2026-10-24

- Add a separate Community tab with 2,901 researched POIs, search, system/type filters, sorting and QT/navigable filters.
- Remove placeholder/uninitialized entries and duplicates within 1 km in comparable coordinate frames.
- Keep community entries separate from personal bookmarks; navigation and explicit copying require a matching root-coordinate QT catalog entry. Planet-local coordinates remain reference-only.
- Automatically start capture when the game window becomes available; disable capture-dependent actions while unavailable.
- Add an optional setting to hide the Windows capture border, with fallback to normal capture if unsupported. Applies on the next capture start.

Community data is a research snapshot, not live-verified. Border suppression and automatic game capture still require testing on other Windows/game configurations.




## 0.0.6-alpha — 2026-10-24

- Add a bounded alternate shard crop for small debug text.
- Recover missing/letter-like separator strokes only around intact region and numeric ID fields; keep confidence and repeated-read requirements.
- Retain a confirmed shard across two-minute refreshes; changed IDs still need confirmation and system changes clear the old shard.

Offline replay reads the shard twice from the affected user's earlier screenshot. Existing bookmarks with unknown creation shards are not retroactively assigned a server.

## 0.0.5-alpha — 2026-10-24

- Recover coordinate row locations independently when CamDir is readable but fixed coordinate crops fail.
- Locate labeled SolarSystem/Root rows and text bounds, require agreement, cache the successful layout, and reset it on capture-size changes.
- Keep discovery bounded and rate-limited; reuse discovered camera bounds when fixed camera crops fail.
- Keep coordinate failure diagnostics visible between heading-only samples.

Offline replay recovered the same position from a supplied 2560x1440 game region, shifted coordinate rows with readable CamDir, and 1.5x text scaling. The original screenshot also reads with the old fixed path offline, so this does not claim to reproduce or resolve every live capture failure. Additional machine testing is needed.

## 0.0.4-alpha — 2026-10-24

- Publish the Rust application and portable Windows x64 build with bundled OCR models/runtime; no Python installation required for the portable app.
- Retain compatible bookmarks, mining fields, notes, sharing, categories, scanning, QT routes/alerts, map and overlays, with explicit import from previous data folders.
- Improve bounded OCR scheduling, cross-row validation and guidance continuity; use 15 Hz arrow animation and alternating system/shard checks.
- Enlarge the map with a fixed three-row guidance section that does not resize on reading changes.
- Add configurable global F10 overlay toggle and Classic/MISC/Anvil/Drake/Aegis/Argo visual themes; remove the strafe reminder.
- Add the off-by-default 3D bookmark projection test with manual vertical FOV. Live alignment remains experimental.
- Keep Python 0.0.3-alpha source as a reference; preserve independent-project notices and PolyForm Noncommercial licensing.

Known limits: OCR can miss text; projected marker FOV/alignment needs live testing; exclusive fullscreen and other physical display configurations are not guaranteed.

## 0.0.3-alpha — 2026-10-23



- Add a map interface with orbit, pan, zoom, system/route framing, and route profile.

- Select bookmarks and inspect clickable QT-point labels on the map.

- Add a cached starfield, approximate star positions, and clearer route markers.

- Add primary-planet rings for Stanton and Pyro, plus ten textured Aaron Halo

  bands with visibility switches, band selection, and zoom-dependent labels.

- Retain bookmark library, scan references, capture settings, and flight guidance.



Nyx primary-planet rings are unavailable in the current catalog. Halo geometry

uses an approximate Cornerstone 3.16.1 survey; texture represents no actual rocks.

Map views and cached rendering were smoke-tested; all 31 automated tests pass.

Tested game build remains 4.10.2-LIVE.12913470.





## 0.0.2-alpha — 2026-10-23



- Show suggested QT marker pairs beside bookmarks, without adding overlay clutter.

- Show a single planet or moon when a bookmark falls within its cataloged ROI.

- Bundle 70 community destinations across Stanton, Pyro, and Nyx. Compare finite

  routes within the same system, account for arrival radii, and reject modeled

  paths through cataloged bodies.

- Cache suggestions when sorting or filtering bookmarks. No additional OCR work.



The interface shows marker names only. Routes are offline estimates: some station

positions use container centers, ROI uses container radii, and live QT availability

is not checked. Catalog snapshot: 2026-10-21, Wiki build 4.10.2-LIVE.12881860.

Tested game build remains 4.10.2-LIVE.12913470. All 31 automated tests pass.



## 0.0.1-alpha — 2026-10-18



Initial public source prerelease: screen-capture/OCR bookmarks, manual and asteroid entry, mining metadata and filters, sharing via scbm URIs, navigation overlays and QT alerts, scanning reference tables and RS overlays, saved overlay presets, and independent-project documentation.



Tested game build: Star Citizen 4.10.2-LIVE.12913470.



Known limitations: OCR depends on visible text; HUD glare and overlap can cause missed or incorrect readings. Guidance and QT timing are estimates. Broad hardware, resolution, DPI, and game-version compatibility remain unverified.



Local experiments do not increment the published version. Update version.py and this changelog when preparing the next intentional public release.

