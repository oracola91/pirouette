//! Wheel geometry and state, shared by the trigger and the drop target.

use std::f64::consts::TAU;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, RwLock};

use serde::{Deserialize, Serialize};

use crate::settings::{Combo, Keys};

/// Window size in points at Normal scale. src/wheel.js draws the rings with the same
/// numbers, in a viewBox of this size, so the page grows with the window. All the
/// geometry here stays in these points; only the window is scaled (see `side`).
pub const SIZE: f64 = 340.0;
pub const R_IN: f64 = 62.0;
pub const R_OUT: f64 = 160.0;

/// Settings > Wheel > Scale, a slider in percent: from Normal up to half as big again,
/// in steps of SCALE_STEP. The whole wheel grows, words included, so they stay as big
/// as their segments allow at every wheel size.
pub const SCALE_MIN: u16 = 100;
pub const SCALE_MAX: u16 = 150;
pub const SCALE_STEP: u16 = 5;

/// A scale the slider can stop at.
pub fn scale_offered(percent: u16) -> bool {
    (SCALE_MIN..=SCALE_MAX).contains(&percent) && percent % SCALE_STEP == 0
}

/// The scale the next wheel opens at, as f64 bits: set at the start and from Settings.
static SCALE: AtomicU64 = AtomicU64::new(1.0f64.to_bits());

pub fn set_scale(factor: f64) {
    let factor = if factor.is_finite() && factor > 0.0 { factor } else { 1.0 };
    SCALE.store(factor.to_bits(), Ordering::Relaxed);
}

pub fn scale() -> f64 {
    f64::from_bits(SCALE.load(Ordering::Relaxed))
}

/// The wheel window's side in points at the scale set now.
pub fn side() -> f64 {
    side_at(scale())
}

fn side_at(scale: f64) -> f64 {
    (SIZE * scale).round()
}

/// Hover state for a point in a wheel window `side` points wide, in the window's
/// points from its top left (y pointing down).
pub fn hover_in_window(x: f64, y: f64, side: f64, n: usize) -> Hover {
    let k = if side > 0.0 { SIZE / side } else { 1.0 };
    hover_at((x - side / 2.0) * k, (side / 2.0 - y) * k, n)
}

/// A poisoned lock still holds valid data here, so carry on with it.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Which wheel opens: Shift while dragging gives the formats, Option+Shift (Alt+Shift
/// on Windows and Linux) the tools, Control+Shift the actions. While it is open the
/// keys can change it; see KeyFollower.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Which {
    #[default]
    Formats,
    Tools,
    Actions,
}

impl Which {
    pub const ALL: [Which; 3] = [Which::Formats, Which::Tools, Which::Actions];

    /// The wheel the keys held with Shift open (Option or Alt, Control), as the menu's
    /// Keys has them; None when those keys are switched off.
    pub fn from_keys(option: bool, control: bool) -> Option<Self> {
        keys().wheel(Combo::from_keys(option, control))
    }
}

/// The keys for each wheel, from the settings: set at the start and from the menu.
static KEYS: RwLock<Keys> = RwLock::new(Keys::STANDARD);

pub fn set_keys(keys: Keys) {
    if let Ok(mut now) = KEYS.write() {
        *now = keys;
    }
}

pub fn keys() -> Keys {
    KEYS.read().map(|k| *k).unwrap_or_default()
}

/// Follows the keys while a wheel is open, so one drag can move between the wheels:
/// Option (Alt) gives the tools, Control the actions, Shift alone the formats again.
/// With none of them held the wheel stays as it is, so the keys can be let go while
/// the file travels to a segment. A change counts once it has held for `settle` polls,
/// which also stops two keys let go a moment apart from passing through another wheel.
#[derive(Default)]
pub struct KeyFollower {
    wanted: Option<Which>,
    polls: u8,
}

impl KeyFollower {
    /// One poll of the keys while wheel `current` is open: the wheel to switch to,
    /// once, when the keys have asked for another for long enough.
    pub fn poll(&mut self, keys: &Keys, current: Which, settle: u8, shift: bool, option: bool, control: bool) -> Option<Which> {
        // Keys switched off in the menu ask for nothing, like no keys at all.
        let asked = if option || control {
            keys.wheel(Combo::from_keys(option, control))
        } else if shift {
            keys.wheel(Combo::Shift)
        } else {
            None
        };
        match asked {
            Some(which) if which != current => {
                self.polls = if self.wanted == Some(which) { self.polls.saturating_add(1) } else { 1 };
                self.wanted = Some(which);
                if self.polls >= settle {
                    *self = KeyFollower::default();
                    return Some(which);
                }
            }
            _ => *self = KeyFollower::default(),
        }
        None
    }
}

