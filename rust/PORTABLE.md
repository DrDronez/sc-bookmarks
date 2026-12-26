# SC Bookmarks 0.0.14-alpha — portable Rust build

Extract all ZIP contents into a writable folder, then open **SC-Bookmarks.exe**.
No Python, pip, Rust compiler, model download, or administrator access is required.
Keep the runtime and licenses folders beside the executable. Windows 10/11 x64,
Windows Graphics Capture support, and an OpenGL-capable graphics driver are required.

Startup checks public GitHub releases in the background, including alpha releases.
If an update is available, a dismissible notice shows up to three short change
bullets and a repository link. Offline/failed checks stay quiet and time out after
15 seconds. No bookmarks or settings are sent. Download and install updates manually.

In Star Citizen enable `r_displayinfo 3`. SC Bookmarks starts capture automatically when the game window is available. The game
may be in the background; its window must be restored and continue rendering.
Capture is read-only. This program does not send game keystrokes, inject code,
read game memory, or modify game files. Optional 5.0 Telemetry, when enabled,
reads the game's local TelemetryStream on 127.0.0.1 only.

Select a bookmark to show its route and flight overlay. In QT the overlay shows
closest-approach timing; arm the audible exit cue and exit QT manually. Out of QT,
CamDir supplies left/right/up/down guidance and ETA at current closing speed.
Keep the cockpit view centered with freelook off. A stale reading pauses steering
and alerts while retaining an explicitly marked distance estimate.

Use Bookmark here or Capture in 8s for a ship location. Bookmark asteroid reads
the visible SCAN RESULTS, centered target range, coordinates and orientation and
opens a review editor before saving. Review OCR values. Mining permits repeated
ore rows and inert material; derived SCU updates from size and composition.

The library supports category order/rename (Mining stays fixed), notes, filtering
by ore and minimum quality, sorting, copy/paste links, and confirmed deletion.
Double-click a bookmark to edit. The Scanning tab contains all three reference
charts. Identify RS contacts is enabled by default; turn it off on the Capture tab if desired.
Full searches are throttled; located badges receive smaller follow-up reads.
Labels last up to ten seconds and identify the RS value they describe.

Settings places the flight overlay anywhere within the game window and saves
named ship presets. The map includes Stanton, Pyro and Nyx, QT markers, selected
routes, your location, approximate stars, planet guides and Aaron Halo bands.
Route profile magnifies offsets independently; it is not a second distance scale.

Use **Import previous data folder** and select the previous `navigator-data`
folder by entering its path. Import is available before saving a new library;
otherwise copy/paste bookmark links to merge. Original data is never changed.
Portable data is stored in `navigator-data-rust` beside this executable. Back up
that folder. If it is not writable, move the application to your user folders.

**Enable scbm links** registers this copy for `scbm://` links for the current
Windows user. Shared links load into the running instance. Re-enable after moving
the application. Registration does not require administrator rights.

This is a fully independent community project. Cloud Imperium Games, Roberts
Space Industries and their affiliates had no involvement in its development,
funding, review or distribution and do not sponsor or endorse it. Star Citizen
and related names remain their owners' trademarks. No game artwork is bundled.
The game reference build was 4.10.2-live.12913470; OCR can vary with game updates,
lighting, UI scaling and Windows capture support. Community map data is approximate.

Project code: PolyForm Noncommercial (see LICENSE). Separate dependencies and
runtime/model assets retain their own licenses; see THIRD_PARTY_NOTICES.md and
licenses/. Release downloads: https://github.com/DrDronez/sc-bookmarks/releases.


## Overlay controls

F10 hides/shows all overlay visuals, without stopping capture or disarming audible alerts. Settings lets you choose another F-key and optional modifiers; Windows hotkey conflicts are reported in the app status. Save to apply. This uses a Windows hotkey registration, never sends game keystrokes, and does not hook the game.

Settings offers Classic, MISC, Anvil, Drake, Aegis and Argo-inspired visual themes. These are original color/line treatments, not official artwork. Classic remains default. The “Don't strafe” reminder has been removed; guidance uses camera orientation and tolerates lateral motion.

The optional **3D bookmark test** defaults off and adds a projected diamond within 5 km in the current system outside QT. Set the camera's **vertical FOV** in Settings (initially 60 degrees); changing zoom may require adjustment. Alignment has not yet been verified across cockpit cameras. This indicates a saved estimated point, not an object's silhouette or occlusion. Normal guidance remains available for offscreen targets. The marker hides on stale readings.

Desktop overlays are intended for borderless/windowed play. Exclusive-fullscreen behavior is not guaranteed. No universal OCR accuracy or FPS claim is made.

## Community bookmarks and capture controls

The Community tab contains 2,901 researched POIs, kept separate from your personal library. Search, sort, or filter by system, type, verified QT status and navigability. Placeholder/uninitialized entries and entries within 1 km in comparable coordinate frames have been removed. Data is a snapshot and may be outdated. Entries with supported coordinates can be navigated to or copied without capture. Planet-local coordinates retain their container and use a clock-based rotation estimate. Entries missing coordinates or using unsupported frames explain why actions are unavailable.

