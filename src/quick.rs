//! Quick action popup — Super+Shift+Ctrl+I (logo, status, countdown, timers).
//! Closes on Escape or when focus is lost (click away).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use gtk4::gdk::{self, Key, Texture};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, EventControllerFocus, EventControllerKey, Label, Orientation,
    Picture,
};
use libadwaita::prelude::*;
use libadwaita::{Application, ApplicationWindow};
use tokio::runtime::Runtime;

use crate::config::format_remaining;
use crate::ipc::{AwakeMode, Client, Status};

const APP_ID: &str = "org.voxelnorth.DoubleDouble.Quick";
const LOGO_ON_PNG: &[u8] = include_bytes!("../assets/cup-on-128.png");
const LOGO_OFF_PNG: &[u8] = include_bytes!("../assets/cup-off-128.png");

struct QuickUi {
    rt: Arc<Runtime>,
    logo: Picture,
    status: Label,
    countdown: Label,
}

pub fn run() -> Result<()> {
    let rt = Arc::new(Runtime::new()?);
    rt.block_on(crate::app::ensure_daemon())?;

    let app = Application::builder().application_id(APP_ID).build();
    let rt_activate = Arc::clone(&rt);

    app.connect_activate(move |app| {
        // Single-instance: if a window already exists, re-present it.
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        if let Err(e) = build_popup(app, Arc::clone(&rt_activate)) {
            eprintln!("double-double: quick menu failed: {e:#}");
            app.quit();
        }
    });

    // Strip CLI subcommands so GApplication does not treat them as files to open.
    let prog = std::env::args()
        .next()
        .unwrap_or_else(|| "double-double".into());
    let code = app.run_with_args(&[prog.as_str()]);
    if code != glib::ExitCode::SUCCESS {
        anyhow::bail!("quick menu exited with {code:?}");
    }
    Ok(())
}

