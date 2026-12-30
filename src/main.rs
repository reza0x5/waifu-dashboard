#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod sensors;
mod stats;
mod waifu;
mod webview;

use std::collections::VecDeque;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Galley, Painter, Pos2, Rect, Sense,
    Shape, Stroke, StrokeKind, pos2, vec2,
};
use raw_window_handle::HasWindowHandle;

use sensors::{Battery, Level, PowerState, Sample};

// The same light palette as src/waifu/index.html, so both halves look like one app. The colours
// used for text are darker than their page versions: they have to be readable on white.
const BG_TOP: Color32 = Color32::from_rgb(234, 245, 255);
const BG_BOTTOM: Color32 = Color32::from_rgb(255, 225, 234);
const CARD: Color32 = Color32::WHITE;
const CARD_BORDER: Color32 = Color32::from_rgb(255, 196, 212);
const TRACK: Color32 = Color32::from_rgb(255, 225, 234);
const TEXT: Color32 = Color32::from_rgb(91, 42, 64);
const TEXT_DIM: Color32 = Color32::from_rgb(138, 74, 99);
const TEXT_MUTED: Color32 = Color32::from_rgb(162, 104, 126);
const PINK: Color32 = Color32::from_rgb(214, 69, 122);
const GREEN: Color32 = Color32::from_rgb(23, 128, 106);
const AMBER: Color32 = Color32::from_rgb(168, 100, 0);
const RED: Color32 = Color32::from_rgb(194, 38, 75);
const LAVENDER: Color32 = Color32::from_rgb(122, 85, 199);

const SIDEBAR_W: f32 = 360.0;
const CLOCK_H: f32 = 36.0;
const RETRY_H: f32 = 34.0;
const HISTORY_LEN: usize = 60;
const BOLD_NAME: &str = "mplus_bold";

static BOLD_FAMILY: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name(BOLD_NAME.into()));

fn bold(size: f32) -> FontId {
    FontId::new(size, BOLD_FAMILY.clone())
}

#[derive(Clone, Copy, PartialEq)]
enum SensorStatus {
    Active,
    Starting,
    Inactive,
}

