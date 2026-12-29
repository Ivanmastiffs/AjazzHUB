# Contributing to Cygnus

Thanks for helping! The most useful contribution is **support for another device**, of any maker. Fixes, translations and UI improvements are welcome too.

> Cygnus is an independent project, not affiliated with the makers of the devices. See [NOTICE](NOTICE).

## Ground rules

1. **Base every protocol detail on the maker's own software or documentation.** Work out commands, report layouts and timings by studying what the official app sends, unless the maker publishes the protocol: USB captures (Wireshark + USBPcap) or its own code. **Do not discover commands by trial and error on the device.** An unknown command can wipe settings or brick the firmware.
2. **Separate facts from guesses.** In code comments and pull requests, mark what was confirmed by a capture or by the official app, and what is still a hypothesis or untested.
3. **No firmware updates or flashing** code.
4. **Keep UI texts generic.** Write "periferica" / "device", not "tastiera" / "keyboard", in shared screens. Every text needs Italian and English (`tr("it", "en")`).
5. **Keep the UI minimal.** Changes apply automatically (`ui_kit::auto_apply`), so do not add "Apply" buttons.
6. **No personal data** in commits: no serial numbers, names or e-mail addresses in captures.

## Adding a device

1. **Identify it.** Write down VID/PID, HID interfaces, usage page/usage and report lengths for each connection (cable, 2.4 GHz receiver, Bluetooth).
2. **Protocol** in `crates/protocol`. Reuse an existing family if the device speaks the same protocol: `session.rs`/`ops` for the AK820 Pro family, `mouse.rs` for RongYuan PAN1080 mice, `dongle.rs` for 2.4 GHz receivers, `ak33.rs` for the AK33 RGB. Otherwise add a module. Cover encoders and decoders with unit tests built from real captured reports.
3. **Registry** in `crates/device/src/registry.rs`. Add the `Model` variant and a rule that maps VID/PID/interface to the model and connection. Add a test. If the device was in `catalog.rs` (known but not supported, from libratbag), its entry there names the libratbag driver to start from.
4. **Device folder** in `crates/app/src/devices/<maker>/<device>`, for example `ajazz/ak33_rgb`. For a keyboard or a mouse, `photo.rs` lists the key/button hotspots on the product photo and is added to `crates/app/src/configurator/mod.rs`; other devices draw their own pages: see `tc_helicon/goxlr_mini`, `logitech/g435`, `logitech/mx_vertical` and `elgato/stream_deck`. Put the pictures in `crates/app/assets/<maker>/<device>`, named after the colour (`black.jpg`, `white.jpg`), and list them in NOTICE, with where they come from. The symbol of a new maker goes in `crates/app/assets/<maker>/logo.png`, white on transparent and without its name, and in `crates/app/src/logo.rs`. Pictures used only while working on a device do not go in the repository.
5. **Firmware check** (optional). If the official app asks a server for the latest firmware, add the model to `installed_firmware` in `crates/app/src/app.rs` and its server to `updates.rs`. Only report new firmware, never install it.
6. **Pages.** Shared pages (Macro, Profiles, Device settings) keep the same sidebar position on every device.
7. **Check** before opening a pull request:

   ```powershell
   cargo fmt --all
   cargo clippy --workspace --all-targets --release   # no warnings
   cargo test --workspace --release
   ```

8. In the pull request, list **what you tested on real hardware** and on which connection.

## Releasing (maintainer)

Merged changes reach users only with a new release:

1. Raise `version` in `Cargo.toml`.
2. Run `installer\build-installer.ps1`.
3. Publish a GitHub release tagged `v<version>` with `Cygnus-Setup-<version>.exe` attached. Keep the tag and the name exactly like this: the app looks for them, in this repository only. If the repository is ever renamed again, installed copies stop updating.

## Reporting a bug or requesting a device

Open an issue with:
- device model and connection (cable / 2.4 GHz / Bluetooth)
- Cygnus version and Windows version
- what happened and what you expected
- for a new device: VID/PID (Device Manager → Details → Hardware IDs)

## License

By contributing you agree that your code is licensed under MIT OR Apache-2.0, like the rest of the project.
