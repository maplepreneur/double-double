//! Preferences window (GTK4 + libadwaita).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, CheckButton, Entry, Label, Orientation, ScrolledWindow, Switch,
    TextBuffer, TextView, WrapMode,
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
    focus_enabled: Switch,
    focus_status: Label,
    apps_buffer: TextBuffer,
    websites_buffer: TextBuffer,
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
        // Single-instance: tray may re-launch us — raise the existing window.
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        let existing: Vec<_> = app.windows();
        if let Some(win) = existing.into_iter().next() {
            win.present();
            return;
        }
        if let Err(e) = build_window(app, Arc::clone(&rt_for_activate)) {
            eprintln!("double-double: preferences UI failed: {e:#}");
            app.quit();
        }
    });

    // Do not pass CLI subcommands (e.g. "preferences") into GApplication — it treats
    // extra argv as files to open and aborts with "This application can not open files."
    let prog = std::env::args()
        .next()
        .unwrap_or_else(|| "double-double".into());
    let code = app.run_with_args(&[prog.as_str()]);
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
        .default_width(460)
        .default_height(720)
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

    // ── Focus ────────────────────────────────────────────────────────
    let focus_group = PreferencesGroup::new();
    focus_group.set_title("Focus");
    focus_group.set_description(Some(
        "Block selected apps and websites while caffeinated. Website blocking needs the browser extension (double-double install-focus).",
    ));

    let focus_enabled = Switch::new();
    focus_enabled.set_active(initial_config.focus.enabled);
    focus_enabled.set_valign(Align::Center);
    let focus_en_row = ActionRow::new();
    focus_en_row.set_title("Block distractions while caffeinated");
    focus_en_row.set_subtitle("Master switch — only active when keep-awake is on");
    focus_en_row.add_suffix(&focus_enabled);
    focus_en_row.set_activatable_widget(Some(&focus_enabled));
    focus_group.add(&focus_en_row);

    let focus_status = Label::new(Some(&focus_status_text(&initial_status)));
    focus_status.set_wrap(true);
    focus_status.set_xalign(0.0);
    focus_status.add_css_class("dim-label");
    let focus_st_row = ActionRow::new();
    focus_st_row.set_title("Focus status");
    focus_st_row.add_suffix(&focus_status);
    focus_group.add(&focus_st_row);

    let apps_buffer = TextBuffer::new(None);
    apps_buffer.set_text(&initial_config.focus.apps.join("\n"));
    let apps_view = TextView::with_buffer(&apps_buffer);
    apps_view.set_wrap_mode(WrapMode::WordChar);
    apps_view.set_monospace(true);
    apps_view.set_top_margin(6);
    apps_view.set_bottom_margin(6);
    apps_view.set_left_margin(8);
    apps_view.set_right_margin(8);
    let apps_scroll = ScrolledWindow::new();
    apps_scroll.set_min_content_height(88);
    apps_scroll.set_child(Some(&apps_view));
    apps_scroll.add_css_class("card");
    let apps_row = ActionRow::new();
    apps_row.set_title("Blocked apps");
    apps_row.set_subtitle("One process or desktop id per line (e.g. discord, steam)");
    let apps_wrap = GtkBox::new(Orientation::Vertical, 6);
    apps_wrap.set_hexpand(true);
    apps_wrap.append(&apps_scroll);
    apps_row.add_suffix(&apps_wrap);
    focus_group.add(&apps_row);

    let websites_buffer = TextBuffer::new(None);
    websites_buffer.set_text(&initial_config.focus.websites.join("\n"));
    let websites_view = TextView::with_buffer(&websites_buffer);
    websites_view.set_wrap_mode(WrapMode::WordChar);
    websites_view.set_monospace(true);
    websites_view.set_top_margin(6);
    websites_view.set_bottom_margin(6);
    websites_view.set_left_margin(8);
    websites_view.set_right_margin(8);
    let websites_scroll = ScrolledWindow::new();
    websites_scroll.set_min_content_height(88);
    websites_scroll.set_child(Some(&websites_view));
    websites_scroll.add_css_class("card");
    let websites_row = ActionRow::new();
    websites_row.set_title("Blocked websites");
    websites_row.set_subtitle("One hostname per line (e.g. reddit.com, youtube.com)");
    let websites_wrap = GtkBox::new(Orientation::Vertical, 6);
    websites_wrap.set_hexpand(true);
    websites_wrap.append(&websites_scroll);
    websites_row.add_suffix(&websites_wrap);
    focus_group.add(&websites_row);

    page.append(&focus_group);

    // ── Hotkeys ──────────────────────────────────────────────────────
    let hotkey_group = PreferencesGroup::new();
    hotkey_group.set_title("Hotkeys");
    hotkey_group.set_description(Some(
        "GNOME custom shortcuts. Toggle default: Super+Ctrl+I · Quick menu: Super+Shift+Ctrl+I",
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
        focus_enabled: focus_enabled.clone(),
        focus_status: focus_status.clone(),
        apps_buffer: apps_buffer.clone(),
        websites_buffer: websites_buffer.clone(),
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
            cfg.focus.enabled = u.focus_enabled.is_active();
            cfg.focus.apps = lines_from_buffer(&u.apps_buffer);
            cfg.focus.websites = lines_from_buffer(&u.websites_buffer);
            cfg.focus.normalize();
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
                    u.focus_status.set_text(&focus_status_text(&status));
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
            u.focus_status.set_text(&focus_status_text(&status));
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

fn focus_status_text(status: &Status) -> String {
    if status.focus_active {
        "Active — blocking distractions".into()
    } else if status.focus_enabled && status.enabled {
        "Armed — add apps or websites to block".into()
    } else if status.focus_enabled {
        "On — waiting for caffeinate".into()
    } else {
        "Off".into()
    }
}

fn lines_from_buffer(buf: &TextBuffer) -> Vec<String> {
    let (start, end) = buf.bounds();
    buf.text(&start, &end, false)
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}
