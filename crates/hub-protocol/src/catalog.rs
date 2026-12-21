//! Command catalogue: what each command does and how far it is verified.
//!
//! The level decides what the write policy (in `hub-device`) allows:
//! only [`Verification::sendable_by_default`] commands may reach the hardware
//! once the user enables hardware writes; the rest need an explicit,
//! per-command opt-in, and [`Verification::Unknown`] / [`Verification::Forbidden`]
//! can never be sent.

use crate::frame::op;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verification {
    /// Confirmed on the user's own keyboard (recorded after a successful test).
    ConfirmedLocally,
    /// Confirmed on the same hardware family by third parties, consistent sources.
    ExternalHardware,
    /// Sources disagree on part of the payload; we picked one variant.
    Conflicting,
    /// Only from static analysis of the vendor app.
    ExternalStatic,
    /// Recorded from the original app on the user's keyboard, not yet sent
    /// by AJAZZ HUB.
    CapturedFromApp,
    /// Payload layout not known: encoders exist for research only.
    Unknown,
    /// Must never be sent (firmware, bootloader, factory reset).
    Forbidden,
}

impl Verification {
    pub fn sendable_by_default(self) -> bool {
        matches!(
            self,
            Verification::ConfirmedLocally | Verification::ExternalHardware
        )
    }

