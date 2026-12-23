# Select Fire for PengVIn

Choose semi-auto, full-auto, or (for supported weapons) three-round burst. Fire modes are remembered separately for the active character and identifiable weapon instance. A weapon-wheel badge and ammunition-HUD badge show the selected mode. The mod includes selector clicks recorded for the project.

## Compatibility

- Linux x86-64, PengVIn 0.3.1 with its native mod loader.
- Tested with game build 1.0.2.1.

## Install

Download and extract a **binary release** containing `install.sh` and the `select-fire` folder. Close the game, then run:

```sh
./install.sh /path/to/PengVIn/mods
```

Alternatively, copy the `select-fire` folder into the launcher's configured mods directory. Enable Select Fire in the launcher if it is disabled, and restart the game. The mod stores its settings and remembered modes in PengVIn's persistent mod data directory. Existing settings in the old install folder are migrated on first launch.

To uninstall, close the game and remove the `select-fire` folder from the mods directory. Saved mode data can be removed separately from `.pengvin/data/select-fire` under that mods directory.

## Controls

- Controller: tap D-pad right with a supported weapon equipped, on foot or as a passenger. In the weapon wheel, highlight a supported weapon and tap D-pad right. A pending sticky-bomb detonation takes priority. Holding D-pad right continues to open character switching.
- Keyboard: tap **T** with a supported weapon equipped or highlighted in the weapon wheel. Modified shortcuts such as Alt+T are passed to the game.
- Mode choice while browsing a vehicle trunk is intentionally unavailable: the game does not reliably expose the highlighted stored weapon instance to the mod. Take the weapon out and change it outside the trunk.
- Burst caps a held trigger at three rounds; releasing it early can fire fewer than three.

## Settings

After the first launch, edit `.pengvin/data/select-fire/select-fire.ini` under your mods directory, then restart PengVIn. A copy of the default settings is included in the package for reference. `keyboard_key` accepts a single letter or digit. `click_volume` is 0–100, with 35 as the default. Under `[weapons]`, uncomment an entry and set it to `off`, `semi` (auto and semi), or `burst` (auto, semi, and burst). This overrides the default for every copy of that weapon model; individual selected modes remain separate where the game supplies a stable instance ID. Controller bindings are currently fixed.

Example: leave only the Duke with auto and semi enabled by setting its entry to `semi` and all other entries to `off`. Burst on additional guns is an optional gameplay setting, not a guarantee about a fictional weapon's real-world counterpart.

## Build from source

A Linux x86-64 toolchain, Python 3 and Pillow (`python3-pil` on Debian-based distributions) are required to build from source. The source was built and tested with Rust 1.100.1. The PengVIn mod ABI is included in `vendor/`; no PengVIn checkout is needed. The build generates the sized icons from six original designs. Players installing the prebuilt package do not need Python or Pillow.

```sh
cargo test --locked --offline
cargo build --release --locked --offline
cp target/release/libselect_fire.so package/select-fire/
```

The `package/` directory then contains the installable layout. The mod's assets are embedded in the library; keep the source assets when building.

## Current limitations

- Weapon selection and fire-mode changes in vehicle trunks are disabled until stored instances can be identified reliably. The wheel may take a moment to recognize a newly equipped gun.
- Appearance/heat HUD positioning is based on observed game state. Rare incidental events may cause an incorrect vertical shift.
- Compatibility and behavior on game or PengVIn versions other than those listed above have not been established.
- The controller binding is not yet configurable. Keyboard customization supports a single letter or digit, without modifiers.
- Tested with the offline PengVIn 0.3.1 build; compatibility with newer versions remains to be verified.

## Licensing and credits

The included PengVIn mod ABI is GPL-3.0-or-later; see `LICENSE`. Third-party notices for Kerosene, VISE and the DejaVu font used in the icon artwork are in `licenses/`. The weapon catalog and game-specific identifiers are used for compatibility. Selector audio was recorded for this project.