/// The segment that shows a full wheel's next set of items when the cursor rests on it.
pub const MORE: &str = "more";

/// How many sets of `len` items a wheel of at most `max` segments shows.
pub fn pages(len: usize, max: usize) -> usize {
    if len <= max { 1 } else { len.div_ceil(max - 1) }
}

/// The segments for set `page` of `all`: every item when they fit, otherwise an even
/// share of them with More last (sets differ by one item at most). `page` wraps.
pub fn page_of(all: &[&'static str], page: usize, max: usize) -> Vec<&'static str> {
    let pages = pages(all.len(), max);
    if pages == 1 {
        return all.to_vec();
    }
    let per = all.len().div_ceil(pages);
    let mut items: Vec<_> = all.iter().copied().skip((page % pages) * per).take(per).collect();
    items.push(MORE);
    items
}

#[derive(Default)]
pub struct WheelState {
    /// Formats, or tools ("tool:half"), on the wheel right now, in drawing order. A
    /// full wheel shows one set of `all` at a time, with More last.
    pub formats: Mutex<Vec<&'static str>>,
    /// Everything the open wheel offers, and the set of it on show.
    pub all: Mutex<Vec<&'static str>>,
    pub page: Mutex<usize>,
    /// The wheel that is open, or was last.
    pub which: Mutex<Which>,
    /// The dragged files, once known: a switch to another wheel needs them again.
    pub paths: Mutex<Vec<String>>,
    /// The segment the arrow keys picked, if any: a drop on the hub goes there.
    pub picked: Mutex<Option<usize>>,
    phase: Mutex<Phase>,
}

#[derive(Default)]
struct Phase {
    /// Bumped each time the wheel opens, so a late close can't hide a newer wheel.
    generation: u64,
    /// Open and not yet closing.
    open: bool,
    /// Opened before the dragged files were known (Windows, Linux).
    pending: bool,
}

impl WheelState {
    /// Marks a new wheel open and returns its generation.
    pub fn open(&self, pending: bool) -> u64 {
        let mut p = lock(&self.phase);
        p.generation += 1;
        p.open = true;
        p.pending = pending;
        p.generation
    }

    /// Marks the open wheel as closing and returns its generation. With `expected`,
    /// only that wheel: a timer started for an earlier wheel then closes nothing.
    /// Checking and closing happen under one lock, so a wheel that opens in between
    /// can't be caught by an old timer.
    pub fn close(&self, expected: Option<u64>) -> Option<u64> {
        let mut p = lock(&self.phase);
        if !p.open || expected.is_some_and(|g| g != p.generation) {
            return None;
        }
        p.open = false;
        Some(p.generation)
    }

    pub fn generation(&self) -> u64 {
        lock(&self.phase).generation
    }

    /// A wheel is open and not closing.
    pub fn is_open(&self) -> bool {
        lock(&self.phase).open
    }

    /// No newer wheel has opened since `generation`.
    pub fn is_current(&self, generation: u64) -> bool {
        lock(&self.phase).generation == generation
    }

    /// The dragged files reached the wheel.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn files_known(&self) {
        lock(&self.phase).pending = false;
    }

    /// The wheel was filled for exactly these files. Linux gets the file list more than
    /// once per drag, also at the drop: filling the wheel again would take it back to its
    /// first set and forget the arrow keys' pick, and the drop would run another item.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn filled_for(&self, paths: &[String]) -> bool {
        let pending = lock(&self.phase).pending;
        !pending && !paths.is_empty() && *lock(&self.paths) == paths
    }

    /// Wheel `generation` is still open and still waiting for its files.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn still_waiting(&self, generation: u64) -> bool {
        let p = lock(&self.phase);
        p.open && p.pending && p.generation == generation
    }
}

/// What is under the cursor, as the page needs it to light things up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Hover {
    pub segment: Option<usize>,
    pub hub: bool,
}

impl Hover {
    pub const NONE: Hover = Hover { segment: None, hub: false };
}

