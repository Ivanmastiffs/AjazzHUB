<p align="center">
  <img src="docs/banner.png" alt="Cygnus: one app for all your devices" width="100%">
</p>

Every maker wants its own program running in the background. Cygnus aims to be the only one you need: a **universal hub** for keyboards, mice, audio mixers, headsets and macro pads, whatever the brand. It is a native Windows app, fast and light, with no account, and it works offline.

Today it supports devices from **AJAZZ, TC-Helicon, Logitech and Elgato**. The list grows with every release, and [you can help it grow](CONTRIBUTING.md).

> **Independent project.** Cygnus is not affiliated with, endorsed or supported by the makers of these devices.
> Their names, product names and product photographs belong to their respective owners.
> See [Trademarks and images](#trademarks-and-images).

[Italiano](#italiano)

<p align="center">
  <img src="docs/screenshots/home.png" alt="Home: the connected devices" width="100%">
</p>
<p align="center">
  <img src="docs/screenshots/keyboard.png" alt="Keyboard: keys and layers" width="49%">
  <img src="docs/screenshots/lighting.png" alt="Keyboard: lighting" width="49%">
</p>
<p align="center">
  <img src="docs/screenshots/mouse.png" alt="Mouse: buttons and profiles" width="49%">
  <img src="docs/screenshots/mixer.png" alt="GoXLR Mini: mixer" width="49%">
</p>
<p align="center">
  <img src="docs/screenshots/streamdeck.png" alt="Stream Deck: keys and actions" width="49%">
  <img src="docs/screenshots/headset.png" alt="Headset: volumes and microphone" width="49%">
</p>

<p align="center"><sub>The real interface, with simulated devices and example settings.</sub></p>

## Why I made it

It started with my AJAZZ keyboard and mouse. I liked them, but not their software: for me the official apps were hard to use, ugly and full of bugs. So I made my own app: fast, clean, every change applied immediately, and nothing in the way between you and your device.

Then came a mixer, a headset and a Stream Deck, each with its own program. The same idea works for all of them. Cygnus is an attempt at one hub for every device on the desk, built in the open with the help of the people who own them.

---

## Features

**For every device**

- **One home screen.** It shows only what is connected, with the battery level where the device reports it. A connected device that Cygnus does not know yet has a button to request it.
- **Changes apply immediately.** There is no "Apply" button.
- **The device itself is the interface.** Point at a key or a button in the picture to see its name and what it does; click it to change it.
- **Tray and autostart.** Cygnus can start with Windows and stay in the notification area. It warns you when a battery runs low.
- **Updates.** At every start it looks for a new version and installs it with one click. It also tells you about new firmware, where the maker offers a check (currently the AJ179 PRO and the GoXLR Mini), and never installs it.
- **Italian and English** interface; light, dark and OLED themes.

**By type of device**

- **Keyboards:** key remapping, macros, lighting effects, onboard profiles. On the AK820 Pro also the Fn layer, per-key colours, music rhythm, clock sync and images on the display.
- **Mice:** DPI levels, polling rate, buttons, macros, onboard profiles and sleep time. On the MX Vertical: button actions, gestures, a quick actions window, a setup for each program, pointer and wheel, switching between computers.
- **Audio mixers:** volumes, routing, microphone, lighting and profiles, without the maker's app.
- **Headsets:** headset and microphone volume, microphone test, battery.
- **Macro pads:** drag actions onto the keys, with pages, folders, profiles and Stream Deck plugins.

## Supported devices

| Device | USB cable | 2.4 GHz receiver | Bluetooth | State |
|---|---|---|---|---|
| **AJAZZ AK820 Pro** (keyboard) | ✅ | ✅ | ✅ status only | Tested |
| **AJAZZ AJ179 PRO** (mouse) | ✅ | ✅ | ✅ status only | Tested; the receiver needs more testing |
| **AJAZZ AK33 RGB** (keyboard) | ✅ | not tested | not tested | Keys, lighting, macros and onboard profiles; macros not tested on hardware yet |
| **TC-Helicon GoXLR Mini** (audio mixer) | ✅ | — | — | New, still being tested |
| **Logitech G435 LIGHTSPEED** (headset) | — | ✅ | ✅ | New, still being tested, above all over Bluetooth |
| **Logitech MX Vertical** (mouse) | not tested | ✅ Unifying | not tested | New: settings and button actions tested on a real one, gestures not yet |
| **Logitech K120** (keyboard) | ✅ | — | — | Shown only: it has nothing to configure |
| **Elgato Stream Deck Mini** (macro pad) | ✅ | — | — | New, its keys not tested on a real one yet |
| **Other Elgato Stream Decks** (MK.2, XL, Neo, +, + XL, Studio, Pedal, modules) | to be tested | — | — | Written from the documentation, never tried on a real one |

The MX Vertical keeps no button actions of its own: they work while Cygnus is open, also in the tray, and while Logi Options+ is closed, since only one program at a time can drive the mouse.

For the GoXLR Mini, Cygnus downloads and installs TC-Helicon's driver when it is missing; Windows asks for your permission. A Stream Deck plugin is a program of its own: install only those you trust.

Is your device missing? [Open an issue](../../issues) or see [CONTRIBUTING.md](CONTRIBUTING.md). Adding a device, of any brand, is the main way to help.

## Download

Download **Cygnus-Setup** from the [Releases](../../releases) page and run it. The installer needs no administrator rights: it installs for the current user only.

Windows SmartScreen may warn you because the installer is not code-signed: click *More info → Run anyway*.

Cygnus then updates itself.

## Building from source

Requirements: Windows 10/11 and Rust **1.95** or newer.

```powershell
git clone <repository-url>
cd <repository-folder>
cargo run --release -p app --bin cygnus
```

Checks:

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets --release
cargo test --workspace --release
```

Build the installer (`target\installer\Cygnus-Setup-<version>.exe`):

```powershell
powershell -ExecutionPolicy Bypass -File installer\build-installer.ps1
```

## Project layout

| Crate | Purpose |
|---|---|
| `hid` | HID device enumeration and I/O on Windows |
| `protocol` | Report encoders and decoders, one module per device family |
| `goxlr` | GoXLR Mini mixer, based on GoXLR Utility |
| `device` | Device registry (VID/PID/interface → model and connection), catalogue of devices not supported yet, and links |
| `config` | User settings, macros and profiles, saved locally |
| `imaging` | Image processing for device displays |
| `i18n` | Italian/English texts |
| `common` | Shared types |
| `app` | The egui app (`cygnus`) and its installer (`cygnus-setup`) |

## Privacy

Cygnus has no telemetry and no account. Settings are stored on your PC.

"Request support" opens a page on GitHub in your browser, already filled in with the model and its USB data, without serial numbers: nothing is sent until you submit it there.

The only network requests Cygnus makes by itself are the update checks, which you can turn off in Settings → Updates:

- GitHub (`api.github.com`) is asked for the latest release of this repository, and the setup is downloaded from GitHub when you press Update;
- for the AJ179 PRO, its manufacturer's server (`api2.rongyuan.tech`, the one the official app uses) is asked for the latest firmware. The request contains only the model number;
- with a GoXLR Mini connected, the GoXLR Utility server (`utility.frostycoolslug.com`) is asked for its list of the latest firmware and, when the TC-Helicon driver is missing, for the driver's setup.

With a Stream Deck, opening its Plugins page also reads the public plugin catalogue of the OpenAction project (`openactionapi.github.io`); a plugin is downloaded from its author's page only when you press Install. A plugin is a program of its own and may use the network as it likes: install only those you trust.

As with any internet request, these servers see your IP address.

## Trademarks and images

Cygnus is an independent, community project. It is **not affiliated with, endorsed, sponsored or supported by** AJAZZ, TC-Helicon, Logitech, Elgato or any other maker of the devices it works with.

**AJAZZ**, **TC-Helicon**, **GoXLR**, **Logitech**, **LIGHTSPEED**, **MX Vertical**, **K120**, **Elgato**, **Stream Deck**, the other product names and the **product photographs** shown in the app and in this repository are the **property of their respective owners**. They are used only to identify the devices the software works with. The project claims no ownership of them, and the open-source licence below does **not** cover them. [NOTICE](NOTICE) lists them with their sources.

The drawing of the GoXLR Mini, and the way the device is controlled, come from [GoXLR Utility](https://github.com/GoXLR-on-Linux/goxlr-utility) (MIT License, © Craig McLure, Nathan Adams), which is not affiliated with this project either.

If you represent one of the owners and want any material changed or removed, please open an issue.

## License

The source code is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Third-party trademarks and images are excluded (see above).

The software is provided "as is", without warranty. Changing device settings is at your own risk.

---

## Italiano

Ogni produttore vuole il proprio programma sempre aperto. **Cygnus** vuole essere l'unico che ti serve: un **hub universale** per tastiere, mouse, mixer audio, cuffie e macro pad, di qualunque marca. È un'app nativa per Windows, veloce e leggera, senza account, e funziona anche senza internet.

Oggi supporta periferiche **AJAZZ, TC-Helicon, Logitech ed Elgato**, e l'elenco cresce a ogni versione.

### Perché l'ho fatta

Tutto è partito dalla mia tastiera e dal mio mouse AJAZZ. Mi piacevano, ma il loro software no: per me le app ufficiali erano scomode, brutte e piene di bug. Così ho fatto la mia: veloce, pulita, con ogni modifica applicata subito.

Poi sono arrivati un mixer, delle cuffie e uno Stream Deck, ognuno con il suo programma. La stessa idea vale per tutti. Cygnus prova a essere un solo hub per tutto quello che hai sulla scrivania, costruito insieme a chi quelle periferiche le possiede.

### Periferiche supportate

- **AJAZZ AK820 Pro** e **AJ179 PRO**: provate con cavo e ricevitore 2.4 GHz; il ricevitore del mouse va provato ancora. In Bluetooth si vede solo lo stato.
- **AJAZZ AK33 RGB**: con il cavo; le macro non sono ancora state provate su una tastiera vera.
- **TC-Helicon GoXLR Mini**: volumi, luci, instradamento, microfono e profili. È una parte nuova, ancora in prova. Se il driver manca, Cygnus lo scarica e lo installa; Windows chiede il permesso.
- **Logitech G435 LIGHTSPEED**: volumi, prova del microfono e batteria. È una parte nuova, ancora in prova.
- **Logitech MX Vertical**: azioni dei tasti, gesti, azioni rapide, impostazioni per ogni programma, puntatore, rotella e cambio di computer. È una parte nuova: con il ricevitore Unifying le impostazioni e le azioni dei tasti sono provate, i gesti non ancora; cavo e Bluetooth sono da provare. Funziona con Cygnus aperto, anche ridotto a icona, e con Logi Options+ chiuso.
- **Logitech K120**: si vede soltanto, perché non ha funzioni da configurare.
- **Elgato Stream Deck Mini**: tasti, pagine, cartelle, profili e plugin; i tasti non sono ancora stati provati su un dispositivo vero. Gli altri modelli seguono la documentazione e sono tutti da provare.

Un plugin è un programma: installa solo quelli di cui ti fidi.

Vuoi aggiungere la tua periferica, di qualunque marca? Leggi [CONTRIBUTING.md](CONTRIBUTING.md).

### Come si installa

Scarica **Cygnus-Setup** dalla pagina [Releases](../../releases) e aprilo: non servono permessi di amministratore. Gli aggiornamenti successivi si installano con un clic; il controllo automatico si può disattivare in Impostazioni → Aggiornamenti.

### Progetto indipendente

Cygnus **non è affiliato, approvato, sponsorizzato o supportato dai produttori** delle periferiche. Marchi, nomi e fotografie dei prodotti sono **di proprietà dei rispettivi titolari**: sono usati solo per identificare le periferiche compatibili e non sono coperti dalla licenza del codice.