struct App {
    session_start: Instant,
    battery: Battery,
    sample: Sample,
    last_ok: Option<Instant>,
    cpu_hist: VecDeque<f32>,
    gpu_hist: VecDeque<f32>,
    status: SensorStatus,
    launch: Option<Instant>,
    launch_error: Option<String>,
    last_poll: Instant,
    last_battery: Instant,
    waifu_url: Option<String>,
    waifu_error: Option<String>,
    panel: Option<webview::Panel>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let now = Instant::now();
        let (waifu_url, waifu_error) = match waifu::start() {
            Ok(url) => (Some(url), None),
            Err(err) => (None, Some(err)),
        };
        let mut app = Self {
            session_start: now,
            battery: Battery::unknown(),
            sample: Sample::default(),
            last_ok: None,
            cpu_hist: VecDeque::with_capacity(HISTORY_LEN),
            gpu_hist: VecDeque::with_capacity(HISTORY_LEN),
            status: SensorStatus::Inactive,
            launch: None,
            launch_error: None,
            last_poll: now - Duration::from_secs(1),
            last_battery: now - Duration::from_secs(1),
            waifu_url,
            waifu_error,
            panel: None,
        };
        app.open_panel(cc);
        app.startup();
        app
    }

    fn open_panel(&mut self, window: &impl HasWindowHandle) {
        let Some(url) = &self.waifu_url else { return };
        match webview::Panel::new(window, url) {
            Ok(panel) => {
                self.panel = Some(panel);
                self.waifu_error = None;
            }
            Err(err) => self.waifu_error = Some(err),
        }
    }

    fn startup(&mut self) {
        #[cfg(windows)]
        {
            bridge::keep_heartbeat();
            // Helper may already be running from an earlier launch.
            if let Some(sample) = sensors::read_fresh(&bridge::sensors_path(), sensors::now_ms())
                && sample.error.is_none()
            {
                self.apply_sample(sample);
                self.status = SensorStatus::Active;
                return;
            }
            self.launch_helper();
        }
        #[cfg(not(windows))]
        {
            self.battery = sensors::battery();
            let sample = sensors::linux_sample();
            self.apply_sample(sample);
            self.status = SensorStatus::Active;
        }
    }

    fn launch_helper(&mut self) {
        self.launch = Some(Instant::now());
        self.launch_error = None;
        self.sample.error = None;
        bridge::touch_heartbeat();
        match bridge::spawn_helper() {
            Ok(()) => self.status = SensorStatus::Starting,
            Err(err) => {
                self.launch_error = Some(err);
                self.status = SensorStatus::Inactive;
            }
        }
    }

    fn apply_sample(&mut self, sample: Sample) {
        if sample.error.is_none() {
            if let Some(t) = sample.cpu_temp {
                push_hist(&mut self.cpu_hist, t);
            }
            if let Some(t) = sample.gpu_temp {
                push_hist(&mut self.gpu_hist, t);
            }
            self.last_ok = Some(Instant::now());
        }
        self.sample = sample;
    }

    fn tick(&mut self, now: Instant) {
        #[cfg(windows)]
        {
            if now.duration_since(self.last_poll) >= Duration::from_millis(300) {
                self.last_poll = now;
                if let Some(sample) =
                    sensors::read_fresh(&bridge::sensors_path(), sensors::now_ms())
                    && sample.ts != self.sample.ts
                {
                    self.apply_sample(sample);
                }
            }
        }

        #[cfg(not(windows))]
        {
            if now.duration_since(self.last_poll) >= Duration::from_secs(1) {
                self.last_poll = now;
                let sample = sensors::linux_sample();
                self.apply_sample(sample);
            }
        }

        if now.duration_since(self.last_battery) >= Duration::from_secs(1) {
            self.last_battery = now;
            self.battery = sensors::battery();
        }

        let fresh = self
            .last_ok
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(2500));
        if fresh {
            self.status = SensorStatus::Active;
        } else if let Some(launch) = self.launch {
            // Kalau sudah pasti gagal (misalnya UAC ditolak), pesannya tampil sekarang juga.
            if self.launch_error.is_none()
                && now.duration_since(launch) < Duration::from_secs(12)
            {
                self.status = SensorStatus::Starting;
            } else {
                self.status = SensorStatus::Inactive;
                if self.launch_error.is_none() && self.sample.error.is_none() {
                    self.launch_error =
                        Some("Sensor tidak merespons".into());
                }
            }
        } else {
            self.status = SensorStatus::Inactive;
        }
        if self.status == SensorStatus::Inactive {
            // Suhu terakhir jangan tampil seolah-olah masih berlaku.
            self.sample.cpu_temp = None;
            self.sample.gpu_temp = None;
        }
    }
}

impl eframe::App for App {
    /// Runs before every `ui`, and also when eframe skips `ui`: the window is minimized or a
    /// repaint came too late. The next frame is requested here, or the app would stop for good.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(Instant::now());
        #[cfg(windows)]
        if let Some(panel) = &mut self.panel {
            panel.set_shown(ctx.input(|i| i.viewport().minimized) != Some(true));
        }
        // ponytail: di Linux webview hanya bergerak saat GTK dipompa dari `ui`, jadi ~60 fps.
        let frame_ms = if cfg!(windows) { 80 } else { 16 };
        ctx.request_repaint_after(Duration::from_millis(frame_ms));
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let now = Instant::now();
        webview::pump();

