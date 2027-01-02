# NFS5 VR for Meta Quest

NFS5 VR is an unofficial standalone port of *Need for Speed: Porsche Unleashed* for Quest 2, 3 and 3S. This development build is based on [OpenUnleashed 0.4.0](https://github.com/Second-Boot/Open-Unleashed/tree/v0.4.0). It supports driver profiles, Quick Race, Evolution and Factory Driver.

Testing has not yet included a 100% playthrough. [Automated races](quest/README.md#automated-cockpit-races) on all tracks showed a steady **72 FPS** on Quest 3 at full resolution (**2064 × 2208 per eye**).

The APK includes the engine and launcher. The original PC game files are required and must be imported separately.

[Graphics and cockpit](#graphics-and-cockpit) · [Install](#install) · [Touch controls](#touch-controls) · [Display settings](#display-settings) · [Performance](#performance-on-quest-2) · [Physics](#driving-physics) · [Build and test](#build-and-test)

<a href="https://buymeacoffee.com/zobnin"><img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" alt="Buy me a coffee" height="40"></a>

## Graphics and cockpit

### Original graphics

The port uses the PC game’s car models, dashboards, tracks and textures. The default settings retain the original headlights, street lamp halos, tunnel lighting, car shadows, reflections, fog and wet road effects. Some trees are flat, and low-resolution textures remain visible at close range.

### Changes on Quest

- The cockpit view follows head movement and rotation. The driver’s arms are hidden.
- The map, speed, gear, race position, time, damage and warnings appear to the right of the steering wheel.
- The cockpit mirrors are slightly tinted and share one rear camera. The view updates every other frame, even in traffic. The camera stays fixed relative to the car when the driver leans.
- The default draw distance is twice that of the PC version. Cars and scenery use their most detailed original models. Distant fences and foliage can still shimmer.
- **Rounded details** defaults to **Soft**. It smooths wheels, lamp lenses, side mirrors, exhaust tips, steering wheels and police sirens. Body panels keep their original geometry. Select **Off** for the original wheels and trim.
- At night, the projected headlight texture fades at the edges of the beam. The PC game applies it to entire sections of road at once.
- Sun shafts are enabled by default. Circular lens flare is disabled. Both effects are adjustable in [display settings](#display-settings).
- Menus, results and replays appear on a flat screen in the headset. The [replay editor](quest/README.md#results-and-replays) uses the right controller as a pointer.

## Install

1. Enable developer mode on your Quest and authorize USB debugging. Install the [APK you built](quest/README.md#build-on-linux) with `adb install -r build/quest/NFS5-VR.apk`.
2. Open **NFS5 VR** on the headset. Choose an import source from the table below.
3. Create or select a driver. Choose **Single Player → Quick Race** for a first drive. Sit comfortably, look straight ahead and press **X** to center the view.

| What you have | What to select in the launcher |
| --- | --- |
| A PC installation or mounted CD | **Installed game** → the folder containing `GameData` and `FEData` |
| An installed game in a ZIP | **ISO, BIN or ZIP** → the ZIP |
| A CD image | **ISO, BIN or ZIP** → the ISO or the BIN from a single-track BIN/CUE pair. Extract RAR files first. |
| Game files on another computer | **Transfer over Wi-Fi** |

A disc can fill in missing files such as chapter movies. Importing the PC installation again by folder, ZIP or Wi-Fi keeps those extra files. Saves are stored separately. If the headset has no file picker, follow the [USB import instructions](quest/README.md#install-and-drive).

On later launches, valid data and no pending update take you straight into VR. The launcher closes when the game starts. To import more files or check for updates manually, [open the launcher directly](quest/README.md#open-the-launcher). Release builds also check automatically. See [APK updates](quest/README.md#apk-updates) for signing and version requirements.

## Touch controls

| Control | In menus | On the road |
| --- | --- | --- |
| Left stick | Move selection | Steer |
| Right stick up/down | Scroll the open drop-down or the list under the pointer. Hold to repeat. | — |
| Right trigger | Point and click, including on the on-screen keyboard | Accelerate |
| Left trigger | Open Options | Brake |
| A | Confirm | Handbrake |
| B | Back or skip the Evolution intro | Headlights |
| X | Recenter the panel | Recenter the driving position |
| Y | Start the selected event when Race is enabled | Return the car to the track |
| Left / right grip | Previous / next tab or [actions on a selected part](quest/README.md#parts) | Shift down / up |
| Right stick click | — | Horn |
| Left Menu button | Quit prompt | Pause / resume |

New drivers start with an automatic gearbox. To swap two driving actions, select both gold entries in **Options → Controllers**. **B** cancels the first selection. Menu controls stay fixed.

In the **Evolution** garage, **Sell** fills in an asking price for the selected car. Choose **OK** to list it or **Cancel** to keep it off the market. You still decide whether to accept a buyer’s offer.

**Photo mode** opens from the pause menu on a flat screen. Use the sticks to move and look, **A** to save a picture and **B** or **Menu** to return to the pause menu. See [photo controls](quest/README.md#photo-mode).

## Display settings

Open **Options → Graphics** to adjust the display. The Quest guide covers [scenery and lighting](quest/README.md#graphics) and [instruments and mirrors](quest/README.md#driving-from-the-cockpit).

| Setting | What it changes |
| --- | --- |
| Screen size | Defaults to **2064 × 2208 per eye** on Quest 3 and **1832 × 1920** on Quest 3S. On Quest 2, **native** uses the OpenXR recommendation. On Quest 3 and 3S, the recommended size is marked **XR** when it differs from native. Other sizes are listed in pixels. |
| Refresh rate | **Auto** by default. Available rates come from OpenXR. The headset controls the actual display rate. |
| Advanced settings → FPS counter | Shows how many frames the game sends to the headset each second. In the cockpit it appears beside the timer. Off by default. |
| Advanced settings → Lens flare | Adds bright circles across the view when you look towards the sun. Off by default. |
| Enhancements → More... → More... → Rounded details | On page 3 under **Surfaces**, select **Off** for the original car geometry. |
| Enhancements → Atmosphere and effects → Light shafts | Adjusts the rays of sunlight visible through trees and at tunnel exits. Defaults to **Medium**. |
| Enhancements → Defaults | Restores the Quest preset, including Soft rounded details, original lighting and MSAA off. |

### Performance on Quest 2

These are suggested starting settings for Quest 2. They have not been tested on that headset. In **Options → Graphics**, select **72 Hz** if available, leave **Screen size** at **native** and enable **Advanced settings → FPS counter**.

Under **Graphics → Enhancements**, try the following settings.

| Setting | Start with | What changes |
| --- | --- | --- |
| Surfaces → Rounded details (page 3) | Off | Keeps the original car geometry. Check this setting if you used an earlier build. |
| Image → Draw distance | Off (original) | Restores the PC viewing distance. Distant scenery appears later. |
| Image → Anti-aliasing (MSAA) | Off | This is the default. Try 2x if fences and road edges shimmer and the frame rate stays steady. |
| Atmosphere and effects → Light shafts | Off | Removes the rays through trees. The sun and headlights remain visible. |

Leave **Light and shadows → HDR and tone mapping** and **Sun shadows** off. Either option makes the game render each eye separately.

Compare the same section of track with the same number of opponents. If FPS still drops when driving alone, select the smallest **Screen size**. It uses 80% of the recommended width and height per eye. On Quest 3 or 3S, try **XR** before the smallest size.

If the frame rate holds at the selected refresh rate, raise one setting at a time. **Enhancements → Defaults** restores the Quest graphics preset. Screen size and refresh rate are separate. These settings leave the driving physics unchanged.

## Driving physics

The Quest build uses the PC game’s timing. The clock runs at 128 Hz, cars move and rotate at 64 Hz, and input, engine and tyre forces update at 32 Hz. When rendering outpaces the simulation, the renderer interpolates poses between ticks.

| Area | What changed in this fork |
| --- | --- |
| Steering | The Touch stick sets the steering request directly. Digital controls retain the original steering ramp. Replays use the input mode recorded with each sample. |
| Transmission | The automatic gearbox reads the speed saved by the last ground or collision update. The original rounding points govern shift thresholds and gear selection. |
| Engine | Boost and low-speed coasting retain intermediate precision until the same points as the PC routines. |
| Braking | Cars with the ABS flag use the original clamp and pulse logic. Handbrake, traction control and AI rules stay separate. The standard race setup leaves ABS off. |
| Tyres and suspension | Wheel rotation keeps its signed phase in reverse. The suspension samples that same phase on the next road probe. |
| Impacts | Wall scrapes, solid objects and the reset speed check use the stored speed. A solid hit caps the rebound before applying the original post-impact damping. |

**Verification.** We compared the Rust simulation with C routines generated by `nfs-pu-port` from a local PC executable. Across 103,200 input states using 86 simulation files, the checked outputs matched, including the cases with 70,465 car contacts and 35,934 collision impulses. These are individual physics steps. They do not establish identical results for every full race or game revision. See [what was tested](quest/README.md#physics-comparison).

This build advertises **sim=19**. It reads car and part tables regardless of filename case. Online peers and the replay verification server need a matching simulation version. Older recordings can follow a different path after a physics correction.

## Build and test

Follow the [Linux build guide](quest/README.md#build-on-linux) for the Android toolchain and OpenXR loader. From the repository root, run

```sh
sh quest/build.sh
adb install -r build/quest/NFS5-VR.apk
```

For performance reports, include the headset, track, car, camera, grid size, resolution and refresh rate. The [race trace guide](quest/README.md#recording-a-full-quest-race) explains how to capture a CSV and compare frame times.

- [Quest setup, verification and renderer notes](quest/README.md)
- [PC game data](docs/en/game-data.md) and [upstream engine build instructions](docs/en/building.md)
- [Contributing](CONTRIBUTING.md)

## Credits and licence

Thanks to the [OpenUnleashed team](https://github.com/Second-Boot/Open-Unleashed) for the engine and to the authors of `nfs-pu-port` for the reference toolchain. The project is distributed under [GPL-3.0-or-later](LICENSE). Third-party components retain their own licences.

This project is independent of Electronic Arts, Eden Games and Porsche AG. All trademarks belong to their respective owners.

<details>
<summary>Upstream acknowledgements and third-party assets</summary>

- Verok's community patch 1.0.6 informed several engine fixes.
- AMD FidelityFX Super Resolution 3 uses [wgpu-ffx](https://github.com/cwfitzgerald/wgpu-ffx) under the MIT licence. The DirectX Shader Compiler licences are in `licenses/dxc`.
- [Roboto](https://github.com/googlefonts/roboto-classic), [Archivo](https://github.com/Omnibus-Type/Archivo), [Montserrat](https://github.com/JulietaUla/Montserrat) and [IBM Plex Mono](https://github.com/IBM/plex) use the SIL Open Font License 1.1.
- The `tools/hd-textures` upscaling models include 4x-PBRify (CC0) and 4xTextures_GTAV_rgt-s by **Philip Hofmann** (CC BY 4.0).

</details>
