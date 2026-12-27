# Cygnus

A native Windows app for configuring AJAZZ keyboards and mice. It is fast, lightweight, needs no account and works offline.

Cygnus was called **AJAZZ HUB** up to version 1.0.9. Installed copies update to the new name on their own, and your settings and profiles are kept.

> **Unofficial project.** Cygnus is not affiliated with, endorsed or supported by AJAZZ.
> AJAZZ, product names and product photographs belong to their respective owners.
> See [Trademarks and images](#trademarks-and-images).

[Italiano](#italiano)

<p align="center">
  <img src="docs/screenshots/home.png" alt="Home: connected devices" width="100%">
</p>
<p align="center">
  <img src="docs/screenshots/keyboard.png" alt="Keyboard configurator" width="49%">
  <img src="docs/screenshots/mouse.png" alt="Mouse configurator" width="49%">
</p>

## Why I made it

I've always liked AJAZZ products. The keyboards and mice are well built, look great and cost a fair price. The software has always been the problem. For me the official apps were hard to use, ugly and full of bugs: settings that didn't stick, confusing screens, and features that only half worked.

So I decided to make my own. Cygnus is the app I wanted when I bought my AJAZZ devices: fast, clean, every change applied immediately, and nothing in the way between you and your device.

I'm sharing it so other AJAZZ owners can use it too and, with your help, add support for more devices.

---

## Features

- **Home with connected devices only.** The home screen shows the devices currently plugged in or paired. It shows battery level where the device reports it, and you can move between devices with the mouse wheel.
- **Changes apply immediately.** There is no "Apply" button: each change is sent to the device a moment after you make it.
- **Lighting.** Effects, colours and per-key lighting, plus a music rhythm mode.
- **Key remapping.** Remap keys and the Fn layer on a virtual keyboard drawn under the device photo.
- **Macros.** Record and edit macros, then assign them to keys or mouse buttons.
- **Profiles.** Use the device's onboard profiles, each with its own name. Export a profile to a file and import it on another PC.
- **Mouse.** Set DPI levels, polling rate, button mapping and sleep time.
- **Device settings.** Set sleep time and clock sync, and send images to the display on devices that have one.
- **Tray and autostart.** The app can start with Windows and stay in the notification area. It warns you when a battery runs low.
- **Updates.** At every start the app looks for a new version and installs it with one click. It also tells you when the manufacturer publishes new firmware for a connected device (where the manufacturer offers a check; currently the AJ179 PRO and the GoXLR Mini) and whether their drivers work. It never installs firmware. The one driver it installs is TC-Helicon's for the GoXLR Mini, when missing: Windows asks for your permission.
- **Italian and English** interface.

## Supported devices

| Device | USB cable | 2.4 GHz receiver | Bluetooth |
|---|---|---|---|
| AJAZZ AK820 Pro (keyboard) | ✅ | ✅ | ✅ |
| AJAZZ AJ179 PRO (mouse) | ✅ | ✅ (needs more testing) | status only |
| AJAZZ AK33 RGB (keyboard) | ✅ (keys, lighting, macros, onboard profiles; macros not tested on hardware yet) | not tested | not tested |
| TC-Helicon GoXLR Mini (audio mixer) | ✅ (new: mixer, lighting, routing, microphone and profiles, still being tested; the app downloads and installs the TC-Helicon driver when it is missing) | — | — |
| Logitech G435 LIGHTSPEED (headset) | — | ✅ (new, still being tested: volumes, microphone test, battery) | battery and volumes; needs more testing |
| Elgato Stream Deck Mini | ✅ (new, not tested on the real keys yet: keys, pages, folders, profiles, plugins) | — | — |
| Elgato Stream Deck, MK.2, XL, Neo, +, + XL, Studio, Pedal and modules | to be tested: written from the documentation, never tried on a real one | — | — |

Is your AJAZZ device missing? See [CONTRIBUTING.md](CONTRIBUTING.md). Adding a new device is the main way to help.

## Download

Download the setup file from the [Releases](../../releases) page and run it. The installer needs no administrator rights: it installs for the current user only.

From version 1.0.1 the app updates itself. If you have 1.0.0, install the latest setup once by hand; your settings are kept.

## Building from source

Requirements: Windows 10/11 and Rust **1.95** or newer.

```powershell
git clone <repository-url>
cd <repository-folder>
cargo run --release -p hub-app --bin cygnus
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
| `hub-hid` | HID device enumeration and I/O on Windows |
| `hub-protocol` | Report encoders and decoders, one module per device family |
| `hub-goxlr` | GoXLR Mini mixer, based on GoXLR Utility |
| `hub-device` | Device registry (VID/PID/interface → model and connection) and links |
| `hub-config` | User settings, macros and profiles, saved locally |
| `hub-imaging` | Image processing for device displays |
| `hub-i18n` | Italian/English texts |
| `hub-core` | Shared types |
| `hub-app` | The egui app (`cygnus`) and its installer (`cygnus-setup`) |

## Privacy

Cygnus has no telemetry and no account. Settings are stored on your PC.

The only network requests are the update checks, which you can turn off in Settings → Updates:

- GitHub (`api.github.com`) is asked for the latest release of this repository, and the setup is downloaded from GitHub when you press Update;
- the manufacturer's server (`api2.rongyuan.tech`, the one the official mouse app uses) is asked for the latest firmware. The request contains only the model number;
- with a GoXLR Mini connected, the GoXLR Utility server (`utility.frostycoolslug.com`) is asked for its list of the latest firmware and, when the TC-Helicon driver is missing, for the driver's setup.

With a Stream Deck, opening its Plugins page also reads the public plugin catalogue of the OpenAction project (`openactionapi.github.io`); a plugin is downloaded from its author's page only when you press Install. A plugin is a program of its own and may use the network as it likes: install only those you trust.

As with any internet request, these servers see your IP address.

## Trademarks and images

Cygnus is an independent, community project. It is **not affiliated with, endorsed, sponsored or supported by AJAZZ** or its parent company.

**AJAZZ**, product names (for example *AK820 Pro* and *AJ179 PRO*) and the **product photographs** shown in the app and in this repository are the **property of their respective owners**. They are used only to identify the devices the software works with. The project claims no ownership of them, and the open-source licence below does **not** cover them. See [NOTICE](NOTICE).

**GoXLR** and **TC-Helicon** are trademarks of their respective owners, and this project is not affiliated with them. The photos of the GoXLR Mini belong to TC-Helicon and are not covered by the licence below. The drawing of the mixer, and the way the device is controlled, come from [GoXLR Utility](https://github.com/GoXLR-on-Linux/goxlr-utility) (MIT License, © Craig McLure, Nathan Adams), which is not affiliated with this project either.

**Logitech**, **LIGHTSPEED**, **Elgato** and **Stream Deck** are trademarks of their respective owners, and this project is not affiliated with them. The photos of the G435 and of the Stream Deck Mini belong to their owners and are not covered by the licence below. See [NOTICE](NOTICE).

If you represent AJAZZ or another owner and want any material changed or removed, please open an issue.

## License

The source code is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Third-party trademarks and images are excluded (see above).

The software is provided "as is", without warranty. Changing device settings is at your own risk.

---

## Italiano

### Perché l'ho fatta

I prodotti AJAZZ mi sono sempre piaciuti: tastiere e mouse ben costruiti, belli e a un prezzo onesto. Il problema è sempre stato il software. Per me le app ufficiali erano scomode da usare, brutte e piene di bug. Così ho deciso di farla io: Cygnus è l'app che avrei voluto trovare quando ho comprato le mie periferiche AJAZZ. La condivido perché possa servire anche ad altri e perché, con l'aiuto della community, supporti sempre più periferiche.

### Cos'è
Fino alla versione 1.0.9 Cygnus si chiamava **AJAZZ HUB**. Le copie installate passano da sole al nuovo nome con l'aggiornamento, e impostazioni e profili restano.

**Cygnus** è un'app nativa per Windows per configurare tastiere e mouse AJAZZ: illuminazione, tasti, livello Fn, macro, profili, DPI, polling rate, sospensione, sincronizzazione dell'orologio e display. Le modifiche vengono applicate subito, senza tasto "Applica". L'app non ha bisogno di account e funziona anche senza internet. A ogni avvio controlla se ci sono nuove versioni e si aggiorna con un clic; il controllo si può disattivare in Impostazioni → Aggiornamenti.

**Progetto non ufficiale.** Cygnus è un progetto indipendente: **non è affiliato, approvato, sponsorizzato o supportato da AJAZZ**. AJAZZ, i nomi dei prodotti e le fotografie dei prodotti presenti nell'app e nel repository sono **di proprietà dei rispettivi titolari**. Sono usati solo per identificare le periferiche compatibili e non sono coperti dalla licenza del codice.

Dalla versione 1.0.7 l'app comanda anche il mixer **GoXLR Mini** di TC-Helicon: volumi, luci, instradamento, microfono e profili. È una parte nuova, ancora in fase di test. Se il driver TC-Helicon manca, l'app lo scarica e lo installa; Windows chiede il permesso.

Con la 1.0.9 si aggiungono le cuffie **Logitech G435 LIGHTSPEED** (volumi, prova del microfono, batteria) e **Elgato Stream Deck Mini** (tasti, pagine, cartelle, profili e plugin). Gli altri modelli di Stream Deck (MK.2, XL, Neo, +, + XL, Studio, Pedal e moduli) sono scritti seguendo la documentazione e sono da testare: nessuno è stato provato su un dispositivo vero. Sono parti nuove, ancora in fase di test: i tasti dello Stream Deck non sono ancora stati provati sul dispositivo vero. La pagina Plugin legge da internet il catalogo pubblico del progetto OpenAction e scarica un plugin, dalla pagina del suo autore, solo quando premi Installa. Un plugin è un programma: installa solo quelli di cui ti fidi. Logitech, Elgato e Stream Deck sono marchi dei rispettivi proprietari e il progetto non è affiliato con loro.

Vuoi aggiungere la tua periferica AJAZZ? Leggi [CONTRIBUTING.md](CONTRIBUTING.md).