/// Hover state for a point given relative to the centre, with y pointing up. Segment 0
/// starts at 12 o'clock and they go clockwise, as in the SVG. The hub in the middle
/// means "cancel"; the corners outside the ring mean nothing.
pub fn hover_at(dx: f64, dy: f64, n: usize) -> Hover {
    let r = dx.hypot(dy);
    if r < R_IN {
        return Hover { segment: None, hub: true };
    }
    if n == 0 || r > R_OUT + 10.0 {
        return Hover::NONE;
    }
    let mut a = dx.atan2(dy);
    if a < 0.0 {
        a += TAU;
    }
    Hover { segment: Some(((a / TAU) * n as f64) as usize % n), hub: false }
}

/// A word on a segment, with its icon if it has one: its box in page points from the
/// window's top left, as src/wheel.js measures it. On macOS the glass gets a soft
/// frosted patch there, so the word reads over anything while the rest stays clear.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct WordBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl WordBox {
    /// Inside the window and no bigger than a segment; the page sends nothing else.
    pub fn valid(&self) -> bool {
        let inside = |v: f64| v.is_finite() && (0.0..=SIZE).contains(&v);
        inside(self.x) && inside(self.y) && inside(self.x + self.width) && inside(self.y + self.height)
            && self.width > 0.0 && self.height > 0.0 && self.width <= R_OUT && self.height <= R_OUT
    }
}

/// How far the full-strength patch reaches past the word, how far it then fades out,
/// and how strongly the frosted material shows in it. Points, and 0 to 1.
const PATCH_PAD: f64 = 4.0;
const PATCH_FADE: f64 = 10.0;
const PATCH: f64 = 0.92;

/// How strongly the frosted material shows at `(x, y)`, page points from the top left:
/// `blur` over the whole disc, and the patch strength around each word.
pub fn glass_alpha(x: f64, y: f64, blur: f64, words: &[WordBox]) -> f64 {
    let c = SIZE / 2.0;
    // A smooth edge about one Retina pixel wide.
    let disc = ((R_OUT - (x - c).hypot(y - c)) * 2.0 + 0.5).clamp(0.0, 1.0);
    if disc == 0.0 {
        return 0.0;
    }
    let patch = words.iter().map(|w| PATCH * patch_cover(x, y, w)).fold(0.0, f64::max);
    disc * (1.0 - (1.0 - blur.clamp(0.0, 1.0)) * (1.0 - patch))
}