        let session_secs = now.duration_since(self.session_start).as_secs();
        let elapsed = now.duration_since(self.session_start).as_secs_f32();

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG_TOP))
            .show(ui, |ui| {
                let rect = ui.max_rect();
                let painter = ui.painter_at(rect);
                paint_background(&painter, rect);
                paint_petals(&painter, rect, elapsed);

                let inactive = self.status == SensorStatus::Inactive;
                let at = arrange(rect, inactive);
                paint_temp_card(
                    &painter,
                    at.cards[0],
                    "CPU",
                    self.sample.cpu_name.as_deref(),
                    self.sample.cpu_temp,
                    &self.cpu_hist,
                );
                paint_temp_card(
                    &painter,
                    at.cards[1],
                    "GPU",
                    self.sample.gpu_name.as_deref(),
                    self.sample.gpu_temp,
                    &self.gpu_hist,
                );
                paint_battery_card(&painter, at.cards[2], &self.battery);
                paint_playtime_card(&painter, at.cards[3], session_secs);
                if inactive {
                    self.retry_button(ui, &painter, at.retry);
                }
                paint_clock(&painter, at.clock);
                if self.waifu_url.is_some() {
                    self.ruka_switch(ui, &painter, at.clock, frame);
                }
                self.ruka(ui, &painter, at.ruka);
            });
    }
}

/// Where everything goes for one window size.
struct Arranged {
    clock: Rect,
    cards: [Rect; 4],
    /// Only free when `arrange` was asked to leave room for it.
    retry: Rect,
    ruka: Rect,
}

/// A wide window has the cards on the left and Ruka on the right. A narrow one (half a screen)
/// has the cards in one row with Ruka below. A low one (a quarter) is a small version of the wide.
fn arrange(window: Rect, with_retry: bool) -> Arranged {
    let low = window.height() < 520.0;
    let narrow = window.width() < 800.0;
    let (margin, gap, clock_h) = if low || narrow { (12.0, 10.0, 30.0) } else { (22.0, 14.0, CLOCK_H) };
    let all = window.shrink(margin);
    let retry_h = if with_retry { RETRY_H + gap } else { 0.0 };
    let (clock, area, ruka, columns);
    if narrow && !low {
        clock = Rect::from_min_size(all.min, vec2(all.width(), clock_h));
        let cards_h = (all.height() * 0.18).clamp(112.0, 150.0);
        area = Rect::from_min_size(pos2(all.min.x, clock.max.y + gap), vec2(all.width(), cards_h));
        ruka = Rect::from_min_max(pos2(all.min.x, area.max.y + gap + retry_h), all.max);
        columns = 4;
    } else {
        let side_x = all.max.x - (all.width() * 0.47).min(SIDEBAR_W);
        let left_x = side_x - gap;
        let bottom = all.max.y - retry_h;
        if low {
            clock = Rect::from_min_max(all.min, pos2(left_x, all.min.y + clock_h));
            area = Rect::from_min_max(pos2(all.min.x, clock.max.y + gap), pos2(left_x, bottom));
            ruka = Rect::from_min_max(pos2(side_x, all.min.y), all.max);
        } else {
            clock = Rect::from_min_max(pos2(side_x, all.min.y), pos2(all.max.x, all.min.y + clock_h));
            area = Rect::from_min_max(all.min, pos2(left_x, bottom));
            ruka = Rect::from_min_max(pos2(side_x, clock.max.y + gap), all.max);
        }
        columns = 2;
    }
    let rows = 4 / columns;
    let size = vec2(
        (area.width() - gap * (columns - 1) as f32) / columns as f32,
        (area.height() - gap * (rows - 1) as f32) / rows as f32,
    );
    let cards = std::array::from_fn(|i| {
        let step = vec2((i % columns) as f32, (i / columns) as f32) * (size + vec2(gap, gap));
        Rect::from_min_size(area.min + step, size)
    });
    let retry = Rect::from_min_size(pos2(area.min.x, area.max.y + gap), vec2(area.width(), RETRY_H));
    Arranged { clock, cards, retry, ruka }
}

/// Cards this small use smaller text and leave out the device name.
fn is_small(card: Rect) -> bool {
    card.width() < 190.0 || card.height() < 170.0
}