Capture starts automatically when the game window becomes available. Capture-dependent buttons are disabled until usable. Settings offers **Hide yellow capture border (if Windows allows)**, applied on the next capture start; unsupported configurations fall back to normal capture.

Portable ZIP layout: `SC-Bookmarks.exe`, runtime libraries, README and notices are at the archive root; `runtime/` and `licenses/` remain required support folders. Extract everything into your chosen application folder. GitHub-generated Source code archives retain GitHub's standard enclosing directory; use the Windows x64 release asset to run the app.

Arrival ETA uses `hh:mm:ss`. With fresh current coordinates, the interface also shows **Closest approach via [QT marker] (from here)** when a finite jump leg improves the approach by more than 1 km and catalog uncertainty. The catalog route remains visible; the map shows that catalog route. Suggestions are geometric and do not verify game QT availability, spool-up or minimum jump distance. The title bar identifies the running application version.

In Settings, enable **3D bookmark marker (experimental)** and **Also show beyond 5 km (same system only)** for a distant projected diamond. The extension defaults off. It requires a known matching system and fresh position/camera readings; it is hidden in QT, behind the camera and offscreen. Manual FOV alignment remains experimental. Distance labels switch from meters to kilometers at range.

Community destinations now support source system coordinates and supported container-local positions. Container-local destinations use a clock-based rotation estimate, refreshed once per second; validate them in game because source data and clock accuracy affect alignment. Version-3 links preserve the container and local coordinates and require 0.0.10-alpha or newer. Copy and queue navigation without capture. Missing coordinates and unsupported tilted frames cannot provide valid destinations and display a reason. Editing XYZ of a container-relative bookmark converts it to a fixed system-coordinate bookmark.

## Refineries and work orders

Open Refineries / Find a refinery, enter your ore load or use a selected mining bookmark,
and select a refinery name for its details. Compare reported bonuses and approach distances;
confirm the actual quote in game. Refresh data downloads public UEX reference data only.

Choose Add refinery job to record ore batches, method, fee and completion time.
Use a duration or your PC's local date/time; completion is stored in UTC.
Work orders supports advance/completion reminders, snooze and collected status.
Keep the app running or minimized for alerts. After closing it, missed alerts appear on reopening.
Terminal quote records your entered output; manual estimates use your supplied recovery percentage.
Jobs are stored in navigator-data-rust/refinery-work-orders.json with a last-good backup.
Refinery comparison does not submit or collect any in-game jobs.

## Optional 5.0 Telemetry sidecar

5.0 Telemetry is off until you enable **Use game telemetry (read-only)** in the
Telemetry panel. The sidecar subscribes to Star Citizen's local
`GameTelemetryService.TelemetryStream` on `127.0.0.1` only (default port 2942).
Host is fixed to loopback. Fresh telemetry can supply shard ID, star system and
quantum-travel state; each field falls back to OCR when telemetry is missing,
stale (about 1.5 seconds) or disconnected. Position and camera direction stay on
OCR. Manual system override still wins.

The telemetry passphrase is a secret. Enter it and choose **Connect (Session
Only)** to keep it in memory for this launch, or **Save to Windows Credential
Manager** to store it as a generic credential named
`sc-bookmarks/telemetry-passphrase` for the signed-in Windows user. **Clear
Saved** removes that credential. The passphrase is never written to
`navigator-data-rust`, logs or git. `SC_TELEMETRY_PASSPHRASE` is a development
override only.

Enable the game's telemetry service and passphrase in Star Citizen before
connecting. This sidecar has not been validated against a live 5.0 client in
this release. OCR capture and overlay guidance continue to work with telemetry
left off.

## Opt-in QT Auto-Drop

QT Auto-Drop is off on every launch. Check **Allow QT Auto-Drop via Telemetry
Actions** only for the current session; the choice is never saved. While it is
unchecked the app makes no `TriggerGameAction` calls and stays read-only.

Auto-Drop uses only official `ListTriggerableActions` / `TriggerGameAction`
calls on `127.0.0.1`. It sends no keystrokes or mouse input. Star Citizen must
have Game Telemetry Actions enabled, and telemetry must be connected.

Arm Auto-Drop for one jump. It fires at most once, then disarms. It also
disarms without firing if QT leaves travel, telemetry disconnects or goes
stale, the destination or navigation target changes, you uncheck the opt-in, or
you click **DISARM**.

- **Nav-Guided** drops at closest approach to the selected bookmark, using the
  same closest-approach timing as the flight overlay, minus a lead time
  (default 500 ms).
- **Manual remaining distance** drops when QT remaining distance reaches the
  value you enter, in km or Mm.

Choose one of `v_toggle_qdrive_engagement`, `v_power_set_off` or
`v_power_toggle`. Hold duration is sent only when the game lists the action as
holdable. Live 5.0 Auto-Drop has not been validated in this release; keep the
audible QT exit cue and be ready to leave QT yourself.
