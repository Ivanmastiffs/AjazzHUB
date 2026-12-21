//! Notification-area (system tray) icon.
//!
//! Tray callbacks run outside the UI thread, so they only post a [`TrayCommand`]
//! and wake the UI; the app applies the command in `App::logic`, which eframe
//! also runs while the window is hidden.

use anyhow::Result;
use eframe::egui;
use hub_i18n::tr;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Request coming from the tray icon or its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Show,
    Quit,
}

/// Keeps the tray icon alive; dropping it removes the icon.
pub struct Tray {
    _icon: TrayIcon,
    open: MenuItem,
    quit: MenuItem,
    pub commands: Receiver<TrayCommand>,
}

impl Tray {
    /// Creates the icon. Must run on the UI thread after the event loop exists.
    pub fn create(ctx: &egui::Context) -> Result<Self> {
        let open = MenuItem::new(tr("Apri AJAZZ HUB", "Open AJAZZ HUB"), true, None);
        let quit = MenuItem::new(tr("Esci", "Quit"), true, None);
        let menu = Menu::new();
        menu.append_items(&[&open, &PredefinedMenuItem::separator(), &quit])?;

        let size = 32;
        let tray_icon = TrayIconBuilder::new()
            .with_tooltip(hub_core::APP_NAME)
            .with_icon(Icon::from_rgba(
                crate::brand::app_icon_rgba(size),
                size,
                size,
            )?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;

        let (tx, rx) = channel();
        install_handlers(ctx.clone(), tx, open.id().clone(), quit.id().clone());
        Ok(Self {
            _icon: tray_icon,
            open,
            quit,
            commands: rx,
        })
    }

    /// The menu in the interface language (after a change of language).
    pub fn retranslate(&self) {
        self.open.set_text(tr("Apri AJAZZ HUB", "Open AJAZZ HUB"));
        self.quit.set_text(tr("Esci", "Quit"));
    }
}

fn install_handlers(ctx: egui::Context, tx: Sender<TrayCommand>, open: MenuId, quit: MenuId) {
    let post = move |cmd: TrayCommand, ctx: &egui::Context, tx: &Sender<TrayCommand>| {
        if tx.send(cmd).is_ok() {
            ctx.request_repaint();
        }
    };

    let (menu_ctx, menu_tx) = (ctx.clone(), tx.clone());
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if event.id == open {
            post(TrayCommand::Show, &menu_ctx, &menu_tx);
        } else if event.id == quit {
            post(TrayCommand::Quit, &menu_ctx, &menu_tx);
        }
    })));

    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        let show = matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            }
        );
        if show {
            post(TrayCommand::Show, &ctx, &tx);
        }
    }));
}