impl App {
    fn retry_button(&mut self, ui: &mut egui::Ui, painter: &Painter, rect: Rect) {
        let resp = ui.interact(rect, ui.scope_id().with("sensor_retry"), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let error = self
            .launch_error
            .as_deref()
            .or(self.sample.error.as_deref())
            .unwrap_or("Sensor tidak aktif");
        painter.rect_filled(rect, CornerRadius::same(12), CARD);
        painter.rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(1.0, if resp.hovered() { PINK } else { CARD_BORDER }),
            StrokeKind::Inside,
        );
        let action = painter.layout_no_wrap("Coba lagi".to_owned(), bold(12.0), PINK);
        let action_x = rect.max.x - 14.0 - action.size().x;
        let text_y = rect.center().y - action.size().y * 0.5;
        painter.galley(pos2(action_x, text_y), action, PINK);
        let error_w = action_x - rect.min.x - 24.0;
        if let Some(g) = fit_text(painter, error, FontId::proportional(12.0), TEXT_DIM, error_w) {
            let y = rect.center().y - g.size().y * 0.5;
            painter.galley(pos2(rect.min.x + 14.0, y), g, TEXT_DIM);
        }
        if resp.clicked() {
            self.launch_helper();
        }
    }

    /// The switch in the clock bar. Closing the panel ends all of its WebView2 processes, which
    /// is nearly all the memory the app uses. The chat session is on disk, so it survives.
    fn ruka_switch(&mut self, ui: &mut egui::Ui, painter: &Painter, clock: Rect, frame: &eframe::Frame) {
        let label = if self.panel.is_some() { "Matikan" } else { "Nyalakan" };
        let text = painter.layout_no_wrap(label.to_owned(), bold(11.0), PINK);
        let size = text.size();
        let rect = Rect::from_min_max(pos2(clock.max.x - size.x - 24.0, clock.min.y), clock.max);
        let resp = ui.interact(rect, ui.scope_id().with("ruka_switch"), Sense::click());
        let color = if resp.hovered() { TEXT } else { PINK };
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        painter.galley_with_override_text_color(rect.center() - size * 0.5, text, color);
        if resp.clicked() && self.panel.take().is_none() {
            self.open_panel(frame);
        }
    }

    fn ruka(&mut self, ui: &mut egui::Ui, painter: &Painter, area: Rect) {
        if let Some(panel) = &mut self.panel {
            panel.set_rect(area, ui.ctx().pixels_per_point());
            return;
        }
        let inner = paint_card(painter, area);
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            ui.label(egui::RichText::new("Waifu").font(bold(16.0)).color(PINK));
            ui.add_space(6.0);
            if let Some(error) = &self.waifu_error {
                ui.label(egui::RichText::new(error).color(RED));
                ui.add_space(6.0);
            } else {
                ui.label(egui::RichText::new("Ruka sedang dimatikan supaya hemat RAM.").color(TEXT));
                ui.add_space(6.0);
            }
            if let Some(url) = &self.waifu_url {
                ui.label(egui::RichText::new("Buka di browser:").color(TEXT_DIM));
                ui.hyperlink(url);
            }
        });
    }
}

fn paint_clock(painter: &Painter, rect: Rect) {
    painter.rect_filled(
        rect,
        CornerRadius::same(12),
        CARD,
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0, CARD_BORDER),
        StrokeKind::Inside,
    );
    // WIB = UTC+7
    let minutes = (sensors::now_ms() / 60_000 + 7 * 60) % (24 * 60);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        format!("{:02}:{:02}", minutes / 60, minutes % 60),
        FontId::proportional(rect.height() * 0.66),
        TEXT,
    );
}

fn paint_background(painter: &Painter, rect: Rect) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), BG_TOP);
    mesh.colored_vertex(rect.right_top(), BG_TOP);
    mesh.colored_vertex(rect.left_bottom(), BG_BOTTOM);
    mesh.colored_vertex(rect.right_bottom(), BG_BOTTOM);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}