fn build_popup(app: &Application, rt: Arc<Runtime>) -> Result<()> {
    let initial = rt.block_on(async {
        let client = Client::connect().await?;
        client.get_status().await
    })?;

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Double Double")
        .resizable(false)
        .decorated(false)
        .modal(true)
        .default_width(320)
        .build();

    // Floating card look
    window.add_css_class("quick-popup");
    if let Some(display) = gdk::Display::default() {
        let provider = gtk4::CssProvider::new();
        provider.load_from_data(
            r#"
            window.quick-popup {
                background: transparent;
            }
            .quick-card {
                background: alpha(@window_bg_color, 0.96);
                border-radius: 16px;
                border: 1px solid alpha(@borders, 0.6);
                padding: 20px 22px 16px 22px;
                box-shadow: 0 12px 40px alpha(black, 0.35);
            }
            .quick-title {
                font-weight: 700;
                font-size: 1.15em;
            }
            .quick-status {
                font-size: 1.05em;
            }
            .quick-countdown {
                font-size: 1.6em;
                font-weight: 700;
                font-feature-settings: "tnum";
            }
            .quick-hint {
                font-size: 0.85em;
                opacity: 0.65;
            }
            "#,
        );
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    let card = GtkBox::new(Orientation::Vertical, 12);
    card.set_halign(Align::Center);
    card.add_css_class("quick-card");

    let logo = Picture::new();
    logo.set_can_shrink(false);
    logo.set_content_fit(gtk4::ContentFit::Contain);
    logo.set_size_request(96, 96);
    logo.set_halign(Align::Center);
    set_logo(&logo, initial.enabled);

    let title = Label::new(Some("Double Double"));
    title.add_css_class("quick-title");
    title.set_halign(Align::Center);

    let status = Label::new(None);
    status.add_css_class("quick-status");
    status.set_halign(Align::Center);
    status.set_wrap(true);
    status.set_justify(gtk4::Justification::Center);

    let countdown = Label::new(None);
    countdown.add_css_class("quick-countdown");
    countdown.set_halign(Align::Center);
    countdown.set_selectable(false);

    apply_status_labels(&status, &countdown, &initial);

    // Timer actions
    let timers_row = GtkBox::new(Orientation::Horizontal, 6);
    timers_row.set_halign(Align::Center);
    timers_row.add_css_class("linked");

    let timer_specs: &[(&str, i64)] = &[
        ("15m", 15),
        ("30m", 30),
        ("1h", 60),
        ("2h", 120),
        ("4h", 240),
    ];

    let arm_dismiss = Rc::new(Cell::new(false));
    let ui = Rc::new(RefCell::new(QuickUi {
        rt: Arc::clone(&rt),
        logo: logo.clone(),
        status: status.clone(),
        countdown: countdown.clone(),
    }));

    for (label, minutes) in timer_specs {
        let btn = Button::with_label(label);
        btn.set_tooltip_text(Some(&format!("Caffeinate for {label}")));
        let ui_c = Rc::clone(&ui);
        let minutes = *minutes;
        let window_c = window.clone();
        btn.connect_clicked(move |_| {
            if let Err(e) = set_timer_and_refresh(&ui_c, minutes) {
                eprintln!("double-double: quick timer failed: {e:#}");
            }
            // Brief moment so the user sees the updated countdown, then close.
            let win = window_c.clone();
            glib::timeout_add_local_once(Duration::from_millis(280), move || {
                win.close();
            });
        });
        timers_row.append(&btn);
    }

    let actions_row = GtkBox::new(Orientation::Horizontal, 8);
    actions_row.set_halign(Align::Center);

    let forever_btn = Button::with_label("∞ Forever");
    forever_btn.set_tooltip_text(Some("Keep awake indefinitely"));
    {
        let ui_c = Rc::clone(&ui);
        let window_c = window.clone();
        forever_btn.connect_clicked(move |_| {
            let _ = set_timer_and_refresh(&ui_c, -1);
            let win = window_c.clone();
            glib::timeout_add_local_once(Duration::from_millis(280), move || {
                win.close();
            });
        });
    }

    let decaf_btn = Button::with_label("Decaf");
    decaf_btn.add_css_class("destructive-action");
    decaf_btn.set_tooltip_text(Some("Turn keep-awake off"));
    {
        let ui_c = Rc::clone(&ui);
        let window_c = window.clone();
        decaf_btn.connect_clicked(move |_| {
            let _ = set_timer_and_refresh(&ui_c, 0);
            let win = window_c.clone();
            glib::timeout_add_local_once(Duration::from_millis(280), move || {
                win.close();
            });
        });
    }

    actions_row.append(&forever_btn);
    actions_row.append(&decaf_btn);

    let hint = Label::new(Some("Esc or click away to close"));
    hint.add_css_class("quick-hint");
    hint.add_css_class("dim-label");
    hint.set_halign(Align::Center);

    card.append(&logo);
    card.append(&title);
    card.append(&status);
    card.append(&countdown);
    card.append(&timers_row);
    card.append(&actions_row);
    card.append(&hint);

    let outer = GtkBox::new(Orientation::Vertical, 0);
    outer.set_halign(Align::Center);
    outer.set_valign(Align::Center);
    outer.set_margin_top(8);
    outer.set_margin_bottom(8);
    outer.set_margin_start(8);
    outer.set_margin_end(8);
    outer.append(&card);
    window.set_content(Some(&outer));

    // Escape closes
    let key = EventControllerKey::new();
    {
        let window_c = window.clone();
        key.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == Key::Escape {
                window_c.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
    window.add_controller(key);

    // Click away / focus lost closes (armed after a short delay)
    let focus = EventControllerFocus::new();
    {
        let window_c = window.clone();
        let arm = Rc::clone(&arm_dismiss);
        focus.connect_leave(move |_| {
            if arm.get() {
                window_c.close();
            }
        });
    }
    window.add_controller(focus);

    // Also close when the window becomes inactive (covers click-away on some WMs)
    {
        let window_c = window.clone();
        let arm = Rc::clone(&arm_dismiss);
        window.connect_notify_local(Some("is-active"), move |win, _| {
            if arm.get() && !win.is_active() {
                window_c.close();
            }
        });
    }

    // Live countdown refresh while open
    {
        let ui_c = Rc::clone(&ui);
        glib::timeout_add_local(Duration::from_secs(1), move || {
            let u = ui_c.borrow();
            if let Ok(status) = u.rt.block_on(async {
                let client = Client::connect().await?;
                client.get_status().await
            }) {
                set_logo(&u.logo, status.enabled);
                apply_status_labels(&u.status, &u.countdown, &status);
            }
            glib::ControlFlow::Continue
        });
    }

    window.present();

    // Arm dismiss after the window has taken focus.
    {
        let arm = Rc::clone(&arm_dismiss);
        glib::timeout_add_local_once(Duration::from_millis(350), move || {
            arm.set(true);
        });
    }

    Ok(())
}

fn set_timer_and_refresh(ui: &Rc<RefCell<QuickUi>>, minutes: i64) -> Result<()> {
    let u = ui.borrow();
    let status = u.rt.block_on(async {
        let client = Client::connect().await?;
        client.set_timer(minutes).await
    })?;
    set_logo(&u.logo, status.enabled);
    apply_status_labels(&u.status, &u.countdown, &status);
    Ok(())
}

fn set_logo(picture: &Picture, enabled: bool) {
    let bytes = if enabled { LOGO_ON_PNG } else { LOGO_OFF_PNG };
    match Texture::from_bytes(&glib::Bytes::from_static(bytes)) {
        Ok(texture) => picture.set_paintable(Some(&texture)),
        Err(e) => eprintln!("double-double: logo load failed: {e}"),
    }
}

fn apply_status_labels(status_lbl: &Label, countdown_lbl: &Label, status: &Status) {
    match status.mode {
        AwakeMode::Off => {
            status_lbl.set_text("Decaf — idle lock allowed");
            countdown_lbl.set_text("—");
            countdown_lbl.set_opacity(0.45);
        }
        AwakeMode::Manual => {
            status_lbl.set_text("Caffeinated indefinitely");
            countdown_lbl.set_text("∞");
            countdown_lbl.set_opacity(1.0);
        }
        AwakeMode::Timer => {
            status_lbl.set_text("Caffeinated");
            let left = status
                .remaining_secs
                .map(format_remaining)
                .unwrap_or_else(|| "…".into());
            countdown_lbl.set_text(&format!("Decaf in {left}"));
            countdown_lbl.set_opacity(1.0);
        }
        AwakeMode::Schedule => {
            status_lbl.set_text(&format!("Caffeinated (schedule)\n{}", status.schedule_summary));
            countdown_lbl.set_text("Until schedule ends");
            countdown_lbl.set_opacity(1.0);
        }
    }
}
