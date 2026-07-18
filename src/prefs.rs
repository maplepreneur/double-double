//! Preferences window (GTK4 + libadwaita).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, CheckButton, Entry, Label, Orientation, Switch,
};
use libadwaita::prelude::*;
use libadwaita::{ActionRow, Application, ApplicationWindow, HeaderBar, PreferencesGroup};
use tokio::runtime::Runtime;

use crate::config::{format_remaining, weekday_key, Config};
use crate::ipc::{AwakeMode, Client, Status};

const APP_ID: &str = "org.voxelnorth.DoubleDouble.Preferences";

struct UiState {
    rt: Arc<Runtime>,
    status_label: Label,
    schedule_enabled: Switch,
    start_entry: Entry,
    end_entry: Entry,
    day_checks: Vec<(chrono::Weekday, CheckButton)>,
    hotkey_enabled: Switch,
    hotkey_entry: Entry,
    quick_enabled: Switch,
    quick_entry: Entry,
    save_feedback: Label,
}

pub fn run() -> Result<()> {
    let rt = Arc::new(Runtime::new()?);
    rt.block_on(crate::app::ensure_daemon())?;

    let app = Application::builder().application_id(APP_ID).build();
    let rt_for_activate = Arc::clone(&rt);

    app.connect_activate(move |app| {
        if let Err(e) = build_window(app, Arc::clone(&rt_for_activate)) {
            eprintln!("double-double: preferences UI failed: {e:#}");
            app.quit();
        }
    });

    let code = app.run();
    if code != gtk4::glib::ExitCode::SUCCESS {
        anyhow::bail!("preferences exited with {code:?}");
    }
    Ok(())
}