fn paint_petals(painter: &Painter, rect: Rect, t: f32) {
    let seeds = [
        0.13, 0.29, 0.47, 0.61, 0.73, 0.86, 0.07, 0.38, 0.55, 0.68, 0.91, 0.22,
    ];
    for (i, s) in seeds.iter().enumerate() {
        let fi = i as f32;
        let speed = 0.012 + 0.010 * (fi * 0.618).fract();
        let p = (*s + t * speed).fract();
        let y = rect.min.y + p * rect.height();
        let base_x = (fi * 0.618 + *s).fract();
        let x = rect.min.x + base_x * rect.width() + (t * 0.45 + fi * 1.7).sin() * 12.0;
        let size = 2.6 + 2.2 * (fi * 0.37).fract();
        let rot = t * 0.35 + fi * 1.3;
        let alpha = (60.0 + 50.0 * (fi * 0.53).fract()) as u8;
        let color = Color32::from_rgba_unmultiplied(245, 143, 174, alpha);
        let mut pts = Vec::with_capacity(8);
        for k in 0..8 {
            let a = k as f32 / 8.0 * std::f32::consts::TAU;
            let ex = a.cos() * size * 1.25;
            let ey = a.sin() * size * 0.62;
            let (s_r, c_r) = rot.sin_cos();
            pts.push(pos2(x + ex * c_r - ey * s_r, y + ex * s_r + ey * c_r));
        }
        painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    }
}

fn push_hist(hist: &mut VecDeque<f32>, value: f32) {
    if hist.len() == HISTORY_LEN {
        hist.pop_front();
    }
    hist.push_back(value);
}

fn level_color(level: Level) -> Color32 {
    match level {
        Level::Green => GREEN,
        Level::Amber => AMBER,
        Level::Red => RED,
        Level::Muted => TEXT_MUTED,
    }
}

fn temp_mood(level: Level) -> &'static str {
    match level {
        Level::Green => "Zzz",
        Level::Amber => "Hmm",
        Level::Red => "Grr",
        Level::Muted => "",
    }
}

/// Drops suffixes like " with Radeon Graphics" / " CPU @ 2.60GHz" and brand noise
/// that the card headers don't have room for.
fn short_device_name(name: &str) -> String {
    let head = name.split(" with ").next().unwrap_or(name);
    let head = head.split(" CPU @ ").next().unwrap_or(head);
    let cleaned = head.replace("(R)", "").replace("(TM)", "");
    let trimmed = cleaned.trim();
    trimmed
        .strip_prefix("AMD ")
        .unwrap_or(trimmed)
        .trim()
        .to_owned()
}