    pub fn may_be_opted_in(self) -> bool {
        matches!(
            self,
            Verification::Conflicting
                | Verification::ExternalStatic
                | Verification::CapturedFromApp
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Verification::ConfirmedLocally => "confermato su questa tastiera",
            Verification::ExternalHardware => "verificato su hardware da terzi",
            Verification::Conflicting => "fonti discordanti",
            Verification::ExternalStatic => "solo analisi statica",
            Verification::CapturedFromApp => "catturato dall'app originale, non ancora provato",
            Verification::Unknown => "formato sconosciuto",
            Verification::Forbidden => "vietato",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    /// Stable identifier used in settings (opt-ins, local confirmations).
    pub id: &'static str,
    pub op: u8,
    pub name: &'static str,
    pub verification: Verification,
    pub notes: &'static str,
}

pub const SESSION: CommandSpec = CommandSpec {
    id: "session",
    op: op::START,
    name: "Sessione START / COMMIT / FINISH",
    verification: Verification::ExternalHardware,
    notes: "FINISH senza COMMIT restituisce FF e blocca la tastiera ~2 s (due fonti).",
};
pub const LIGHTING: CommandSpec = CommandSpec {
    id: "lighting",
    op: op::LIGHTING,
    name: "Modalità luce on-board (04 13)",
    verification: Verification::ConfirmedLocally,
    notes: "Confermato il 2026-12-08 su 0C45:8009 FW 1.14 (USB) con Statica verde, luminosità 4:             ACK 01, luce fissa del colore giusto. Risolte le discordanze: terminatore AA 55             (non 55 AA) e Statica non rimappata su Respiro. Velocità, direzione e le altre             modalità usano lo stesso blocco ma non sono ancora state osservate.",
};
pub const CUSTOM_MODE: CommandSpec = CommandSpec {
    id: "custom-mode",
    op: op::LIGHTING,
    name: "Selezione modalità per-tasto (04 13, mode 80)",
    verification: Verification::ConfirmedLocally,
    notes: "Confermato il 2026-12-08 su 0C45:8009 FW 1.14 (6 invii, ACK 01);             prima su 0C45:800A ANSI da ak820pro-modder.",
};
pub const RGB_BANK: CommandSpec = CommandSpec {
    id: "rgb-bank",
    op: op::RGB_BANK,
    name: "Colori per tasto (04 23)",
    verification: Verification::ConfirmedLocally,
    notes: "576 B: [idx, R, G, B] a idx*4, AA 55 finale. Confermato il 2026-12-08 su             0C45:8009 FW 1.14: mappa ANSI verificata riga per riga (81 tasti, nessun errore);             indici identici a light_index di rgb-keyboard.xml dell'app V1.0.0.5.",
};
pub const CLOCK: CommandSpec = CommandSpec {
    id: "clock",
    op: op::CLOCK,
    name: "Orologio del display (04 28)",
    verification: Verification::ConfirmedLocally,
    notes: "Confermato il 2026-12-08 su 0C45:8009 FW 1.14 (USB): tutti gli ACK 01 alla \
            prima lettura, data e ora corrette sul display. Formato concordante tra le fonti.",
};
pub const SLEEP: CommandSpec = CommandSpec {
    id: "sleep",
    op: op::SYSTEM,
    name: "Timer di sospensione (04 17)",
    verification: Verification::ConfirmedLocally,
    notes: "Confermato il 2026-12-08 su 0C45:8009 FW 1.14: codice 0/1/2/3 al byte 6             (ak820-center), resto del blocco a zero. 1 minuto → luci spente in Bluetooth;             blocco Win, ALT+TAB e digitazione invariati. Il byte 8 (ak820pro-modder) viene             accettato ma non ha effetto. La sospensione agisce solo senza cavo.",
};
pub const KEYMAP: CommandSpec = CommandSpec {
    id: "keymap",
    op: op::KEYMAP_BASE,
    name: "Keymap livello base / Fn (04 11, 04 27)",
    verification: Verification::ConfirmedLocally,
    notes: "Ricostruito da Ghidra su V1.0.0.5. Livello base confermato il 2026-12-09 su             0C45:8009 FW 1.14 (USB): CapsLock→Esc e Home→Stamp (02 00 46) attivi, tutti gli             altri tasti a pagina 0 funzionano come da serigrafia (pagina 0 = default del             firmware), ripristino senza effetti collaterali. Manopola non influenzata.             Livello Fn (04 27) catturato dall'app originale il 2026-12-09: stesso formato             (Fn+J → A = 02 00 04 00 allo slot 62, livello vuoto = funzioni Fn di fabbrica);             confermato da AJAZZ HUB lo stesso giorno, funzioni Fn di fabbrica intatte.",
};
pub const MACROS: CommandSpec = CommandSpec {
    id: "macros",
    op: op::MACRO_DATA,
    name: "Macro (04 19 + 04 15)",
    verification: Verification::ConfirmedLocally,
    notes: "Formato catturato dall'app originale V1.0.0.5 il 2026-12-09 (proxy hid.dll su una             copia di DeviceDriver.exe) e confermato su 0C45:8009 FW 1.14: macro «X» inviata da             AJAZZ HUB byte per byte identica, F12 → macro 0 «una volta» scrive una sola x.             Nessun START/FINISH; intestazione di 8 B con il numero di record; pause come record             0x50. Riempimento «blocchi interi + 1» visto su una sola dimensione [IPOTESI per             macro più lunghe]. Mouse (0x90/0x10) non catturato.",
};
pub const TFT: CommandSpec = CommandSpec {
    id: "tft",
    op: op::TFT_UPLOAD,
    name: "Upload display TFT (04 72 + 0xFF68)",
    verification: Verification::ConfirmedLocally,
    notes: "Confermato il 2026-12-08 su 0C45:8009 FW 1.14. Immagine statica (9 chunk)             con orientamento e colori corretti, persistente dopo lo spegnimento. Animazione             di 4 fotogrammi da 500 ms (33 chunk) con ritmo corretto: vale l'header di             ak820-center [N, ritardi dei primi N-1 fotogrammi in unità da 2 ms, 00, FF…].             Ogni chunk confermato da 01 5A 02.",
};
pub const RGB_STREAM: CommandSpec = CommandSpec {
    id: "rgb-stream",
    op: op::RGB_STREAM,
    name: "Frame per-tasto in streaming (04 20)",
    verification: Verification::ConfirmedLocally,
    notes: "Confermato il 2026-12-09 su 0C45:8009 FW 1.14: 96 fotogrammi accettati su 96, \
            colonna rossa che scorre su fondo blu [VERIFICATO dall'utente]. \
            Catturato dall'app originale V1.0.0.5 il 2026-12-09 (Real-time Lighting e Music): \
            prima «LED Off» (04 13), poi per ogni fotogramma 04 20 con 8 blocchi, 8 blocchi da \
            16 record [led, R, G, B] (81 tasti in ordine di layout, poi zeri), 04 02. Nessun \
            START/FINISH; lo stato di 04 20 e 04 02 viene letto subito (IOCTL_HID_GET_FEATURE, \
            visto con il proxy esteso a DeviceIoControl), i blocchi no. Circa 52 ms tra i \
            fotogrammi. Senza quelle letture la tastiera mostra solo il primo fotogramma \
            (due prove, 2026-12-09).",
};
pub const RGB_READ: CommandSpec = CommandSpec {
    id: "rgb-read",
    op: op::RGB_READ,
    name: "Lettura colori per tasto (04 F5)",
    verification: Verification::Unknown,
    notes: "Fonti in contrasto (riviste il 2026-12-08). ak820-center: tabella [id, R, G, B]             ma codice che legge terne RGB spostate di un byte, nessun START/FINISH, pacchetti             a zero inviati tra una lettura e l'altra, nessun test registrato. ak820pro-modder:             «the firmware has no bank read-back». Lo stato mostrato resta quello applicato da             AJAZZ HUB.",
};
pub const DONGLE: CommandSpec = CommandSpec {
    id: "dongle-24g",
    op: 0,
    name: "Comandi via ricevitore 2.4 GHz (33 B)",
    verification: Verification::ConfirmedLocally,
    notes: "AJAZZ HUB invia luci on-board (0x05), colori per tasto (0x05 modo personalizzato \
            + 21 frame 0x14 col banco USB da 576 B tagliato a 28 B, idx 0..20, catturato e \
            confermato il 2026-12-10), orologio (0x0C), tasti del livello base (0x03, len 4, \
            idx = LED, dati = azione USB, un frame per tasto cambiato), tasti del livello Fn \
            (0x0D, stesso formato, catturato e confermato il 2026-12-11; il ripristino invia \
            il codice del tasto stesso, 02 00 <codice> 00) e macro (0x09, dati \
            senza padding a pezzi da 28 + frame di chiusura len 4 con AA 55; catturati il \
            2026-12-10) e ritmo musicale (0x0B, len 28: ritmo, sfondo, luminosità sfondo %, \
            18 livelli 0..6, un frame ogni 31 ms solo con audio in riproduzione; catturato il \
            2026-12-18 e confermato lo stesso giorno: barre visibili sulla tastiera): il resto richiede \
            il cavo USB. Catturato dall'app originale V1.0.0.5 il 2026-12-09 (MI_03, 0xFF60, 33 B): \
            [00][cmd][len][idx][dati 28][somma dei byte 1..31]. 0x05 luci = primi 16 byte \
            del blocco USB 04 13; 0x0C orologio = primi 14 byte del blocco 04 28 + AA 55; \
            0x02 all'apertura; 0x20 keep-alive ogni 15 s. Il ricevitore risponde con lo \
            stesso cmd e len, dati a zero, entro 7–172 ms. Batteria non ancora individuata. \
            Provati sulla tastiera il 2026-12-10 con hub-probe dongle: keep-alive, orologio e \
            luce Statica confermati dal ricevitore e a vista. 0x02 mai inviato.",
};

/// Every command in the catalogue, for the settings and diagnostics views.
pub const ALL: &[CommandSpec] = &[
    SESSION,
    LIGHTING,
    CUSTOM_MODE,
    RGB_BANK,
    CLOCK,
    SLEEP,
    KEYMAP,
    MACROS,
    TFT,
    RGB_STREAM,
    RGB_READ,
    DONGLE,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique() {
        for (i, a) in ALL.iter().enumerate() {
            assert!(ALL[i + 1..].iter().all(|b| b.id != a.id), "{}", a.id);
        }
    }

    #[test]
    fn unknown_commands_cannot_be_opted_in() {
        assert!(!Verification::Unknown.may_be_opted_in());
        assert!(!Verification::Unknown.sendable_by_default());
        assert!(!Verification::Forbidden.may_be_opted_in());
        assert!(Verification::Conflicting.may_be_opted_in());
        assert!(!Verification::Conflicting.sendable_by_default());
    }
}
