//! GTK lives on one thread. Signal callbacks post commands and never borrow the
//! window state, even if GTK re-enters a callback in the middle of a redraw.
mod draw;
mod gtk;
mod palette;
mod prefs;
use self::{gtk::*, prefs::Preferences};
use crate::{
    desktop,
    locales::{system, tr, LANGS},
};
use std::{
    cell::RefCell,
    ffi::CStr,
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

type Key = &'static str;
thread_local! {static ACTIONS:RefCell<Vec<Key>>=const{RefCell::new(Vec::new())};}
fn post(cmd: Key) {
    ACTIONS.with(|a| a.borrow_mut().push(cmd))
}
unsafe extern "C" fn clicked(_: W, data: W) {
    post(*data.cast::<Key>())
}
unsafe extern "C" fn closing(_: W, _: W, _: W) -> i32 {
    post("close");
    1
}
unsafe extern "C" fn escape(_: W, e: W, _: W) -> i32 {
    let mut k = 0;
    if gdk_event_get_keyval(e, &mut k) != 0 && k == 0xff1b {
        post("cancel");
        return 1;
    }
    0
}
unsafe extern "C" fn popup(_: W, e: W, menu: W) -> i32 {
    let mut b = 0;
    if gdk_event_get_button(e, &mut b) != 0 && b == 3 {
        gtk_menu_popup_at_pointer(menu, e);
        return 1;
    }
    0
}
unsafe extern "C" fn tray_popup(_: W, _: u32, _: u32, menu: W) {
    gtk_menu_popup_at_pointer(menu, null_mut());
}
unsafe extern "C" fn wake(_: W) -> i32 {
    1
}
unsafe fn connect(w: W, signal: &'static CStr, key: &'static Key) {
    on(
        w,
        signal,
        clicked as *const _,
        std::ptr::from_ref(key).cast_mut().cast(),
    )
}
unsafe fn button(parent: W, action: &'static Key, id: &str, expand: bool) -> W {
    let w = add(
        parent,
        name(gtk_button_new_with_label(c"".as_ptr()), id),
        expand,
    );
    connect(w, c"clicked", action);
    w
}
unsafe fn wrap(l: W, max: i32) {
    gtk_label_set_line_wrap(l, 1);
    gtk_label_set_max_width_chars(l, max);
}
unsafe fn field_row(parent: W) -> (W, W) {
    let r = add(parent, row(10), false);
    let l = add(r, label("", "field"), false);
    wrap(l, 16);
    gtk_widget_set_size_request(l, 150, -1);
    (l, r)
}
unsafe fn field(parent: W) -> (W, W) {
    let (l, r) = field_row(parent);
    let w = add(r, gtk_combo_box_text_new(), true);
    gtk_widget_set_size_request(w, -1, 31);
    gtk_label_set_mnemonic_widget(l, w);
    (l, w)
}
unsafe fn switch(parent: W, active: bool) -> (W, W) {
    let l = add(parent, label("", "field"), true);
    wrap(l, 19);
    let w = add(parent, gtk_switch_new(), false);
    gtk_widget_set_valign(w, 3);
    gtk_label_set_mnemonic_widget(l, w);
    gtk_switch_set_active(w, active as i32);
    (l, w)
}
unsafe fn option(menu: W, active: bool) -> W {
    let item = gtk_check_menu_item_new_with_label(c"".as_ptr());
    gtk_check_menu_item_set_active(item, active as i32);
    gtk_menu_shell_append(menu, item);
    item
}
fn ui_language(code: &str) -> &'static str {
    LANGS
        .iter()
        .find(|x| x.0 == code)
        .map(|x| x.0)
        .unwrap_or_else(system)
}
unsafe fn selected(w: W) -> String {
    let idx = gtk_combo_box_get_active(w);
    LANGS
        .get((idx - 1) as usize)
        .map(|x| x.0)
        .unwrap_or("auto")
        .into()
}
unsafe fn populate(w: W, first: &str, active: &str) {
    gtk_combo_box_text_remove_all(w);
    gtk_combo_box_text_append_text(w, cs(first).as_ptr());
    for (_, s) in LANGS {
        gtk_combo_box_text_append_text(w, cs(s).as_ptr());
    }
    gtk_combo_box_set_active(
        w,
        LANGS
            .iter()
            .position(|x| x.0 == active)
            .map(|i| i as i32 + 1)
            .unwrap_or(0),
    );
}
fn summon_position((x, y): (i32, i32), area: &Rect, height: i32) -> (i32, i32) {
    let (mic_x, mic_y, diameter) = draw::BUTTONS[0];
    let gap = 14;
    let above = y - gap - mic_y - diameter;
    let below = y + gap - mic_y;
    let top = if above >= area.y || below + height > area.y + area.height {
        above
    } else {
        below
    };
    (x - mic_x - diameter / 2, top)
}

