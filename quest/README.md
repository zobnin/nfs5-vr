# NFS5 VR for Meta Quest

This standalone development build targets Quest 2, 3 and 3S. Quest 2 has not been tested on hardware. With valid game files and no pending update, opening the app starts VR automatically at the original profile chooser. The launcher closes when the game starts. Quitting VR leaves no launcher panel behind. Select a driver or create a profile with the on-screen keyboard. **Single Player** leads to Quick Race, **Evolution** to the garage and tournaments, and **Factory Driver** to the missions.

The base is [OpenUnleashed v0.4.0](https://github.com/Second-Boot/Open-Unleashed/tree/v0.4.0), commit `146b207a`. The APK uses its own application ID `io.github.nfs5vr` and its own storage. You need the PC game data from your copy of Porsche Unleashed. Keep that data, local saves and the signing key outside Git.

## Build on Linux

Run all commands from the repository root. The tested setup uses JDK 21, Android SDK platform 34, build tools 34.0.0, platform tools, NDK 29.0.14206865, CMake 3.22.1 and Ninja. Install Rust via rustup. The scripts also use Python 3, curl, zip, unzip and sha256sum.

```sh
rustup toolchain install 1.97.1 --profile minimal
rustup target add --toolchain 1.97.1 aarch64-linux-android
cargo +1.97.1 install --locked --root "$PWD/build/quest/tools" cargo-ndk --version 4.1.2
quest/build.sh
```

Override `ANDROID_HOME`, `ANDROID_NDK_HOME` or `JAVA_HOME` for custom paths. The wrapper defaults to `~/Android/Sdk` and `/usr/lib/jvm/java-21-openjdk`. It fetches the Khronos OpenXR Android loader 1.1.43 from Maven Central and verifies its SHA-256. Set `OPENXR_AAR` to use a local copy of the same archive.

The output is `build/quest/NFS5-VR.apk`. Quest builds use a temporary Cargo target directory and remove it on exit, including after a failed build. An explicit `CARGO_TARGET_DIR` stays under your control. Keep `build/quest/debug.keystore` for in-place updates.

## Install and drive

Select the headset with `ANDROID_SERIAL` if more than one device is connected. Enable developer mode and authorize ADB on the headset.

```sh
adb devices -l
adb install -r build/quest/NFS5-VR.apk
```

Open **NFS5 VR**. Choose **Installed game** for the PC folder containing `GameData` and `FEData` or the root of a mounted CD. Choose **ISO, BIN or ZIP** for a game ZIP or an original disc image. A single data track works as a 2048-byte ISO or a 2352-byte BIN (Mode 1 or Mode 2 Form 1). For BIN/CUE select the BIN or a folder with just one image. Extract RAR archives first. Multi-track images are unsupported. **Transfer over Wi-Fi** opens the original network receiver.

After the first successful import, return to the launcher to start VR automatically. If a required file is missing, truncated or has an invalid header, the launcher stays open for repair. A trimmed installation without chapter movies can still launch. A valid ISO or BIN restores missing files, including movies and history, and replaces individual files that fail the size or header checks. Other installed files, including translations and add-ons, keep priority over the disc. Importing a PC installation by folder, ZIP or Wi-Fi replaces matching files and keeps disc-only files. The importer validates the sources and stages the combined set before replacing game directories. Player saves stay separate.

For headsets without a system picker, place one ISO or BIN in `/sdcard/Android/data/io.github.nfs5vr/files/disc/` and reopen the launcher. This folder is separate from the installed game. Select **Import** beside the image name.

### Open the launcher

To import more files or check for updates manually, cancel the startup update check to stay in the launcher. On any build, including local builds that skip the check, exit the game and run this command from a connected computer.

```sh
adb shell am start -n io.github.nfs5vr/.QuestHome --ez showLauncher true
```

For an internal development installation, the Linux helper below adds missing data and stores the image and matching CUE in the private `files/disc/` directory. It checks the hashes of the staged files, existing data and saves. It does not start or stop Android activities. With `--plan PATH` it compares against a local installation without using ADB.

```sh
sh quest/with-target.sh sh -eu <<'DISC'
cargo +1.97.1 build --locked -p open-unleashed --bin open-unleashed --features quest
python3 quest/push_disc.py /path/to/NFS_PU.bin --plan /path/to/installed/game
python3 quest/push_disc.py /path/to/NFS_PU.bin
DISC
```

### APK updates

The launcher checks stable GitHub Releases from `zobnin/nfs5-vr` on startup in release builds. **Check for updates** runs a manual check in any build, including skipped versions. When an update is offered the launcher waits for a choice. **Later** or **Skip version** continues to the installed game. An offline check times out after 2.5 seconds and allows play. Cancel the startup check to stay in the launcher. Android confirms installation. Production updates need the same signing certificate, a higher version code, a matching application ID and a newer version name. Local builds normally have a separate signing key.

Use a tag of the form `vX.Y.Z` matching the workspace version. With a release keystore the build also creates `NFS5-VR-vX.Y.Z-arm64-v8a.apk` and its `.apk.sha256` file. Publish both as release assets. A GitHub SHA-256 digest also works. To exercise the updater offline compile `quest/java/GitHubRelease.java` and `quest/tests/ReleaseTest.java` with org.json on the classpath and run `io.github.nfs5vr.ReleaseTest`.

### First installation over USB

For a first install over USB, set `NFS5_GAME_PATH` to the imported directory containing `GameData` and `FEData`. The following Linux commands use internal storage on a debuggable build. Only use this on a fresh install with no existing game data. Stop on any error. For updates use just `adb install -r` above.

```sh
set -eu
adb shell "run-as io.github.nfs5vr mkdir files/game"
tar -cf - -C "$NFS5_GAME_PATH" GameData FEData fe.txt version.txt -C "$PWD" enhanced |
    adb shell -T "run-as io.github.nfs5vr tar -xf - -C files/game"
```

## Touch controls

| Control | Menu | Race |
| --- | --- | --- |
| Left stick | Move selection | Steer |
| Right stick up/down | Scroll the open drop-down or the list under the pointer. Hold to repeat. | — |
| Right controller and trigger | Point and click, including on the on-screen keyboard | Accelerate |
| Left trigger (LT) | Open Options | Brake |
| A | Confirm | Handbrake |
| B | Back or skip the Evolution intro | Headlights |
| X | Recenter the panel | Recenter the seat while looking forward |
| Y | Start the selected event when Race is enabled | Return the car to the track |
| Left and right grips | Previous and next tab or [actions on a selected part](#parts) | Shift down and up |
| Right stick click | | Horn |
| Left Menu | Quit prompt | Pause or resume |

In **Options → Controllers**, pick two gold actions to exchange their race bindings. **B** cancels the first pick. **Defaults** restores the original race controls. Menu controls stay fixed. Use the right trigger to take over from stick navigation.

Use the right trigger to type in text fields. The sale price and decal number use a numeric keypad. **DEL** removes the last character.

In the **Evolution** garage, **Sell** suggests the highest asking price with at least an 80% chance of a full-price offer per market update. If that would require a discount, the game uses the current garage value and a buyer may offer less. Select **OK** to list the car or **Cancel** to leave it unlisted. Accepting an offer is a separate step.

Use the left stick and A or B for the pause menu. New profiles default to automatic shifting. The in-game transmission option remains available.

Both triggers give proportional control. A short smoothing filter softens changes in pressure, with a quicker response on the brake and a faster release on both pedals. Steering and menu clicks keep their usual response.

The original game's DirectInput force feedback drives the Touch controllers through OpenXR. Impacts and landings produce brief pulses, weighted toward the side of the impact. Changes in road feedback give a lighter tap. Engine vibration and steering spring forces are omitted on Touch.

### Parts

Use the left stick to highlight a part. The **L** and **R** prompts show what each grip does. Press once per action. The right trigger still clicks the button you point at.

| List | Left grip | Right grip |
| --- | --- | --- |
| Car setup | Read the description | Install or uninstall |
| Parts shop | Read the description | Add a purchase or sale to the shopping list |
| Advanced repair | Repair | Replace |
| Shopping or repair list | — | Remove the item |

## Photo mode

Select **Photo mode** in the single-player pause menu. The race stays paused and a flat screen shows the free camera. The left stick moves the camera and the right stick turns it. The triggers lower and raise the camera. The grips zoom out and in. **Y** toggles the HUD. Click the right stick to hide or show the controls.

**A** saves a PNG in the app’s `files/photos/` folder without the controls. **B** or **Menu** returns to the pause menu.

## Results and replays

After a race, the results and replay appear on a flat screen in front of you. Saved replays use the same screen. Release the accelerator, aim the right controller and click with the right trigger. Press **X** to recenter the screen. Click a results page or press **A** to advance it.

On Quest the replay clock follows the predicted display time. At ¼×, ½×, 1× and 2×, playback advances the 64 Hz simulation and the interpolation between poses together. Changing speed keeps the current fractional pose. Pausing freezes it while the cursor and controls stay responsive.

The bottom toolbar stays visible during playback. From left to right, the single-player controls change the camera, restart the replay, pause or resume, exit, change speed, show results and save. The replay camera follows the game, so you can turn your head without moving the shot.

To save, click the disk icon and enter a name on the on-screen keyboard. Click **Save** or press **A**. Leaving the name blank picks the first free `Replay<n>` name. **B** cancels the dialog. Starting another race returns you to the stereo cockpit.

## Graphics

See [Performance on Quest 2](../README.md#performance-on-quest-2) for suggested settings and how to compare frame rates. On Quest 2 the menu labels the OpenXR recommended resolution **native**. The lowest resolution is shown in pixels and uses 80% of each recommended dimension.

Cockpit mirrors use the glass surface of each car, including the rounded side mirrors. The renderer fits each reflection to the shape of the glass as seen from the driver's seat, then keeps it attached to the surface as you lean. This centres the reflections on the 356 A and B and keeps them off the mounting stalks.

In exterior views of cars, VR limits the depth offset of each material layer to about 2 mm per step. This keeps gauges and steering wheels behind opaque body panels at race distances while retaining the full interior behind the windows. The driver's own cockpit keeps its original layer order.

The sun keeps a fixed direction, angular size and orientation in the sky. Each eye projects the same two texture layers. The original paint highlights use a common frame aligned with the car, so looking out of a side window no longer drags the highlights across the bodywork. Fog and visibility still use the tracked cameras.

Track lamp halos face the driver's seat. Their original rotation follows the distance from the seat and the direction of the car. Turning, tilting or leaning your head changes the view of the lamps without spinning their textures. Mirrors, reflections and flat replays keep their own camera-based rotation.

**Options → Graphics → Advanced settings → Lens flare** controls the circular sun reflections on the camera. It starts off for each driver. The game saves this choice and the Touch bindings per driver in `quest-settings.json`. Deleting a driver clears that driver’s settings. The original graphics quality options use their maximum levels in VR. Use **Options → Graphics → Screen size** to change the resolution per eye. Quest 3 defaults to 2064 × 2208, the number of pixels on each panel. Quest 3S defaults to 1832 × 1920. The **XR** preset uses the runtime recommendation (1680 × 1760 on the tested Quest 3). The list also offers 80% and 110% of the recommended dimensions within the runtime limits. A change replaces the stereo swapchain between frames. The race renders directly at the chosen size with desktop scaling and temporal upscaling disabled.

**Options → Graphics → Refresh rate** defaults to **Auto**. Other entries come from the headset through OpenXR. The runtime controls the actual refresh rate. Turn on **Advanced settings → FPS counter** to see successful stereo submissions per second during a race. In the cockpit the counter appears next to the race time on the in-car display. It starts off. All three settings are shared by the drivers on this headset. The game writes `quest-display.json` after the headset applies the settings. If OpenXR rejects a mode, the menu and saved settings reflect the fallback.

Quest uses the original game's lighting by default. The original headlight texture and vertex lighting are retained. At night the projection fades at the edges of the beam to avoid sudden changes in brightness across entire road sections. Tunnel lighting, car shadows, environment textures, fog, water and wet roads use the original effects. Added light sources, automatic tunnel headlights, dynamic reflection maps and HDR effects are off. The separate lens flare switch remains off by default.

**Graphics → Enhancements → Atmosphere and effects → Light shafts** defaults to **Medium**. On daytime tracks with a sun, rays follow the gaps between trees and other scenery. Each eye uses the position of the sun in its own view. At 4× MSAA the multiview pass resolves a one-byte coverage mask alongside the scene. The renderer blurs the sky mask toward the sun at reduced resolution and blends it into each eye before drawing the HUD. Other sample counts and separate eye passes use the scene depth instead. This effect works with HDR off and keeps multiview available.

The VR preset uses 16× anisotropic filtering, twice the original draw distance and an optional local texture pack. MSAA is off by default to reduce frame time in traffic. Select 2× or 4× under **Image → Anti-aliasing (MSAA)** for smoother edges. **Graphics → Enhancements → Defaults** restores this preset. Light and Auto also keep the original lighting.

The Quest default for **Rounded details** is **Soft**. Existing profiles keep their saved graphics settings until you change them or select **Defaults**. To check a saved setting, open **Options → Graphics → Enhancements** and select **More...** twice at the bottom right. On page 3, under **Surfaces**, **Rounded details** is the second row from the bottom. **Off** keeps the original car geometry. **Soft** and **Strong** smooth the wheels, lamp lenses, side mirrors, exhaust tips, steering wheels and police sirens. Body panels keep their original geometry.

## Driving from the cockpit

Sit comfortably, look straight ahead and press **X**. The game centres your eyes behind the steering wheel for the selected body style. OpenXR supplies your eye separation and head movement. Changing the driver skin keeps the same seating position.

The VR camera estimates the eye position of a 1.75 m driver from the model's neutral pose. It uses the belt line as an estimate of hip height and the head shape to locate the eyes, following [UMTRI's driver measurements, figures 6 and 10](https://mreed.umtri.umich.edu/mreed/pubs/Reed_2001%20UMTRI%202001-08%20Head%20Restraint.pdf). The renderer adjusts the result for the steering wheel and windshield. Both police 356s use the 356 B reference pose because their models omit the driver. Cars without the required geometry retain their original camera settings.

On the 356, 356 A and 356 B, the renderer fits the gauge faces and small indicator lights to the selected dashboard when it loads the car. The needles rotate parallel to the dials. This adjustment leaves the original model files and collision geometry intact.

Look to the right of the wheel for the map, speed, gear, race position, lap or route progress and time. The start countdown and wrong-way warning also appear here. The display stays fixed in the car as you turn your head. In the 935 and GT1 the map sits above the statistics to fit beside the door. The cockpit uses the game's free-look setting, which hides the driver's arms to keep the instruments visible. Pausing during a race keeps you in the car.

The car diagram under the map shows damage by zone and the average across all zones. Four readings below the race statistics show engine wear, steering damage, body damage and suspension wear. Higher percentages mean more damage. The numbers turn yellow at 30% and red at 70%. In missions with a damage limit, the overall reading also turns red when you exceed it.

Each car uses the mirrors in its own model. They show different regions of one 960 × 336 rear view, with a neutral 0.85 RGB multiplier. The head moves relative to the glass, while the rear camera stays fixed to the car. A car with only one mirror shows only that mirror.

The cockpit updates the rear view every other rendered frame (36 updates per second at 72 FPS), including in traffic and during turns. It skips the rear view when no mirror is visible to either eye. Each capture covers the glass of all mirrors with a 16-pixel margin so a head turn can reveal another mirror on the following frame. When a capture is skipped, the CPU also skips building the rear car, skid, track and effect draw lists. Article registration, active particle systems, sky and weather still advance.

In mirrored races, each eye follows the reflected seat and head movement. The instrument panel remains readable on the right and each mirror shows its own side of the road.

If the headset sleeps while the audio queue is full, the mixer retains stops, voice releases, silence and audio quality changes for the next device callback. It discards stale per-frame updates during the stall.

## Verification

For a desktop check, use the [Linux build dependencies](../docs/en/building.md) and set `NFS5_GAME_PATH` as above. A ZIP can be imported with the desktop binary's `--import /path/to/game.zip "$NFS5_GAME_PATH"` option. Use an empty destination for a new import.

```sh
sh quest/with-target.sh sh -eu <<'CHECK'
export RUSTUP_TOOLCHAIN=1.97.1
cargo test --locked -p nfs-renderer -p nfs-input -p nfs-transfer --lib --tests --features nfs-renderer/quest
cargo test --locked -p open-unleashed --bin open-unleashed --features quest quest_cockpit -- --include-ignored
mkdir -p build/quest
export NFS_VIEW=1 NFS_CAMERA=3 NFS_ENH=E2=3,E5=3,E13=2,E41=1,E42=1 NFS_MUTE=1
NFS5_VR_PREVIEW=1 NFS_RENDER_THREAD=0 cargo run --locked -p open-unleashed --bin open-unleashed --features quest -- alps 993 --opponents 3 --screenshot "$PWD/build/quest/pair.png"
"$CARGO_TARGET_DIR/debug/open-unleashed" alps 993 --opponents 3 --autotest 15 --follow --record "$PWD/build/quest/auto.csv"
CHECK
```

Add `--nocapture` after `--include-ignored` in the cockpit test to print the eye midpoint for each model, zero-based style and roof setting. The three coordinates are metres right, up and forward from the car's draw origin before race mirroring.

The stereo still uses synthetic eye poses 64 mm apart and asymmetric fields of view. It exercises the cockpit, both texture layers, shared depth buffer and the same per-eye draw code as the headset. Add `NFS5_PREVIEW_YAW=33 NFS5_PREVIEW_PITCH=-9` to look at the dashboard, or `NFS5_PREVIEW_YAW=-42` to inspect the left mirror. Use `NFS5_PREVIEW_ROLL=30` to check the sun against the horizon. All angles are in degrees. To inspect the 356 instruments from the side, use `NFS5_PREVIEW_OFFSET=0.29,-0.09,0.29 NFS5_PREVIEW_YAW=-47 NFS5_PREVIEW_PITCH=-15`. The three offsets are metres right, up and forward from the seat.

Run `sh quest/with-target.sh cargo +1.97.1 test --locked -p nfs-game --lib instruments -- --include-ignored` with `NFS5_GAME_PATH` set to check all 27 body styles in the 356 family, including the three lights between the main dials on the early 356.

On the headset, look for the OpenXR runtime name, per-eye resolution, session focus and any GPU errors in `adb logcat -s OpenUnleashed`. Check tracking, recentering, controller input and resume after removing the headset. Check `Quest submitted eye textures` for the size of the two array layers, `Quest display rate changed` for refresh events and `Quest frame timing` for stereo FPS, predicted display period and missed intervals. Measure sustained frame times in the VR race. The existing Android benchmark exercises the flat activity.

### Recording a full Quest race

The local CSV recorder is opt-in. On a development APK, select the headset with `ANDROID_SERIAL`. Before starting NFS5 VR, arm it once with

```sh
adb shell run-as io.github.nfs5vr --user 0 touch files/.local/share/PorscheUnleashed/render-trace.enabled
```

Start the game normally. Play a race, then pause or return to the menu and allow one second for the background writer to flush. USB can be unplugged during the drive. A session starts with the first race in the process. Four rotating files of approximately 8 MiB each keep the most recent frames on the device. Pause menus, automatic replay, results screens and unfocused frames do not continuously fill the trace. Filenames contain a session time and part number. The recorder collects game and rendering metrics only. It does not record audio, video or headset poses.

From the repository root, collect the files into a new directory and analyse them with Python 3.10 or newer.

```sh
dest=$(mktemp -d)
adb exec-out run-as io.github.nfs5vr --user 0 tar -C files/.local/share/PorscheUnleashed -cf - render-traces > "$dest/race.tar"
tar -xf "$dest/race.tar" -C "$dest"
python3 quest/render_trace.py "$dest/render-traces"
```

To disable future recordings, remove just the marker and restart the game. The CSV files remain available.

```sh
adb shell run-as io.github.nfs5vr --user 0 rm -f files/.local/share/PorscheUnleashed/render-trace.enabled
```

The process reads the marker once. `NFS5_RENDER_TRACE=1` or `0` overrides the marker for a diagnostic launch. Keep `NFS_RENDER_THREAD=0` as set by QuestRace. Leave `NFS_GPU_PROFILE` unset. The separate blocking profiler changes frame pacing.

Each row describes a stereo frame. Use differences of `end_us` for wall time, and differences of OpenXR predicted times `xr_ns` versus `period_ns` for missed intervals. `slice` is the car's position in the track sequence. CPU fields are elapsed microseconds. `submit_us`, `acquire_us`, `end_xr_us` and `pipeline_us` overlap broader CPU stages. Do not add them to the frame time. `mirror_px` gives the scissor area when the mirror was rendered. Zero covers both a hidden mirror and a reused texture.

GPU timestamps sample at most one pair in three, without waiting for readback. Join `(session, gpu_frame)` to `(session, frame)` for the source frame. A zero `gpu_frame` means no sample arrived. GPU values are sums of timed passes. Main, mirror, environment and sprite fields are subsets of that sum. A full writer queue drops rows and increments `dropped`. The script excludes gaps in frame IDs and reports the moving part of the drive separately.

### Automated cockpit races

Use a development APK with the game data installed, ADB and Python 3.10 or later. Select the headset with `ANDROID_SERIAL` and close NFS5 VR and its launcher. Keep the headset awake with the game in focus. Leave it on a stable surface during the test. The script starts a new VR session per track and closes each test session after the finish or timeout.

```sh
python3 quest/ai_drive.py
python3 quest/ai_drive.py castle forest monaco3 --car 914 --opponents 7
python3 quest/ai_drive.py all --captures 0
python3 quest/ai_drive.py --graphics-defaults forest castle monaco3
```

The default route covers Forest, Foothills, Coastal, Castle and Monaco 3 with a 993, seven opponents, light traffic and one lap. `all` selects all 14 race layouts. Use `--backwards`, `--laps`, `--traffic 0..3` or `--timeout` in seconds to adjust the run. Both passes use `NFS_FE_TIME=42` and `NFS_TRAFFIC_SEED=42` to repeat the vehicle selection, paint and traffic. The game loads the opponent driver for the player's car with `--follow` and `NFS_AUTOPILOT=ai`. The live test sets `NFS5_AI_FORWARD=1` to keep the camera level relative to the car even when the headset is tilted. Both eyes retain the runtime's field of view and eye separation. Normal driving, panels and replays retain head tracking. The script checks both the AI and camera messages in the log and rejects older APKs without this option.

Each pass has separate saves and trace files. It copies the current enhancements and Quest display configuration when available. Use `--graphics-defaults` to test the APK’s default graphics settings with the same resolution and refresh rate. This leaves your saved settings intact. The first track starts with a fresh shader cache. Later tracks in the same batch can reuse it. The script stops the batch if live frames stop arriving. A stalled driver, an unfinished race or a gap in the trace is flagged in the report.

Open `report.md` in the new `build/quest/diagnostics/ai-*` directory. `summary.json` includes the grid and the race separately. Each track has a log, raw frame CSV files, `sectors.csv` for groups of 20 slices and `events.csv` if any frames need attention. Events include missed display intervals, frames taking at least 1.5 display periods, empty draws and sudden changes of at least 40 visible items and 25 percent. A visibility change can occur on a normal bend or with head movement.

After timing the races, the script runs the AI again for up to two sites per track. It renders fixed-pose stereo previews four simulation ticks before the event, at the event and four ticks after it. The report links these PNGs only when the simulated car is within five metres of the recorded position. These previews cannot reproduce every headset pose, frame timing issue or texture flicker. Use `--captures 0` to skip this pass or `--captures 1` through `6` to change the limit.

### Comparing stereo paths

Use the same car, track, camera, opponent count and resolution for both runs. Let shader compilation finish and confirm that tracking is valid. Check the following log entries.

- `Quest render thread registered` confirms that OpenXR accepted the renderer thread at session start. If thread registration is unavailable, the game keeps the default scheduling.
- `Quest multiview stereo pass` reports the per-eye dimensions and MSAA sample count when multiview first draws.
- `Quest stereo material paths` counts scene items, visible items and surfaces eligible for prelit shading. The renderer rejects a static mesh only when its bounds miss both eye frusta. Projectors, active per-pixel lighting and reflections keep the general shader.
- `Quest frame timing` counts stereo frames. In a separate diagnostic run with `NFS_GPU_PROFILE=1`, the pass timer reports a stereo pair in multiview and one eye in the two-pass path. Its blocking readback affects FPS.

On Android the music feeder opens the archive, reads each track and prepares its stream in the background. The log entry `music feeder ready` reports the track index, bytes and elapsed time in microseconds (`read_us`). A later selection or stop discards any outstanding result.

Quest multiview combines adjacent meshes when they share the same rendering state and object data. The renderer preserves triangle order and keeps two-pass materials separate. Set `NFS5_BATCH=0` to compare the draw count and main GPU time with batching disabled. The switch leaves the graphics settings and geometry unchanged.

For a debug run, use the activity's `env` extra or the preview process environment. `NFS5_MULTIVIEW=0` selects the two-pass path. `NFS5_PRELIT=0` and `NFS5_CULL=0` independently disable prelit shading and mesh culling for comparison. Culling covers both eyes and the visible part of the rear camera image. `NFS5_TRACK_LIGHTS=0` disables the specialized lamp and headlight shaders for track surfaces while keeping the other prelit shaders enabled. These switches last for the process and do not change the player's graphics settings.

For a repeatable comparison without wearing the headset, set `NFS5_VR=0 NFS5_VR_PREVIEW=1 NFS5_STEREO_BENCH=1 NFS_SHOT_SIZE=4128x2208` in a scripted screenshot run. These debug switches select a fixed pose and skip OpenXR. Set `NFS5_SAVE_DIR` and `XDG_DATA_HOME` to private test directories. The game draws the same scene into two layers, warms both paths, waits for pipeline compilation, and alternates batches of 24 stereo pairs. Each `Quest fixed stereo benchmark` log entry reports mean milliseconds per pair including submission and GPU completion. This excludes physics, display pacing, updates to mirrors and reflection maps, and screenshot readback. Verify the track, settings and sample count in the log before comparing.

To profile the optional enhanced track lights, explicitly enable them with `NFS_ENH=E1=3,E2=3,E5=3,E15=2,E23=2,E24=1,E41=1` and add `NFS5_BENCH_TRACK_LIGHTS=1` to that benchmark. Both paths keep multiview enabled. In batches marked `light_test=true`, `stereo=false` uses general lighting and `stereo=true` uses the specialized shaders on eligible surfaces. Compare median batch times within each run.

## Scope

The VR process uses OpenXR and Vulkan through wgpu. The front end renders to a world-space panel. Both eyes share a simulation step and visible scene in a race. On Vulkan devices with multiview and multisampled array support, one race pass writes both layers at the selected resolution. Each eye has its own projection, model transforms, fog and reflection viewpoint. The HUD is composited separately for each eye after MSAA resolve. The renderer falls back to separate passes for the lens probe, a custom gamma ramp, HDR, SMAA, soft particles, ambient occlusion and cascaded shadows. Predicted OpenXR display times drive the fixed 64 Hz simulation accumulator. Cars, wheels, track animations and rain sample the interpolated pose time. Loss of focus or tracking resets the frame clock so that resuming does not advance the world by the time spent away. The driver's seat comes from the car model. Outside the cockpit the race HUD uses a central 720 × 480 logical layout independent of the Android window.

On the reverse Foothills course, the original draw distance is zero for slices 0 through 185. Quest extends the nearest valid distance across that gap before applying the selected draw distance multiplier. At the default 2× setting the finish approach stays at about 753 m.

The tracked race view uses reversed floating-point depth to keep distant terrain layers separate while preserving the 45 mm cockpit near plane. Both eyes use the same depth convention. The mirror cameras and the flat menus retain their original depth range.

VR uses the most detailed original models for visible cars, wheels and track geometry, including mirror and reflection passes. Track surfaces use trilinear filtering and up to 16× anisotropy. A close surface still uses its full-resolution texture. At a distance, the renderer blends the mip levels that fit each pixel and ignores negative track LOD bias to reduce shimmer on fences, walls, foliage and road markings. Cars and cockpit instruments retain the full source level. Wheel and trim refinement defaults to **Soft**. Occlusion and the track visibility limits still apply.

During a race, collision damage updates the meshes used by the full-detail views, including the aerial when it comes from a different model level. The garage keeps its own model levels. This change affects the work needed to redraw damage. The simulation uses the same collision and damage values.

## Physics comparison

The reference was generated locally with the `nfs-pu-port` recompiler and its function-test runtime. The input was the PC installation's `Porsche.exe` with SHA-256 `96af10308b12840c7a0770ff87443a8516c3b756f34d2bc276988cc64f56b98c`. The comparison used the recompiler's double-precision x87 model and control word `0x027F`. The executable and generated game code are outside this repository.

The first pass found 238 differing states in 20,000 cases across five cars. Four cases changed the selected gear. The same inputs matched after correcting the speed source and intermediate rounding. The separate timer check ran 128 calls to `0x4A45D0` and observed counter increments of 128, 64 and 32. At 32 m/s, one position step moved the body and wheel contact points by 0.5 m.

The extended run used 1,200 initial states per simulation file, including `default.sim`. Each pair started with matching vehicle state, derived specifications and random seed. The comparison covered 103,200 states. It included inclined frames, airborne axles, reverse travel, pre-start input, human and AI control, ABS, traction control and different road surfaces.

| Reference routine | Checked outputs |
| --- | --- |
| `0x49FD30`, `0x49F160` | Pedals, steering, gear and timer, rpm, boost, wheel demands, grip limits, slip, forces, acceleration and velocity |
| `0x499730`, `0x49AEC0` | Road roughness, target, phase and wheel compression after vertical displacement |
| `0x49B7A0`, `0x49B8E0`, `0x4A2790` | Body position, orientation and signed wheel rotation |
| `0x493F10`, `0x498380` | Wall-induced yaw and the velocity, position and impact after a solid prop contact |
| `0x497B10`, `0x496860` | Separation, contact point and normal, linear and angular velocities for both cars |

The run found no numerical differences in the checked outputs. The test supplied prepared car parameters and contact inputs. It did not validate every asset loader, collision search, damage path or complete race. Other executables, including the patched 1.06 build, were outside this comparison.

The repository contains regression tests for selected reference cases. Run these from the root with `NFS5_GAME_PATH` pointing at your extracted PC data for the track and vehicle scenarios.

```sh
sh quest/with-target.sh sh -eu <<'PHYSICS'
cargo +1.97.1 test --locked -p nfs-physics --all-targets
cargo +1.97.1 test --locked -p nfs-game --lib replay
cargo +1.97.1 test --locked -p open-unleashed --features quest --bin open-unleashed sim_version_file
PHYSICS
```

These commands run the Rust regression suite. The full comparison used a separate local harness. The [simulation version](../crates/open-unleashed/sim_version.toml) is 19. Mixed-case installations now load the same car, track and tuning tables as the retail disc. Lobby matching requires the same simulation version. An older replay can diverge when the updated physics encounters a corrected branch.
