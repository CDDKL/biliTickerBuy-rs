//! Port of `cptoken/__init__.py`: browser-behaviour `ctoken` used by prepare/createV2.
use base64::Engine;

fn b1(x: i64) -> u8 {
    if (0..=255).contains(&x) {
        x as u8
    } else {
        0xff
    }
}

/// `-1` means "pick a plausible random value" exactly like the Python defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CtokenFields {
    pub m1: i64,
    pub touchend: i64,
    pub m2: i64,
    pub visibilitychange: i64,
    pub m3: i64,
    pub m4: i64,
    pub open_window: i64,
    pub m5: i64,
    pub timer: i64,
    pub timediff: f64,
    pub m6: i64,
    pub m7: i64,
    pub m8: i64,
    pub m9: i64,
    pub beforeunload: i64,
}
impl Default for CtokenFields {
    fn default() -> Self {
        Self {
            m1: -1,
            touchend: -1,
            m2: -1,
            visibilitychange: -1,
            m3: -1,
            m4: -1,
            open_window: -1,
            m5: -1,
            timer: -1,
            timediff: 0.0,
            m6: -1,
            m7: -1,
            m8: -1,
            m9: -1,
            beforeunload: -1,
        }
    }
}

pub fn generate_ctoken(f: CtokenFields) -> String {
    let touchend = if f.touchend == -1 {
        fastrand::i64(30..=50)
    } else {
        f.touchend
    };
    let vis = if f.visibilitychange == -1 {
        fastrand::i64(10..=50)
    } else {
        f.visibilitychange
    };
    let before = if f.beforeunload == -1 {
        if f.open_window != -1 {
            f.open_window
        } else {
            fastrand::i64(10..=50)
        }
    } else {
        f.beforeunload
    };
    let timer = if f.timer == -1 {
        fastrand::i64(1..=10)
    } else {
        f.timer
    };
    let mut tb = Vec::with_capacity(32);
    for v in [f.m1, touchend, f.m2, vis, f.m3, f.m4, before, f.m5] {
        tb.push(b1(v));
        tb.push(0);
    }
    for v in [timer, f.timediff.trunc() as i64] {
        if (0..=0xffff).contains(&v) {
            tb.extend_from_slice(&[(v >> 8) as u8, 0, (v & 0xff) as u8, 0]);
        } else {
            tb.extend_from_slice(&[0xff, 0, 0xff, 0]);
        }
    }
    for v in [f.m6, f.m7, f.m8, f.m9] {
        tb.push(b1(v));
        tb.push(0);
    }
    base64::engine::general_purpose::STANDARD.encode(tb)
}