fn build_window(app: &Application, rt: Arc<Runtime>) -> Result<()> {
    let (initial_status, initial_config) = rt.block_on(async {
        let client = Client::connect().await?;
        let status = client.get_status().await?;
        let config = client
            .get_config()
            .await
            .unwrap_or_else(|_| Config::default());
        Ok::<_, anyhow::Error>((status, config))
    })?;

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Double Double")
        .default_width(440)
        .default_height(580)
        .build();

    let header = HeaderBar::new();
    header.set_title_widget(Some(&Label::new(Some("Double Double"))));

    let content = GtkBox::new(Orientation::Vertical, 0);
    content.append(&header);

    let page = GtkBox::new(Orientation::Vertical, 18);
    page.set_margin_top(18);
    page.set_margin_bottom(18);
    page.set_margin_start(18);
    page.set_margin_end(18);

    // ── Status + timers ──────────────────────────────────────────────
    let status_group = PreferencesGroup::new();
    status_group.set_title("Keep awake");
    status_group.set_description(Some(
        "Prevent idle lock and sleep. Timers turn off automatically.",
    ));

    let status_label = Label::new(Some(&status_text(&initial_status)));
    status_label.set_wrap(true);
    status_label.set_xalign(0.0);
    status_label.add_css_class("dim-label");

    let status_row = ActionRow::new();
    status_row.set_title("Status");
    status_row.add_suffix(&status_label);
    status_group.add(&status_row);

    let timer_box = GtkBox::new(Orientation::Horizontal, 6);
    timer_box.set_halign(Align::Start);
    timer_box.add_css_class("linked");

    let timer_buttons: &[(&str, i64)] = &[
        ("Off", 0),
        ("∞", -1),
        ("15m", 15),
        ("30m", 30),
        ("1h", 60),
        ("2h", 120),
        ("4h", 240),
    ];

    for (label, minutes) in timer_buttons {
        let btn = Button::with_label(label);
        let minutes = *minutes;
        let rt = Arc::clone(&rt);
        let status_label = status_label.clone();
        btn.connect_clicked(move |_| {
            match rt.block_on(async {
                let client = Client::connect().await?;
                client.set_timer(minutes).await
            }) {
                Ok(status) => status_label.set_text(&status_text(&status)),
                Err(e) => status_label.set_text(&format!("Error: {e}")),
            }
        });
        timer_box.append(&btn);
    }

    let timer_row = ActionRow::new();
    timer_row.set_title("Timer");
    timer_row.set_subtitle("Quick stay-awake durations");
    // Put buttons below title via full-width suffix that wraps
    let timer_wrap = GtkBox::new(Orientation::Vertical, 6);
    timer_wrap.append(&timer_box);
    timer_row.add_suffix(&timer_wrap);
    status_group.add(&timer_row);

    page.append(&status_group);

    // ── Schedule ─────────────────────────────────────────────────────
    let schedule_group = PreferencesGroup::new();
    schedule_group.set_title("Schedule");
    schedule_group.set_description(Some(
        "Automatically keep awake during this window on selected days.",
    ));

    let schedule_enabled = Switch::new();
    schedule_enabled.set_active(initial_config.schedule.enabled);
    schedule_enabled.set_valign(Align::Center);
    let sched_row = ActionRow::new();
    sched_row.set_title("Enable schedule");
    sched_row.add_suffix(&schedule_enabled);
    sched_row.set_activatable_widget(Some(&schedule_enabled));
    schedule_group.add(&sched_row);

    let start_entry = Entry::new();
    start_entry.set_text(&initial_config.schedule.start);
    start_entry.set_placeholder_text(Some("09:00"));
    start_entry.set_max_width_chars(8);
    start_entry.set_valign(Align::Center);
    let start_row = ActionRow::new();
    start_row.set_title("Start");
    start_row.set_subtitle("Local time (24h, HH:MM)");
    start_row.add_suffix(&start_entry);
    schedule_group.add(&start_row);

    let end_entry = Entry::new();
    end_entry.set_text(&initial_config.schedule.end);
    end_entry.set_placeholder_text(Some("17:00"));
    end_entry.set_max_width_chars(8);
    end_entry.set_valign(Align::Center);
    let end_row = ActionRow::new();
    end_row.set_title("End");
    end_row.set_subtitle("May be earlier than start for overnight");
    end_row.add_suffix(&end_entry);
    schedule_group.add(&end_row);

    let days_box = GtkBox::new(Orientation::Horizontal, 8);
    days_box.set_halign(Align::Start);
    let day_defs = [
        (chrono::Weekday::Mon, "Mon"),
        (chrono::Weekday::Tue, "Tue"),
        (chrono::Weekday::Wed, "Wed"),
        (chrono::Weekday::Thu, "Thu"),
        (chrono::Weekday::Fri, "Fri"),
        (chrono::Weekday::Sat, "Sat"),
        (chrono::Weekday::Sun, "Sun"),
    ];
    let mut day_checks = Vec::new();
    let enabled_days = initial_config.schedule.days.clone();
    for (day, label) in day_defs {
        let check = CheckButton::with_label(label);
        let key = weekday_key(day);
        check.set_active(enabled_days.iter().any(|d| d.eq_ignore_ascii_case(key)));
        days_box.append(&check);
        day_checks.push((day, check));
    }
    let days_row = ActionRow::new();
    days_row.set_title("Days");
    days_row.add_suffix(&days_box);
    schedule_group.add(&days_row);

    page.append(&schedule_group);

    // ── Hotkeys ──────────────────────────────────────────────────────
    let hotkey_group = PreferencesGroup::new();
    hotkey_group.set_title("Hotkeys");
    hotkey_group.set_description(Some(
        "GNOME custom shortcuts. Toggle default: <Super><Control>i · Quick menu: <Super><Shift><Control>i",
    ));

    let hotkey_enabled = Switch::new();
    hotkey_enabled.set_active(initial_config.hotkey.enabled);
    hotkey_enabled.set_valign(Align::Center);
    let hk_en_row = ActionRow::new();
    hk_en_row.set_title("Toggle hotkey");
    hk_en_row.set_subtitle("Flip keep-awake on/off");
    hk_en_row.add_suffix(&hotkey_enabled);
    hk_en_row.set_activatable_widget(Some(&hotkey_enabled));
    hotkey_group.add(&hk_en_row);

    let hotkey_entry = Entry::new();
    hotkey_entry.set_text(&initial_config.hotkey.binding);
    hotkey_entry.set_placeholder_text(Some("<Super><Control>i"));
    hotkey_entry.set_hexpand(true);
    hotkey_entry.set_valign(Align::Center);
    let hk_row = ActionRow::new();
    hk_row.set_title("Toggle binding");
    hk_row.add_suffix(&hotkey_entry);
    hotkey_group.add(&hk_row);

    let quick_enabled = Switch::new();
    quick_enabled.set_active(initial_config.hotkey.quick_enabled);
    quick_enabled.set_valign(Align::Center);
    let qk_en_row = ActionRow::new();
    qk_en_row.set_title("Quick menu hotkey");
    qk_en_row.set_subtitle("Popup with timers, status, and countdown");
    qk_en_row.add_suffix(&quick_enabled);
    qk_en_row.set_activatable_widget(Some(&quick_enabled));
    hotkey_group.add(&qk_en_row);

    let quick_entry = Entry::new();
    quick_entry.set_text(&initial_config.hotkey.quick_binding);
    quick_entry.set_placeholder_text(Some("<Super><Shift><Control>i"));
    quick_entry.set_hexpand(true);
    quick_entry.set_valign(Align::Center);
    let qk_row = ActionRow::new();
    qk_row.set_title("Quick menu binding");
    qk_row.add_suffix(&quick_entry);
    hotkey_group.add(&qk_row);

    page.append(&hotkey_group);

    // ── Save ─────────────────────────────────────────────────────────
    let save_feedback = Label::new(None);
    save_feedback.set_xalign(0.0);
    save_feedback.add_css_class("dim-label");

    let save_btn = Button::with_label("Save settings");
    save_btn.add_css_class("suggested-action");
    save_btn.set_halign(Align::End);

    let actions = GtkBox::new(Orientation::Horizontal, 12);
    actions.set_halign(Align::Fill);
    actions.append(&save_feedback);
    let spacer = Label::new(None);
    spacer.set_hexpand(true);
    actions.append(&spacer);
    actions.append(&save_btn);
    page.append(&actions);

    let scrolled = gtk4::ScrolledWindow::new();
    scrolled.set_vexpand(true);
    scrolled.set_child(Some(&page));
    content.append(&scrolled);
    window.set_content(Some(&content));

    let ui = Rc::new(RefCell::new(UiState {
        rt: Arc::clone(&rt),
        status_label: status_label.clone(),
        schedule_enabled: schedule_enabled.clone(),
        start_entry: start_entry.clone(),
        end_entry: end_entry.clone(),
        day_checks,
        hotkey_enabled: hotkey_enabled.clone(),
        hotkey_entry: hotkey_entry.clone(),
        quick_enabled: quick_enabled.clone(),
        quick_entry: quick_entry.clone(),
        save_feedback: save_feedback.clone(),
    }));

    {
        let ui = Rc::clone(&ui);
        save_btn.connect_clicked(move |_| {
            let u = ui.borrow();
            let mut cfg = Config::default();
            cfg.schedule.enabled = u.schedule_enabled.is_active();
            cfg.schedule.start = u.start_entry.text().to_string();
            cfg.schedule.end = u.end_entry.text().to_string();
            cfg.schedule.days = u
                .day_checks
                .iter()
                .filter(|(_, c)| c.is_active())
                .map(|(d, _)| weekday_key(*d).to_string())
                .collect();
            cfg.hotkey.enabled = u.hotkey_enabled.is_active();
            cfg.hotkey.binding = u.hotkey_entry.text().to_string();
            cfg.hotkey.quick_enabled = u.quick_enabled.is_active();
            cfg.hotkey.quick_binding = u.quick_entry.text().to_string();

            match u.rt.block_on(async {
                let client = Client::connect().await?;
                client.set_config(&cfg).await?;
                client.get_status().await
            }) {
                Ok(status) => {
                    u.status_label.set_text(&status_text(&status));
                    u.save_feedback.set_text("Saved.");
                }
                Err(e) => {
                    u.save_feedback.set_text(&format!("Save failed: {e}"));
                }
            }
        });
    }

    let ui_refresh = Rc::clone(&ui);
    gtk4::glib::timeout_add_seconds_local(2, move || {
        let u = ui_refresh.borrow();
        if let Ok(status) = u.rt.block_on(async {
            let client = Client::connect().await?;
            client.get_status().await
        }) {
            u.status_label.set_text(&status_text(&status));
        }
        gtk4::glib::ControlFlow::Continue
    });

    window.present();
    Ok(())
}

fn status_text(status: &Status) -> String {
    match status.mode {
        AwakeMode::Off => format!("Off · {}", status.schedule_summary),
        AwakeMode::Manual => format!("On indefinitely · {}", status.schedule_summary),
        AwakeMode::Timer => {
            let left = status
                .remaining_secs
                .map(format_remaining)
                .unwrap_or_else(|| "?".into());
            format!("On — {left} left · {}", status.schedule_summary)
        }
        AwakeMode::Schedule => format!("On (schedule) · {}", status.schedule_summary),
    }
}