/// 1 inside a pill around the word, fading smoothly to 0 over PATCH_FADE outside it.
fn patch_cover(x: f64, y: f64, w: &WordBox) -> f64 {
    let (hx, hy) = (w.width / 2.0 + PATCH_PAD, w.height / 2.0 + PATCH_PAD);
    let r = hx.min(hy);
    // How far the point lies outside the pill (negative inside).
    let qx = (x - (w.x + w.width / 2.0)).abs() - (hx - r);
    let qy = (y - (w.y + w.height / 2.0)).abs() - (hy - r);
    let outside = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
    let t = (outside / PATCH_FADE).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_glass_is_frosted_behind_words_and_follows_the_slider_elsewhere() {
        let word = WordBox { x: 150.0, y: 60.0, width: 40.0, height: 12.0 };
        let c = SIZE / 2.0;
        // Clear wheel: nothing behind the hub, the patch behind the word, fading out.
        assert_eq!(glass_alpha(c, c, 0.0, &[word]), 0.0);
        assert!((glass_alpha(170.0, 66.0, 0.0, &[word]) - PATCH).abs() < 1e-9);
        assert!((glass_alpha(150.0 - PATCH_PAD, 66.0, 0.0, &[word]) - PATCH).abs() < 1e-9, "full strength to the pad");
        let halfway = glass_alpha(150.0 - PATCH_PAD - PATCH_FADE / 2.0, 66.0, 0.0, &[word]);
        assert!(halfway > 0.3 * PATCH && halfway < 0.7 * PATCH, "{halfway}");
        assert_eq!(glass_alpha(150.0 - PATCH_PAD - PATCH_FADE, 66.0, 0.0, &[word]), 0.0);
        // The slider's blur everywhere on the disc; a patch only adds to it.
        assert!((glass_alpha(c, c, 0.4, &[word]) - 0.4).abs() < 1e-9);
        assert!(glass_alpha(170.0, 66.0, 0.4, &[word]) > PATCH);
        assert!((glass_alpha(170.0, 66.0, 1.0, &[word]) - 1.0).abs() < 1e-9);
        // Nothing outside the disc, even at full blur.
        assert_eq!(glass_alpha(2.0, 2.0, 1.0, &[]), 0.0);
    }

    #[test]
    fn word_boxes_outside_the_window_or_too_big_are_refused() {
        let ok = WordBox { x: 10.0, y: 10.0, width: 60.0, height: 20.0 };
        assert!(ok.valid());
        assert!(!WordBox { x: -1.0, ..ok }.valid());
        assert!(!WordBox { x: SIZE - 10.0, ..ok }.valid());
        assert!(!WordBox { width: f64::NAN, ..ok }.valid());
        assert!(!WordBox { height: 0.0, ..ok }.valid());
        assert!(!WordBox { x: 0.0, width: R_OUT + 1.0, ..ok }.valid());
    }

    fn seg(dx: f64, dy: f64, n: usize) -> Option<usize> {
        hover_at(dx, dy, n).segment
    }

    #[test]
    fn segments_go_clockwise_from_the_top() {
        let r = (R_IN + R_OUT) / 2.0;
        assert_eq!(seg(0.0, r, 4), Some(0)); // up
        assert_eq!(seg(r, 0.0, 4), Some(1)); // right
        assert_eq!(seg(0.0, -r, 4), Some(2)); // down
        assert_eq!(seg(-r, 0.0, 4), Some(3)); // left
    }

    #[test]
    fn hub_and_outside_are_no_format() {
        assert_eq!(hover_at(0.0, 0.0, 4), Hover { segment: None, hub: true });
        assert_eq!(hover_at(R_OUT + 20.0, 0.0, 4), Hover::NONE);
        assert_eq!(hover_at(0.0, 100.0, 0), Hover::NONE);
    }

    #[test]
    fn a_larger_wheel_finds_the_same_segments() {
        let r = (R_IN + R_OUT) / 2.0;
        for scale in (SCALE_MIN..=SCALE_MAX).step_by(usize::from(SCALE_STEP)).map(|p| f64::from(p) / 100.0) {
            let side = side_at(scale);
            let c = side / 2.0;
            // The same spots on the wheel, in the bigger window's points (y down).
            let at = |dx: f64, dy: f64| hover_in_window(c + dx * scale, c - dy * scale, side, 4);
            assert_eq!(at(0.0, r).segment, Some(0), "{scale}");
            assert_eq!(at(r, 0.0).segment, Some(1), "{scale}");
            assert_eq!(at(0.0, -r).segment, Some(2), "{scale}");
            assert_eq!(at(-r, 0.0).segment, Some(3), "{scale}");
            assert!(at(0.0, 0.0).hub, "{scale}");
            assert_eq!(at(R_OUT + 20.0, 0.0), Hover::NONE, "{scale}");
            // Just inside the hub at this scale is still the hub, not a segment.
            assert!(at(R_IN - 1.0, 0.0).hub, "{scale}");
        }
        assert_eq!(side_at(1.0), SIZE);
        assert_eq!(side_at(1.25), 425.0);
        assert_eq!(side_at(1.5), 510.0);
    }

    #[test]
    fn the_slider_stops_every_five_percent_up_to_150() {
        for p in [100, 105, 125, 140, 150] {
            assert!(scale_offered(p), "{p}");
        }
        for p in [0, 50, 95, 99, 101, 103, 149, 155, 200] {
            assert!(!scale_offered(p), "{p}");
        }
    }

    #[test]
    fn a_bad_scale_counts_as_normal() {
        set_scale(f64::NAN);
        assert_eq!(scale(), 1.0);
        set_scale(0.0);
        assert_eq!(scale(), 1.0);
        set_scale(1.0);
    }

    #[test]
    fn an_old_timer_cannot_close_a_newer_wheel() {
        let state = WheelState::default();
        let first = state.open(false);
        let second = state.open(false);
        assert_eq!(state.close(Some(first)), None);
        assert_eq!(state.close(Some(second)), Some(second));
        // Closing twice does nothing.
        assert_eq!(state.close(None), None);
    }

    /// Polls `keys` (shift, option, control) one after another while `current` is open
    /// and returns what each poll asked to switch to.
    fn follow(current: Which, keys: &[(bool, bool, bool)]) -> Vec<Option<Which>> {
        let mut f = KeyFollower::default();
        keys.iter().map(|&(s, o, c)| f.poll(&Keys::STANDARD, current, 2, s, o, c)).collect()
    }

    #[test]
    fn the_keys_move_between_the_wheels() {
        let (shift, option_shift, control) = ((true, false, false), (true, true, false), (false, false, true));
        // Option joins Shift: the tools, once it has held for two polls.
        assert_eq!(follow(Which::Formats, &[option_shift, option_shift]), [None, Some(Which::Tools)]);
        // Control, with or without Shift: the actions.
        assert_eq!(follow(Which::Tools, &[control, control]), [None, Some(Which::Actions)]);
        // Shift alone again: the formats.
        assert_eq!(follow(Which::Actions, &[shift, shift]), [None, Some(Which::Formats)]);
        // The keys the open wheel already has ask for nothing.
        assert_eq!(follow(Which::Tools, &[option_shift, option_shift, option_shift]), [None, None, None]);
    }

    #[test]
    fn a_full_wheel_shows_its_items_a_set_at_a_time() {
        let all: Vec<&'static str> = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"].to_vec();
        // Ten fit: no More.
        assert_eq!(page_of(&all[..10], 0, 10), &all[..10]);
        assert_eq!(pages(10, 10), 1);
        // Eleven: two even sets of six and five, each with More, and back to the first.
        assert_eq!(pages(11, 10), 2);
        assert_eq!(page_of(&all, 0, 10), ["a", "b", "c", "d", "e", "f", MORE]);
        assert_eq!(page_of(&all, 1, 10), ["g", "h", "i", "j", "k", MORE]);
        assert_eq!(page_of(&all, 2, 10), page_of(&all, 0, 10));
        // Nineteen: three sets, none with more than ten segments.
        let many: Vec<&'static str> = (0..19).map(|i| ["x"; 19][i]).collect();
        assert_eq!(pages(19, 10), 3);
        assert!((0..3).all(|p| page_of(&many, p, 10).len() <= 10));
        assert_eq!((0..3).map(|p| page_of(&many, p, 10).len() - 1).sum::<usize>(), 19);
    }

    #[test]
    fn keys_switched_off_ask_for_nothing() {
        // Tools off, Actions on Shift+Option: Option asks for the actions, Control for nothing.
        let keys = Keys { formats: Some(Combo::Shift), tools: None, actions: Some(Combo::ShiftOption) };
        let mut f = KeyFollower::default();
        let polls: Vec<_> = [(true, true, false), (true, true, false)].iter().map(|&(s, o, c)| f.poll(&keys, Which::Formats, 2, s, o, c)).collect();
        assert_eq!(polls, [None, Some(Which::Actions)]);
        let polls: Vec<_> = [(true, false, true), (true, false, true)].iter().map(|&(s, o, c)| f.poll(&keys, Which::Formats, 2, s, o, c)).collect();
        assert_eq!(polls, [None, None]);
    }

    #[test]
    fn letting_go_of_the_keys_keeps_the_wheel() {
        let none = (false, false, false);
        assert_eq!(follow(Which::Tools, &[none, none, none]), [None, None, None]);
        // Option let go a poll before Shift: Shift alone for one poll isn't enough.
        assert_eq!(follow(Which::Tools, &[(true, false, false), none, none]), [None, None, None]);
    }

    #[test]
    fn a_switch_happens_once() {
        let mut f = KeyFollower::default();
        let option_shift = |f: &mut KeyFollower, current| f.poll(&Keys::STANDARD, current, 2, true, true, false);
        assert_eq!(option_shift(&mut f, Which::Formats), None);
        assert_eq!(option_shift(&mut f, Which::Formats), Some(Which::Tools));
        // The wheel is the tools now: holding on asks for nothing more.
        assert_eq!(option_shift(&mut f, Which::Tools), None);
    }

    #[test]
    fn a_pending_wheel_stops_waiting_once_files_arrive() {
        let state = WheelState::default();
        let g = state.open(true);
        assert!(state.still_waiting(g));
        state.files_known();
        assert!(!state.still_waiting(g));
    }

    #[test]
    fn a_wheel_is_filled_once_for_the_same_files() {
        let state = WheelState::default();
        let files = vec!["/a.png".to_string(), "/b.png".to_string()];
        state.open(true);
        // Opened before the files were known: a fast drop still has to fill it.
        assert!(!state.filled_for(&files));
        *lock(&state.paths) = files.clone();
        assert!(!state.filled_for(&files));
        state.files_known();
        assert!(state.filled_for(&files));
        // Other files, or none, are not the ones on the wheel.
        assert!(!state.filled_for(&files[..1]));
        assert!(!state.filled_for(&[]));
    }
}