#[derive(Debug, Clone, PartialEq)]
pub struct CtokenSnapshot {
    pub fields: CtokenFields,
    pub ticket_collection_t: i64,
    pub base_timer: i64,
}
impl CtokenSnapshot {
    pub fn generate_prepare_ctoken(&self) -> String {
        generate_ctoken(self.fields)
    }
    pub fn generate_create_ctoken(&self) -> String {
        generate_ctoken(CtokenFields {
            open_window: -1,
            beforeunload: -1,
            ..self.fields
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BrowserWindowState {
    pub scroll_x: i64,
    pub scroll_y: i64,
    pub inner_width: i64,
    pub inner_height: i64,
    pub outer_width: i64,
    pub outer_height: i64,
    pub screen_x: i64,
    pub screen_y: i64,
    pub screen_width: i64,
    pub screen_height: i64,
    pub screen_avail_width: i64,
    pub screen_avail_height: i64,
}

pub fn generate_browser_window_state() -> BrowserWindowState {
    const SCREENS: [(i64, i64); 7] = [
        (1920, 1080),
        (2560, 1440),
        (1366, 768),
        (1440, 900),
        (1536, 864),
        (1600, 900),
        (1280, 720),
    ];
    let (sw, sh) = SCREENS[fastrand::usize(..SCREENS.len())];
    let pick = |v: &[i64]| v[fastrand::usize(..v.len())];
    let (aw, ah) = (sw, sh - pick(&[40, 48, 56, 64]));
    let (cw, ch) = (pick(&[0, 8, 12, 16]), pick(&[80, 88, 96, 104, 112, 120]));
    let (ow, oh, sx, sy) = if fastrand::f64() < 0.65 {
        (aw, ah, 0, 0)
    } else {
        let ow = fastrand::i64((aw * 6 / 10)..=(aw * 9 / 10));
        let oh = fastrand::i64((ah * 6 / 10)..=(ah * 9 / 10));
        (
            ow,
            oh,
            fastrand::i64(0..=(aw - ow).max(0)),
            fastrand::i64(0..=(ah - oh).max(0)),
        )
    };
    BrowserWindowState {
        scroll_x: 0,
        scroll_y: 0,
        inner_width: (ow - cw).max(320),
        inner_height: (oh - ch).max(240),
        outer_width: ow,
        outer_height: oh,
        screen_x: sx,
        screen_y: sy,
        screen_width: sw,
        screen_height: sh,
        screen_avail_width: aw,
        screen_avail_height: ah,
    }
}

#[derive(Debug, Clone)]
pub struct CtokenRuntimeState {
    pub fields: CtokenFields,
    pub ticket_collection_t: i64,
    pub base_timer: i64,
    pub base_timediff: f64,
    pub created_at_ms: i64,
}

impl CtokenRuntimeState {
    pub fn snapshot(&self, now_ms: i64) -> CtokenSnapshot {
        let elapsed = ((now_ms - self.created_at_ms) as f64 / 1000.0).max(0.0);
        let mut timediff = self.base_timediff;
        if self.ticket_collection_t > 0 {
            timediff += ((now_ms - self.ticket_collection_t) as f64 / 1000.0).max(0.0);
        }
        CtokenSnapshot {
            fields: CtokenFields {
                timer: self.base_timer + elapsed as i64,
                timediff,
                ..self.fields
            },
            ticket_collection_t: self.ticket_collection_t,
            base_timer: self.base_timer,
        }
    }
}

pub fn init_ctoken_state(
    w: BrowserWindowState,
    history_length: i64,
    user_agent_length: i64,
    href_length: i64,
    device_pixel_ratio: f64,
    ticket_collection_t: i64,
    now_ms: i64,
) -> CtokenRuntimeState {
    let vals = [
        w.scroll_x,
        w.scroll_y,
        w.inner_width,
        w.inner_height,
        w.outer_width,
        w.outer_height,
        w.screen_x,
        w.screen_y,
        w.screen_width,
        w.screen_height,
        w.screen_avail_width,
        history_length,
        user_agent_length,
        href_length,
        (10.0
            * if device_pixel_ratio == 0.0 {
                1.0
            } else {
                device_pixel_ratio
            })
        .round() as i64,
        now_ms % 256,
    ];
    let d = |i: usize| (vals[i % 16] + vals[(3 * i) % 16] + 17 * i as i64) & 255;
    CtokenRuntimeState {
        fields: CtokenFields {
            m1: d(1),
            touchend: 0,
            m2: d(2),
            visibilitychange: 0,
            m3: d(3),
            m4: d(4),
            open_window: fastrand::i64(1..=3),
            m5: d(5),
            timer: 0,
            timediff: 0.0,
            m6: d(6),
            m7: d(7),
            m8: d(8),
            m9: d(9),
            beforeunload: fastrand::i64(1..=3),
        },
        ticket_collection_t,
        base_timer: fastrand::i64(10..=100),
        base_timediff: 0.0,
        created_at_ms: if ticket_collection_t != 0 {
            ticket_collection_t
        } else {
            now_ms
        },
    }
}

pub fn sim_ctoken_state(before: &CtokenRuntimeState, now_ms: i64) -> CtokenSnapshot {
    let src = before.snapshot(before.created_at_ms);
    let t = src.ticket_collection_t;
    let base_timer = if src.base_timer != 0 {
        src.base_timer
    } else {
        src.fields.timer
    };
    let weighted = || if fastrand::u8(0..100) < 20 { 1 } else { 0 };
    let f = src.fields;
    CtokenSnapshot {
        fields: CtokenFields {
            touchend: f.touchend + [0, 0, 1, 2][fastrand::usize(..4)],
            visibilitychange: f.visibilitychange + weighted(),
            open_window: f.open_window + weighted(),
            timer: base_timer + ((now_ms - t) as f64 / 1000.0) as i64,
            timediff: ((now_ms - t) as f64 / 1000.0).max(0.0),
            beforeunload: -1,
            ..f
        },
        ticket_collection_t: t,
        base_timer,
    }
}