fn fit_text(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Option<Arc<Galley>> {
    if max_width <= 12.0 || text.is_empty() {
        return None;
    }
    let mut chars: Vec<char> = text.chars().collect();
    loop {
        let galley = painter.layout_no_wrap(chars.iter().collect(), font.clone(), color);
        if galley.size().x <= max_width {
            return Some(galley);
        }
        if chars.len() <= 4 {
            return None;
        }
        chars.pop();
        if let Some(last) = chars.last_mut() {
            *last = '…';
        }
    }
}

fn paint_card(painter: &Painter, rect: Rect) -> Rect {
    painter.rect_filled(rect, CornerRadius::same(18), CARD);
    painter.rect_stroke(
        rect,
        CornerRadius::same(18),
        Stroke::new(1.0, CARD_BORDER),
        StrokeKind::Inside,
    );
    rect.shrink(if is_small(rect) { 11.0 } else { 17.0 })
}

/// Paints the title on the left and an optional dim device name on the right.
fn paint_card_header(painter: &Painter, inner: Rect, label: &str, right: Option<&str>) {
    let label_galley = painter.layout_no_wrap(label.to_owned(), bold(13.0), PINK);
    let label_w = label_galley.size().x;
    painter.galley(inner.left_top(), label_galley, PINK);
    if let Some(right) = right {
        let max_w = inner.width() - label_w - 8.0;
        if let Some(galley) = fit_text(painter, right, FontId::proportional(9.5), TEXT_MUTED, max_w)
        {
            let pos = pos2(inner.max.x - galley.size().x, inner.min.y + 3.0);
            painter.galley(pos, galley, TEXT_MUTED);
        }
    }
}

/// Paints a big number with a smaller unit to its right, shrinking to fit `max_width`.
/// Returns the right edge and height of the big number.
#[allow(clippy::too_many_arguments)]
fn paint_big_value(
    painter: &Painter,
    origin: Pos2,
    number: &str,
    unit: &str,
    number_size: f32,
    unit_size: f32,
    color: Color32,
    unit_color: Color32,
    max_width: f32,
) -> (f32, f32) {
    let unit_galley = if unit.is_empty() {
        None
    } else {
        Some(painter.layout_no_wrap(unit.to_owned(), bold(unit_size), unit_color))
    };
    let unit_w = unit_galley
        .as_ref()
        .map(|g| g.size().x + 4.0)
        .unwrap_or(0.0);
    let mut size = number_size;
    let mut galley = painter.layout_no_wrap(number.to_owned(), bold(size), color);
    while galley.size().x + unit_w > max_width && size > 20.0 {
        size -= 2.0;
        galley = painter.layout_no_wrap(number.to_owned(), bold(size), color);
    }
    let num_w = galley.size().x;
    let num_h = galley.size().y;
    painter.galley(origin, galley, color);
    if let Some(unit_galley) = unit_galley {
        let pos = pos2(
            origin.x + num_w + 3.0,
            origin.y + num_h - unit_galley.size().y - size * 0.12,
        );
        painter.galley(pos, unit_galley, unit_color);
    }
    (origin.x + num_w + unit_w, num_h)
}

fn paint_temp_card(
    painter: &Painter,
    rect: Rect,
    label: &str,
    device_name: Option<&str>,
    temp: Option<f32>,
    history: &VecDeque<f32>,
) {
    let inner = paint_card(painter, rect);
    let small = is_small(rect);
    let (value_y, number, unit, spark_h) = if small { (17.0, 32.0, 13.0, 16.0) } else { (31.0, 46.0, 17.0, 28.0) };
    let short_name = device_name.filter(|_| !small).map(short_device_name);
    paint_card_header(painter, inner, label, short_name.as_deref());

    let spark = Rect::from_min_max(pos2(inner.min.x, inner.max.y - spark_h), inner.max);
    match temp {
        Some(t) => {
            let level = sensors::temp_level(t);
            let color = level_color(level);
            let origin = pos2(inner.min.x, inner.min.y + value_y);
            let (end_x, num_h) = paint_big_value(
                painter,
                origin,
                &format!("{t:.0}"),
                "°C",
                number,
                unit,
                color,
                TEXT_DIM,
                inner.width(),
            );

            let mood = temp_mood(level);
            if !mood.is_empty() {
                let chip_galley = painter.layout_no_wrap(mood.to_owned(), bold(11.0), color);
                let chip_w = chip_galley.size().x + 14.0;
                let chip_h = chip_galley.size().y + 6.0;
                let chip_x = end_x + 8.0;
                if chip_x + chip_w <= inner.max.x {
                    let chip = Rect::from_min_size(
                        pos2(chip_x, origin.y + (num_h - chip_h) * 0.5),
                        vec2(chip_w, chip_h),
                    );
                    painter.rect_filled(
                        chip,
                        CornerRadius::same((chip_h * 0.5) as u8),
                        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 28),
                    );
                    painter.galley(
                        pos2(
                            chip.center().x - chip_galley.size().x * 0.5,
                            chip.center().y - chip_galley.size().y * 0.5,
                        ),
                        chip_galley,
                        color,
                    );
                }
            }
            paint_sparkline(painter, spark, history, color);
        }
        None => {
            painter.text(
                pos2(inner.min.x, inner.min.y + value_y),
                Align2::LEFT_TOP,
                "—",
                bold(number),
                TEXT_MUTED,
            );
            paint_sparkline(painter, spark, &VecDeque::new(), TEXT_MUTED);
        }
    }
}