#[cfg(test)]
#[test]
fn summon_centers_mic_above_cursor_and_flips_near_top() {
    let area = Rect {
        x: -1920,
        y: 0,
        width: 1920,
        height: 1080,
    };
    let (mic_x, mic_y, diameter) = draw::BUTTONS[0];
    let (x, y) = summon_position((-960, 500), &area, 54);
    assert_eq!(x + mic_x + diameter / 2, -960);
    assert_eq!(y + mic_y + diameter + 14, 500);
    let (_, top) = summon_position((-960, 1), &area, 54);
    assert_eq!(top + mic_y, 15);
}

unsafe fn place(w: W, point: Option<(i32, i32)>) {
    let d = gdk_display_get_default();
    let mut m = match point {
        Some((x, y)) => gdk_display_get_monitor_at_point(d, x, y),
        None => gdk_display_get_primary_monitor(d),
    };
    if m.is_null() {
        m = gdk_display_get_monitor(d, 0);
    }
    if m.is_null() {
        return;
    }
    let mut rect = Rect::default();
    gdk_monitor_get_workarea(m, &mut rect);
    let (mut width, mut height) = (0, 0);
    gtk_window_get_size(w, &mut width, &mut height);
    let right = rect.x + rect.width - width.max(84);
    let bottom = rect.y + rect.height - height.max(54);
    let (x, y) = point
        .map(|point| summon_position(point, &rect, height.max(54)))
        .unwrap_or((right - 28, bottom - 32));
    gtk_window_move(w, x.min(right).max(rect.x), y.min(bottom).max(rect.y));
}
#[derive(PartialEq, Clone, Copy)]
enum Phase {
    Idle,
    Listening,
    Working,
    Cancelling,
}
struct App {
    main: W,
    floating: W,
    tray: W,
    status: W,
    shortcut: W,
    heading: W,
    caption: W,
    version: W,
    binding: (W, W),
    reset: W,
    triple: (W, W),
    startup_switch: (W, W),
    hide_switch: (W, W),
    triple_note: W,
    float_option: W,
    paste_option: W,
    options: W,
    quit_item: W,
    quit_mic: W,
    screen_gesture: bool,
    rebinding: Option<mpsc::Sender<desktop::Shortcut>>,
    trigger: W,
    cancel: W,
    mic: W,
    more: W,
    entry: W,
    copy: W,
    text: W,
    interface: (W, W),
    speech: (W, W),
    device: (W, W),
    menu: [(W, Key); 6],
    actions: [(W, Key); 2],
    devices: Vec<(String, String)>,
    cfg: Preferences,
    x11: bool,
    startup: bool,
    hotkey: bool,
    smoke: bool,
    hint: Key,
    phase: Phase,
    t0: Instant,
    elapsed: u64,
    stop: Arc<AtomicBool>,
    discard: Arc<AtomicBool>,
    target: u64,
    work: Option<mpsc::Receiver<Result<String, Key>>>,
    last: String,
    failed_save: bool,
}
impl App {
    unsafe fn new(smoke: bool) -> Self {
        let cfg = if smoke {
            Preferences::default()
        } else {
            Preferences::load()
        };
        let startup = !smoke && desktop::autostart_enabled();
        let x11 = desktop::x11();
        let css = gtk_css_provider_new();
        let theme = include_str!("ui/style.css");
        gtk_css_provider_load_from_data(
            css,
            theme.as_ptr().cast(),
            theme.len() as isize,
            null_mut(),
        );
        gtk_style_context_add_provider_for_screen(gdk_screen_get_default(), css, 600);
        g_object_unref(css);

        let main = name(gtk_window_new(0), "evoice");
        gtk_window_set_default_size(main, 534, 614);
        gtk_window_set_position(main, 1);
        gtk_window_set_icon_name(main, c"audio-input-microphone".as_ptr());
        on(main, c"delete-event", closing as *const _, null_mut());
        on(main, c"key-press-event", escape as *const _, null_mut());
        let outer = column(0);
        gtk_container_add(main, outer);

        // GTK manages moving the settings window from the title bar.
        let h = name(row(8), "top");
        gtk_window_set_titlebar(main, h);
        let heading = add(h, label("", "heading"), true);
        gtk_label_set_ellipsize(heading, 3);
        add(
            h,
            name(
                gtk_link_button_new_with_label(
                    c"https://t.me/evectum_updates".as_ptr(),
                    c"Telegram".as_ptr(),
                ),
                "telegram",
            ),
            false,
        );
        let options = add(h, name(gtk_menu_button_new(), "quiet"), false);
        markup(options, "•••");
        let menu_settings = gtk_menu_new();
        let float_option = option(menu_settings, cfg.floating);
        let paste_option = option(menu_settings, x11 && cfg.paste);
        let quit_item = gtk_menu_item_new_with_label(c"".as_ptr());
        gtk_menu_shell_append(menu_settings, quit_item);
        connect(quit_item, c"activate", &"quit");
        gtk_widget_show_all(menu_settings);
        gtk_menu_button_set_popup(options, menu_settings);
        let close = button(h, &"close", "quiet", false);
        gtk_widget_show_all(h);

        let scroller = add(outer, gtk_scrolled_window_new(null_mut(), null_mut()), true);
        gtk_scrolled_window_set_policy(scroller, 2, 1);
        let pane = column(7);
        gtk_container_add(scroller, pane);
        gtk_container_set_border_width(pane, 20);

        let strip = add(pane, name(row(8), "strip"), false);
        gtk_container_set_border_width(strip, 8);
        let status = add(strip, label("", "status"), true);
        wrap(status, 21);
        let trigger = button(strip, &"toggle", "primary", true);
        gtk_widget_set_size_request(trigger, -1, 38);
        let cancel = button(strip, &"cancel", "aux", false);
        let shortcut = add(pane, label("", "dim"), false);
        wrap(shortcut, 48);
        let caption = add(pane, label("", "section"), false);
        gtk_widget_set_margin_top(caption, 7);
        let device = field(pane);
        let interface = field(pane);
        let speech = field(pane);
        let (binding_label, binding_row) = field_row(pane);
        let combo = add(binding_row, gtk_combo_box_text_new(), true);
        for shortcut in desktop::Shortcut::ALL {
            gtk_combo_box_text_append_text(combo, cs(shortcut.label()).as_ptr());
        }
        gtk_label_set_mnemonic_widget(binding_label, combo);
        let binding = (binding_label, combo);
        let reset = button(binding_row, &"reset", "aux", false);
        gtk_widget_set_size_request(reset, 104, 34);

        let (triple_label, triple_row) = field_row(pane);
        let triple = (triple_label, button(triple_row, &"triple", "aux", true));
        gtk_widget_set_size_request(triple.1, -1, 34);
        let switches = add(pane, row(24), false);
        gtk_widget_set_margin_top(switches, 5);
        let startup_switch = switch(add(switches, row(8), true), startup);
        let hide_switch = switch(add(switches, row(8), true), x11 && cfg.hide_after);
        let triple_note = add(pane, label("", "dim"), false);
        gtk_label_set_xalign(triple_note, 0.84);
        wrap(triple_note, 50);

        let line = add(pane, row(10), false);
        let entry = add(line, label("", "section"), true);
        let copy = button(line, &"copy", "aux", false);
        gtk_widget_set_size_request(copy, 130, 33);
        let box_text = name(
            add(pane, gtk_scrolled_window_new(null_mut(), null_mut()), true),
            "transcript",
        );
        gtk_scrolled_window_set_policy(box_text, 2, 1);
        gtk_scrolled_window_set_min_content_height(box_text, 52);
        let text = gtk_text_view_new();
        gtk_text_view_set_editable(text, 0);
        gtk_text_view_set_cursor_visible(text, 0);
        gtk_text_view_set_wrap_mode(text, 3);
        gtk_container_add(box_text, text);
        add(pane, gtk_separator_new(0), false);
        let bottom = add(pane, row(8), false);
        gtk_widget_set_margin_top(bottom, 7);
        let version = add(bottom, label("", "version"), false);
        gtk_widget_set_size_request(version, 138, -1);
        let mark = add(bottom, logo(main), true);
        gtk_widget_set_halign(mark, 3);
        let save = button(bottom, &"save", "save", false);
        gtk_widget_set_size_request(save, 138, 38);
        let actions = [(close, "close"), (save, "save")];

        let (floating, mic, more, quit_mic) = palette::create();
        on(floating, c"delete-event", closing as *const _, null_mut());
        let pop = gtk_menu_new();
        let menu = [
            (&"toggle", "start"),
            (&"cancel", "cancel"),
            (&"settings", "settings"),
            (&"last", "lastShow"),
            (&"hide", "hide"),
            (&"quit", "quit"),
        ]
        .map(|(cmd, key)| {
            let item = gtk_menu_item_new_with_label(c"".as_ptr());
            gtk_menu_shell_append(pop, item);
            connect(item, c"activate", cmd);
            (item, key)
        });
        gtk_widget_show_all(pop);
        gtk_menu_button_set_popup(more, pop);
        on(mic, c"button-press-event", popup as *const _, pop);
        let tray = if x11 && !smoke {
            let icon = gtk_status_icon_new_from_icon_name(c"audio-input-microphone".as_ptr());
            connect(icon, c"activate", &"settings");
            on(icon, c"popup-menu", tray_popup as *const _, pop);
            icon
        } else {
            null_mut()
        };
        if let Ok(exe) = std::env::current_exe() {
            let image = exe.with_file_name("evoice.png");
            if image.is_file() {
                let path = cs(&image.to_string_lossy());
                gtk_window_set_icon_from_file(main, path.as_ptr(), null_mut());
                if !tray.is_null() {
                    gtk_status_icon_set_from_file(tray, path.as_ptr());
                }
            }
        }
        let mut devices = if smoke {
            Vec::new()
        } else {
            desktop::devices()
        };
        if !cfg.device.is_empty() && !devices.iter().any(|(id, _)| id == &cfg.device) {
            // An unplugged selected input must not silently switch to a different microphone.
            devices.push((cfg.device.clone(), format!("⚠  {}", cfg.device)));
        }
        let app = Self {
            main,
            floating,
            tray,
            status,
            shortcut,
            caption,
            trigger,
            cancel,
            mic,
            heading,
            version,
            binding,
            reset,
            triple,
            startup_switch,
            hide_switch,
            triple_note,
            float_option,
            paste_option,
            options,
            quit_item,
            quit_mic,
            screen_gesture: x11,
            rebinding: None,
            more,
            entry,
            copy,
            text,
            interface,
            speech,
            device,
            menu,
            actions,
            devices,
            cfg,
            x11,
            startup,
            hotkey: x11,
            smoke,
            hint: "ready",
            phase: Phase::Idle,
            t0: Instant::now(),
            elapsed: 0,
            stop: Arc::new(AtomicBool::new(false)),
            discard: Arc::new(AtomicBool::new(false)),
            target: 0,
            work: None,
            last: String::new(),
            failed_save: false,
        };
        app.translate();
        gtk_widget_show_all(main);
        gtk_widget_show_all(floating);
        if x11 {
            place(floating, None);
        }
        gtk_widget_set_visible(floating, app.cfg.floating as i32);
        app.refresh();
        app
    }
    fn t(&self, key: &str) -> &'static str {
        tr(ui_language(&self.cfg.language), key)
    }
    unsafe fn translate(&self) {
        gtk_window_set_title(
            self.main,
            cs(&format!("E-Voice · {}", self.t("settings"))).as_ptr(),
        );
        for (w, k) in [
            (self.heading, "settings"),
            (self.caption, "dictation"),
            (self.binding.0, "shortcut"),
            (self.triple.0, "triple"),
            (self.startup_switch.0, "startup"),
            (self.hide_switch.0, "hideAfter"),
            (self.triple_note, "tripleHint"),
            (self.interface.0, "interface"),
            (self.speech.0, "speech"),
            (self.device.0, "mic"),
            (self.entry, "last"),
        ] {
            update(w, self.t(k));
        }
        update(
            self.version,
            &format!("{} {}", self.t("version"), env!("CARGO_PKG_VERSION")),
        );
        for (w, k) in self.actions.into_iter().chain([
            (self.copy, "copy"),
            (self.cancel, "cancel"),
            (self.reset, "reset"),
        ]) {
            markup(w, self.t(k));
        }
        for (w, k) in self.menu.into_iter().chain([
            (self.float_option, "float"),
            (self.paste_option, "automaticPaste"),
            (self.quit_item, "quit"),
        ]) {
            gtk_menu_item_set_label(w, cs(self.t(k)).as_ptr());
        }
        gtk_combo_box_set_active(self.binding.1, self.cfg.shortcut as i32);
        populate(self.interface.1, self.t("system"), &self.cfg.language);
        populate(self.speech.1, self.t("auto"), &self.cfg.speech);
        gtk_combo_box_text_remove_all(self.device.1);
        gtk_combo_box_text_append_text(self.device.1, cs(self.t("default")).as_ptr());
        for (_, n) in &self.devices {
            gtk_combo_box_text_append_text(
                self.device.1,
                cs(&n.chars().take(29).collect::<String>()).as_ptr(),
            );
        }
        let choice = self
            .devices
            .iter()
            .position(|x| x.0 == self.cfg.device)
            .map(|k| k as i32 + 1)
            .unwrap_or(0);
        gtk_combo_box_set_active(self.device.1, choice);
        self.write_last();
        self.refresh();
    }
    unsafe fn write_last(&self) {
        let s = if self.last.is_empty() {
            self.t("noText")
        } else {
            &self.last
        };
        gtk_text_buffer_set_text(gtk_text_view_get_buffer(self.text), cs(s).as_ptr(), -1);
        gtk_widget_set_sensitive(self.copy, (!self.last.is_empty()) as i32);
    }
    unsafe fn refresh(&self) {
        let idle = self.phase == Phase::Idle;
        let recording = self.phase == Phase::Listening;
        let (msg, cmd, id) = match self.phase {
            Phase::Idle => (self.hint, "start", "primary"),
            Phase::Listening => ("recording", "stop", "stop"),
            _ => ("working", "working", "busy"),
        };
        let status = if recording {
            format!(
                "{}   {:02}:{:02}",
                self.t(msg),
                self.elapsed / 60,
                self.elapsed % 60
            )
        } else {
            self.t(msg).into()
        };
        update(self.status, &status);
        let help = if self.failed_save {
            self.t("saveError").to_owned()
        } else if !self.x11 {
            self.t("pasteHelp").to_owned()
        } else if !self.hotkey {
            format!(
                "{} · {}",
                self.t("shortcutError"),
                self.cfg.shortcut.label()
            )
        } else if !self.screen_gesture && self.cfg.triple {
            format!("⚠ {} · XInput2", self.t("triple"))
        } else {
            String::new()
        };
        update(self.shortcut, &help);
        gtk_widget_set_visible(self.shortcut, (!help.is_empty()) as i32);
        name(self.trigger, id);
        name(self.mic, id);
        markup(self.trigger, self.t(cmd));
        gtk_widget_queue_draw(self.mic);
        tip(self.mic, &status);
        tip(self.more, self.t("menu"));
        tip(self.options, self.t("menu"));
        tip(self.quit_mic, self.t("quit"));
        if !self.tray.is_null() {
            gtk_status_icon_set_tooltip_text(self.tray, cs(&status).as_ptr());
        }
        gtk_menu_item_set_label(self.menu[0].0, cs(self.t(cmd)).as_ptr());
        gtk_menu_item_set_label(
            self.menu[4].0,
            cs(self.t(if self.cfg.floating { "hide" } else { "showMic" })).as_ptr(),
        );
        for w in [self.trigger, self.mic, self.menu[0].0] {
            gtk_widget_set_sensitive(w, (idle || recording) as i32);
        }
        for w in [self.speech.1, self.device.1] {
            gtk_widget_set_sensitive(w, idle as i32);
        }
        for w in [self.cancel, self.menu[1].0] {
            gtk_widget_set_visible(w, (!idle) as i32);
            gtk_widget_set_sensitive(w, (self.phase != Phase::Cancelling) as i32);
        }
        let gesture = self.x11 && self.cfg.floating && self.screen_gesture;
        markup(
            self.triple.1,
            self.t(if self.cfg.triple && gesture {
                "disableTriple"
            } else {
                "enableTriple"
            }),
        );
        gtk_widget_set_sensitive(self.triple.1, gesture as i32);
        gtk_widget_set_sensitive(self.hide_switch.1, (gesture && self.cfg.triple) as i32);
        gtk_widget_set_visible(
            self.triple_note,
            (gesture && self.cfg.triple && self.cfg.hide_after) as i32,
        );
        gtk_widget_set_sensitive(self.paste_option, self.x11 as i32);
        for w in [self.binding.1, self.reset] {
            gtk_widget_set_sensitive(w, (idle && self.x11) as i32);
        }
    }
    unsafe fn poll_controls(&mut self) {
        let mut candidate = self.cfg.clone();
        candidate.language = selected(self.interface.1);
        candidate.speech = selected(self.speech.1);
        let d = gtk_combo_box_get_active(self.device.1) - 1;
        candidate.device = self
            .devices
            .get(d as usize)
            .map(|x| x.0.clone())
            .unwrap_or_default();
        candidate.floating = gtk_check_menu_item_get_active(self.float_option) != 0;
        if self.x11 {
            candidate.shortcut = desktop::Shortcut::ALL
                .get(gtk_combo_box_get_active(self.binding.1) as usize)
                .copied()
                .unwrap_or_default();
            candidate.hide_after = gtk_switch_get_active(self.hide_switch.1) != 0;
            candidate.paste = gtk_check_menu_item_get_active(self.paste_option) != 0;
        }
        let login = gtk_switch_get_active(self.startup_switch.1) != 0;
        if login != self.startup && !self.smoke {
            if desktop::set_autostart(login).is_ok() {
                self.startup = login;
                self.failed_save = false;
            } else {
                gtk_switch_set_active(self.startup_switch.1, self.startup as i32);
                self.failed_save = true;
            }
            self.refresh();
        }
        if candidate != self.cfg {
            let language_changed = candidate.language != self.cfg.language;
            let show_changed = candidate.floating != self.cfg.floating
                || candidate.hide_after != self.cfg.hide_after
                || candidate.triple != self.cfg.triple;
            if candidate.shortcut != self.cfg.shortcut {
                if let Some(tx) = &self.rebinding {
                    self.hotkey = tx.send(candidate.shortcut).is_ok();
                }
            }
            self.cfg = candidate;
            if !self.smoke {
                self.failed_save = self.cfg.save().is_err();
            }
            if show_changed {
                gtk_widget_set_visible(self.floating, self.cfg.floating as i32);
                if self.phase == Phase::Idle {
                    self.t0 = Instant::now();
                }
            }
            if language_changed {
                self.translate()
            } else {
                self.refresh()
            }
        }
    }
    unsafe fn copy(&self) -> bool {
        if self.last.is_empty() || self.smoke {
            return false;
        }
        let cb = gtk_clipboard_get(gdk_atom_intern_static_string(c"CLIPBOARD".as_ptr()));
        if cb.is_null() {
            return false;
        }
        gtk_clipboard_set_text(cb, cs(&self.last).as_ptr(), -1);
        // The X11 shortcut uses a separate connection. Commit the selection first.
        if self.x11 && self.cfg.paste {
            gdk_display_sync(gdk_display_get_default());
        }
        true
    }
    unsafe fn toggle(&mut self) {
        match self.phase {
            Phase::Listening => {
                self.phase = Phase::Working;
                self.stop.store(true, Ordering::Release);
            }
            Phase::Idle => {
                self.phase = Phase::Listening;
                self.target = if self.cfg.paste && self.x11 && gtk_window_is_active(self.main) == 0
                {
                    desktop::focus()
                } else {
                    0
                };
                self.t0 = Instant::now();
                self.elapsed = 0;
                if self.cfg.floating {
                    gtk_widget_show(self.floating);
                }
                self.stop = Arc::new(AtomicBool::new(false));
                self.discard = Arc::new(AtomicBool::new(false));
                let discard = self.discard.clone();
                let stop = self.stop.clone();
                let dev = self.cfg.device.clone();
                let lang = self.cfg.speech.clone();
                let (tx, rx) = mpsc::channel();
                self.work = Some(rx);
                let _ = thread::Builder::new()
                    .name("evoice-record".into())
                    .spawn(move || {
                        let result = desktop::record(stop, &dev)
                            .map_err(|_| "audioError")
                            .and_then(|samples| {
                                if samples.is_empty() || discard.load(Ordering::Acquire) {
                                    return Ok(String::new());
                                }
                                crate::transcribe(&samples, &lang).map_err(|_| "engineError")
                            });
                        let _ = tx.send(result);
                    });
            }
            _ => return,
        }
        self.refresh();
    }
    unsafe fn finish(&mut self, result: Result<String, Key>) {
        let cancelled = self.phase == Phase::Cancelling;
        self.work = None;
        self.phase = Phase::Idle;
        self.t0 = Instant::now();
        self.hint = if cancelled {
            "ready"
        } else {
            match result {
                Err(k) => k,
                Ok(text) if text.trim().is_empty() => "empty",
                Ok(text) => {
                    self.last = text;
                    self.write_last();
                    if !self.copy() {
                        "clipboardError"
                    } else if self.x11
                        && self.cfg.paste
                        && self.target != 0
                        && desktop::paste_if_focused(self.target)
                    {
                        "pasteSent"
                    } else {
                        "copied"
                    }
                }
            }
        };
        if !cancelled
            && (matches!(self.hint, "audioError" | "engineError" | "clipboardError")
                || self.cfg.paste && self.x11 && self.hint == "copied")
        {
            self.present_result();
        }
        self.refresh();
    }
    unsafe fn present_result(&self) {
        gtk_window_present(self.main);
        gtk_widget_grab_focus(self.text);
    }
    unsafe fn tick(&mut self) {
        if let Some(rx) = &self.work {
            match rx.try_recv() {
                Ok(result) => self.finish(result),
                Err(mpsc::TryRecvError::Disconnected) => self.finish(Err("engineError")),
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if self.phase == Phase::Listening {
            let elapsed = self.t0.elapsed().as_secs();
            if elapsed >= 300 {
                self.toggle();
            } else if self.elapsed != elapsed {
                self.elapsed = elapsed;
                self.refresh();
            }
        } else if self.phase == Phase::Idle
            && self.cfg.floating
            && self.x11
            && self.cfg.triple
            && self.screen_gesture
            && self.cfg.hide_after
            && self.t0.elapsed() > Duration::from_secs(10)
            && gtk_widget_get_visible(self.main) != 0
            && gtk_widget_get_visible(self.floating) != 0
        {
            gtk_widget_hide(self.floating);
        }
    }
    unsafe fn command(&mut self, key: Key) -> bool {
        match key {
            "toggle" => self.toggle(),
            "touch" if self.phase == Phase::Idle => self.t0 = Instant::now(),
            "reset" if self.x11 && self.phase == Phase::Idle => {
                if self.cfg.shortcut == desktop::Shortcut::default() {
                    if let Some(tx) = &self.rebinding {
                        self.hotkey = tx.send(self.cfg.shortcut).is_ok();
                    }
                }
                gtk_combo_box_set_active(self.binding.1, 0);
                self.poll_controls();
            }
            "triple" if self.x11 && self.screen_gesture && self.cfg.floating => {
                self.cfg.triple = !self.cfg.triple;
                if !self.smoke {
                    self.failed_save = self.cfg.save().is_err();
                }
                if self.phase == Phase::Idle {
                    self.t0 = Instant::now();
                }
                gtk_widget_show(self.floating);
                self.refresh();
            }
            "save" => {
                self.failed_save = !self.smoke && self.cfg.save().is_err();
                self.refresh();
                if !self.failed_save {
                    if self.cfg.floating {
                        return self.command("close");
                    }
                    gtk_window_iconify(self.main);
                }
            }
            "cancel" if self.phase != Phase::Idle => {
                self.discard.store(true, Ordering::Release);
                self.stop.store(true, Ordering::Release);
                self.phase = Phase::Cancelling;
                self.refresh();
            }
            "close" => {
                if self.cfg.floating {
                    gtk_widget_show(self.floating);
                    // Keep a taskbar entry when auto-hide may remove the last visible control.
                    if self.x11 && self.cfg.triple && self.cfg.hide_after {
                        gtk_window_iconify(self.main);
                    } else {
                        gtk_widget_hide(self.main);
                    }
                    if self.phase == Phase::Idle {
                        self.t0 = Instant::now();
                    }
                } else {
                    return false;
                }
            }
            "settings" | "last" => {
                if key == "last" {
                    self.present_result();
                } else {
                    gtk_window_present(self.main);
                }

                if self.phase == Phase::Idle {
                    self.t0 = Instant::now();
                }
            }
            "hide" => {
                if self.cfg.floating {
                    gtk_window_present(self.main);
                }
                gtk_check_menu_item_set_active(self.float_option, (!self.cfg.floating) as i32);
                self.poll_controls();
            }
            "quit" => return false,
            "copy" => {
                self.hint = if self.copy() {
                    "copied"
                } else {
                    "clipboardError"
                };
                self.refresh();
            }
            _ => (),
        }
        true
    }
    unsafe fn event_loop(&mut self) {
        let event = if self.x11 {
            let listener = desktop::start_events(self.cfg.shortcut);
            self.rebinding = Some(listener.binding);
            Some(listener.events)
        } else {
            None
        };
        let timer = g_timeout_add(50, wake, null_mut());
        'main: loop {
            g_main_context_iteration(null_mut(), 1);
            self.poll_controls();
            for cmd in ACTIONS.with(|q| std::mem::take(&mut *q.borrow_mut())) {
                if !self.command(cmd) {
                    break 'main;
                }
            }
            if let Some(rx) = &event {
                for e in rx.try_iter() {
                    match e {
                        desktop::Event::Registered { shortcut, triple } => {
                            self.hotkey = shortcut;
                            self.screen_gesture = triple;
                            if !triple && self.cfg.floating {
                                gtk_widget_show(self.floating);
                            }
                            self.refresh();
                        }
                        desktop::Event::Toggle => self.toggle(),
                        desktop::Event::Summon(x, y) if self.cfg.triple && self.cfg.floating => {
                            if self.phase == Phase::Idle {
                                self.t0 = Instant::now();
                            }
                            gtk_widget_show(self.floating);
                            let scale = gtk_widget_get_scale_factor(self.floating).max(1);
                            place(self.floating, Some((x / scale, y / scale)));
                        }
                        _ => (),
                    }
                }
            }
            self.tick();
        }
        g_source_remove(timer);
    }
    unsafe fn exercise(&mut self) -> bool {
        self.cfg.speech = "ro".into();
        self.translate();
        for (i, (code, _)) in LANGS.into_iter().enumerate() {
            gtk_combo_box_set_active(self.interface.1, i as i32 + 1);
            self.poll_controls();
            let title = CStr::from_ptr(gtk_label_get_text(self.interface.0));
            if self.cfg.language != code
                || title.to_bytes() != tr(code, "interface").as_bytes()
                || selected(self.speech.1) != "ro"
            {
                return false;
            }
        }
        self.cfg = Preferences::default();
        if let Ok(code) = std::env::var("EVOICE_SMOKE_LANG") {
            if LANGS.iter().any(|(lang, _)| *lang == code) {
                self.cfg.language = code;
            }
        }
        self.translate();
        if self.x11 {
            gtk_combo_box_set_active(self.binding.1, 1);
            self.poll_controls();
            if self.cfg.shortcut != desktop::Shortcut::CtrlShift {
                return false;
            }
            self.command("reset");
            if self.cfg.shortcut != desktop::Shortcut::CtrlAlt {
                return false;
            }
            self.hotkey = false;
            self.refresh();
            let warning = CStr::from_ptr(gtk_label_get_text(self.shortcut)).to_string_lossy();
            if !warning.contains(self.t("shortcutError"))
                || !warning.contains(self.cfg.shortcut.label())
                || gtk_widget_get_visible(self.shortcut) == 0
            {
                return false;
            }
            self.hotkey = true;
            self.command("triple");
            if self.cfg.triple {
                return false;
            }
            self.command("triple");
            self.t0 = Instant::now() - Duration::from_secs(11);
            self.tick();
            if gtk_widget_get_visible(self.floating) != 0 {
                return false;
            }
            self.command("touch");
            gtk_widget_show(self.floating);
        }
        for phase in [Phase::Listening, Phase::Working, Phase::Idle] {
            self.phase = phase;
            self.refresh();
        }
        let until = Instant::now() + Duration::from_millis(350);
        while Instant::now() < until {
            g_main_context_iteration(null_mut(), 0);
            thread::sleep(Duration::from_millis(2));
        }
        if let Ok(p) = std::env::var("EVOICE_SCREENSHOT") {
            let mic_path = format!("{}-mic.png", p.strip_suffix(".png").unwrap_or(&p));
            if !shot(self.main, &p) || !shot(self.floating, &mic_path) {
                return false;
            }
        }
        gtk_widget_get_visible(self.floating) != 0 && gtk_widget_get_visible(self.main) != 0
    }
    unsafe fn shutdown(self) {
        self.discard.store(true, Ordering::Release);
        self.stop.store(true, Ordering::Release);
        if let Some(rx) = self.work {
            // Give the capture worker time to stop parec and release the microphone.
            let _ = rx.recv_timeout(Duration::from_millis(300));
        }
        if !self.tray.is_null() {
            gtk_status_icon_set_visible(self.tray, 0);
            g_object_unref(self.tray);
        }
        gtk_widget_destroy(self.floating);
        gtk_widget_destroy(self.main);
    }
}

fn launch(smoke: bool) -> i32 {
    // GTK may only be used by the process main thread. Signal handlers merely
    // enqueue actions, leaving ownership of all widget pointers with App.
    unsafe {
        if gtk_init_check(null_mut(), null_mut()) == 0 {
            eprintln!("E-Voice: GTK display unavailable. Use --transcribe FILE [LANG] for offline dictation.");
            return 1;
        }
        let mut app = App::new(smoke);
        let result = if smoke {
            if app.exercise() {
                println!("UI_OK locales=21 selection=independent floating=visible");
                0
            } else {
                eprintln!("UI smoke test failed");
                1
            }
        } else {
            app.event_loop();
            0
        };
        app.shutdown();
        result
    }
}
pub fn run() -> i32 {
    launch(false)
}
pub fn smoke() -> i32 {
    launch(true)
}