fn paint_sparkline(painter: &Painter, area: Rect, values: &VecDeque<f32>, color: Color32) {
    if values.len() < 2 {
        painter.line_segment(
            [pos2(area.min.x, area.max.y), pos2(area.max.x, area.max.y)],
            Stroke::new(1.0, TRACK),
        );
        return;
    }
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for &v in values {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if hi - lo < 10.0 {
        let mid = (hi + lo) * 0.5;
        lo = mid - 5.0;
        hi = mid + 5.0;
    }
    let n = values.len();
    let span = (n - 1) as f32;
    let mut points: Vec<Pos2> = Vec::with_capacity(n);
    for (i, &v) in values.iter().enumerate() {
        let x = area.min.x + area.width() * (i as f32 / span);
        let y = area.max.y - (v - lo) / (hi - lo) * area.height();
        points.push(pos2(x, y));
    }
    painter.line_segment(
        [pos2(area.min.x, area.max.y), pos2(area.max.x, area.max.y)],
        Stroke::new(1.0, TRACK),
    );
    painter.add(Shape::line(points, Stroke::new(2.0, color)));
}

fn paint_battery_card(painter: &Painter, rect: Rect, battery: &Battery) {
    let inner = paint_card(painter, rect);
    paint_card_header(painter, inner, "バッテリー", None);

    let small = is_small(rect);
    let (value_y, number, unit) = if small { (17.0, 32.0, 13.0) } else { (31.0, 46.0, 18.0) };
    let color = level_color(sensors::battery_level(battery.percent));
    match battery.percent {
        Some(percent) => {
            paint_big_value(
                painter,
                pos2(inner.min.x, inner.min.y + value_y),
                &format!("{percent}"),
                "%",
                number,
                unit,
                color,
                TEXT_DIM,
                inner.width(),
            );
        }
        None => {
            painter.text(
                pos2(inner.min.x, inner.min.y + value_y),
                Align2::LEFT_TOP,
                "—",
                bold(number),
                TEXT_MUTED,
            );
        }
    }

    let sub_color = if battery.state == PowerState::Charging || battery.state == PowerState::Full {
        GREEN
    } else {
        TEXT_DIM
    };
    // In low cards there is only room for the number and the bar, in the lowest only the number.
    if inner.height() >= 84.0 {
        painter.text(
            pos2(inner.min.x, inner.max.y - 18.0),
            Align2::LEFT_BOTTOM,
            battery.label(),
            FontId::proportional(if small { 11.0 } else { 12.5 }),
            sub_color,
        );
    }
    if inner.height() >= 74.0 {
        let bar = Rect::from_min_max(pos2(inner.min.x, inner.max.y - 14.0), inner.max);
        paint_battery_bar(painter, bar, battery.percent, color);
    }
}

fn paint_battery_bar(painter: &Painter, area: Rect, percent: Option<u8>, color: Color32) {
    let body_w = (area.width() - 6.0).max(10.0);
    let body = Rect::from_min_size(pos2(area.min.x, area.max.y - 14.0), vec2(body_w, 14.0));
    painter.rect_stroke(
        body,
        CornerRadius::same(5),
        Stroke::new(1.3, TEXT_MUTED),
        StrokeKind::Inside,
    );
    let nub = Rect::from_min_size(
        pos2(body.max.x + 2.0, body.center().y - 3.5),
        vec2(3.0, 7.0),
    );
    painter.rect_filled(nub, CornerRadius::same(1), TEXT_MUTED);
    if let Some(percent) = percent {
        let frac = (percent as f32 / 100.0).clamp(0.0, 1.0);
        let track = body.shrink(3.0);
        let w = (track.width() * frac).max(if frac > 0.0 { 4.0 } else { 0.0 });
        if w > 0.0 {
            let fill = Rect::from_min_size(track.min, vec2(w, track.height()));
            painter.rect_filled(fill, CornerRadius::same(2), color);
        }
    }
}

fn paint_playtime_card(painter: &Painter, rect: Rect, session_secs: u64) {
    let inner = paint_card(painter, rect);
    paint_card_header(painter, inner, "プレイ", Some("Reza"));

    let timer = stats::format_session(session_secs);
    let mut size = 38.0;
    let mut galley = painter.layout_no_wrap(timer.clone(), bold(size), LAVENDER);
    if galley.size().x > inner.width() {
        size = (size * inner.width() / galley.size().x).max(16.0);
        galley = painter.layout_no_wrap(timer, bold(size), LAVENDER);
    }
    let body = Rect::from_min_max(pos2(inner.min.x, inner.min.y + 24.0), inner.max);
    let pos = pos2(
        body.center().x - galley.size().x * 0.5,
        body.center().y - galley.size().y * 0.5,
    );
    painter.galley(pos, galley, LAVENDER);
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "mplus".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/mplus_rounded.ttf"
        ))),
    );
    fonts.font_data.insert(
        BOLD_NAME.to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/mplus_rounded_bold.ttf"
        ))),
    );

    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    prop.insert(0, "mplus".to_owned());

    let mut bold_chain = vec![BOLD_NAME.to_owned()];
    if let Some(prop) = fonts.families.get(&FontFamily::Proportional) {
        bold_chain.extend(prop.iter().cloned());
    }
    fonts
        .families
        .insert(FontFamily::Name(BOLD_NAME.into()), bold_chain);
    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([960.0, 640.0])
            // Small enough to snap to a quarter of the screen.
            .with_min_inner_size([560.0, 300.0])
            .with_title("Waifu Dashboard"),
        // Webview hanya bisa ditempel ke jendela X11, jadi di Wayland lewat XWayland.
        #[cfg(target_os = "linux")]
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            builder.with_x11();
        })),
        ..Default::default()
    };
    eframe::run_native(
        "Waifu Dashboard",
        options,
        Box::new(|cc| {
            install_fonts(&cc.egui_ctx);
            cc.egui_ctx.set_theme(egui::Theme::Light);
            Ok(Box::new(App::new(cc)))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_fits_in_every_window_size() {
        // Default, half and quarter of both a 1280x800 and a 1344x840 screen, maximized, the
        // bottom half, both sides of each limit, and the smallest window allowed.
        for (w, h) in [
            (960.0, 640.0), (640.0, 768.0), (640.0, 368.0), (672.0, 808.0), (672.0, 388.0), (1280.0, 768.0),
            (1280.0, 368.0), (799.0, 520.0), (799.0, 519.0), (800.0, 520.0), (800.0, 519.0), (560.0, 300.0),
        ] {
            for with_retry in [false, true] {
                let window = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
                let at = arrange(window, with_retry);
                let mut parts = vec![at.clock, at.ruka];
                parts.extend(at.cards);
                if with_retry {
                    parts.push(at.retry);
                }
                for (i, a) in parts.iter().enumerate() {
                    assert!(window.contains_rect(*a), "{w}x{h}: {a:?} keluar jendela");
                    for b in &parts[i + 1..] {
                        assert!(!a.shrink(1.0).intersects(b.shrink(1.0)), "{w}x{h}: {a:?} menimpa {b:?}");
                    }
                }
                assert!(at.cards.iter().all(|c| c.width() >= 125.0 && c.height() >= 85.0), "{w}x{h}: kartu {:?}", at.cards[0]);
                assert!(at.ruka.width() >= 250.0 && at.ruka.height() >= 250.0, "{w}x{h}: Ruka {:?}", at.ruka);
            }
        }
    }
}
