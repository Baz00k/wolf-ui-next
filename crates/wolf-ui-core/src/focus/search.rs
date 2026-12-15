use super::state::Candidate;
use super::{NavDirection, Rect};

/// 60°: how far off the pressed direction a candidate may lie.
const MAX_NAVIGATION_ANGLE: f32 = std::f32::consts::FRAC_PI_3;
/// 85°: the wider cone for the last-resort passes.
const MAX_REGION_FALLBACK_ANGLE: f32 = 85.0 * std::f32::consts::PI / 180.0;

/// Where a focusable sits in the frame. Arrows stay in the origin's area while it has a control
/// that way, then cross to the next area in the pressed direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Area {
    /// The shell's header layer.
    Header,
    /// Everything else: the screen body, or an open dialog while one is.
    Body,
}

impl Area {
    fn next(self, dir: NavDirection) -> Option<Self> {
        match (self, dir) {
            (Self::Header, NavDirection::Down | NavDirection::Right) => Some(Self::Body),
            (Self::Body, NavDirection::Up | NavDirection::Left) => Some(Self::Header),
            _ => None,
        }
    }
}

fn center(rect: Rect) -> (f32, f32) {
    (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5)
}

/// Whether the spans `[a, a + a_len]` and `[b, b + b_len]` share more than a point.
fn spans_overlap(a: f32, a_len: f32, b: f32, b_len: f32) -> bool {
    a < b + b_len && b < a + a_len
}

/// Centre-to-centre travel, except that a candidate sharing the origin's span across the
/// direction of travel counts as straight ahead (no sideways drift). Without that, a wide row's
/// centre sits far from a small control above it, so Down from the header Back button would skip
/// the first full-width settings row for the second (its centre is closer to the 60° cone), and
/// Up from a row would prefer the header over a control right above it.
fn direction_delta(dir: NavDirection, current: Rect, cand: Rect) -> Option<(f32, f32)> {
    let (cx, cy) = center(current);
    let (nx, ny) = center(cand);
    let mut dx = nx - cx;
    let mut dy = ny - cy;
    match dir {
        NavDirection::Up | NavDirection::Down
            if spans_overlap(current[0], current[2], cand[0], cand[2]) =>
        {
            dx = 0.0;
        }
        NavDirection::Left | NavDirection::Right
            if spans_overlap(current[1], current[3], cand[1], cand[3]) =>
        {
            dy = 0.0;
        }
        _ => {}
    }
    let min_h = current[2].min(cand[2]) * 0.25;
    let min_v = current[3].min(cand[3]) * 0.25;
    let ahead = match dir {
        NavDirection::Left => dx < -min_h,
        NavDirection::Right => dx > min_h,
        NavDirection::Up => dy < -min_v,
        NavDirection::Down => dy > min_v,
    };
    ahead.then_some((dx, dy))
}

fn within_angle(dir: NavDirection, dx: f32, dy: f32, max_angle: f32) -> bool {
    let (ux, uy) = match dir {
        NavDirection::Left => (-1.0, 0.0),
        NavDirection::Right => (1.0, 0.0),
        NavDirection::Up => (0.0, -1.0),
        NavDirection::Down => (0.0, 1.0),
    };
    let len = dx.hypot(dy);
    if len <= f32::EPSILON {
        return false;
    }
    let cosine = ((dx * ux + dy * uy) / len).clamp(-1.0, 1.0);
    cosine.acos() <= max_angle
}

fn direction_score(dir: NavDirection, current: Rect, cand: Rect, max_angle: f32) -> Option<f32> {
    let (dx, dy) = direction_delta(dir, current, cand)?;
    if !within_angle(dir, dx, dy, max_angle) {
        return None;
    }
    Some(match dir {
        NavDirection::Left | NavDirection::Right => dx.abs() + dy.abs() * 2.0,
        NavDirection::Up | NavDirection::Down => dy.abs() + dx.abs() * 2.0,
    })
}

/// The live candidate whose centre is nearest the centre of `rect` (where a control that is gone
/// used to be).
pub(super) fn nearest_to(items: &[Candidate], rect: Rect, allow_inert: bool) -> Option<String> {
    let (x, y) = center(rect);
    items
        .iter()
        .filter(|item| !item.inert || allow_inert)
        .map(|item| {
            let (cx, cy) = center(item.rect);
            ((cx - x).hypot(cy - y), item)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, item)| item.key.clone())
}

/// Best candidate key in `dir` from `origin`, or `None` at an edge.
///
/// The origin's own [`Area`] is searched first, so a header control's neighbour in the header row
/// wins over a nearer card below it. Only an area with nothing in the 60° cone hands the move to
/// the next area that way, searched with the 85° cone. When that finds nothing too (there is no
/// area below the body, nor beside a dialog), the 85° cone searches the origin's own area last, so
/// Down from the end of a full row still reaches a short row below.
pub(super) fn nearest<'a>(
    items: &'a [Candidate],
    origin: &str,
    dir: NavDirection,
    allow_inert: bool,
) -> Option<&'a str> {
    let from = items.iter().find(|i| i.key == origin)?;
    let origin_rect = from.rect;
    let pick = |area: Area, max_angle: f32| {
        let mut best: Option<(f32, f32, &str)> = None;
        for item in items {
            if item.key == origin || item.area != area || (item.inert && !allow_inert) {
                continue;
            }
            let Some(score) = direction_score(dir, origin_rect, item.rect, max_angle) else {
                continue;
            };
            let drift = center_drift(dir, origin_rect, item.rect);
            if best.is_none_or(|(b, b_drift, _)| better(score, drift, b, b_drift)) {
                best = Some((score, drift, item.key.as_str()));
            }
        }
        best
    };
    pick(from.area, MAX_NAVIGATION_ANGLE)
        .or_else(|| {
            let next = from.area.next(dir)?;
            pick(next, MAX_REGION_FALLBACK_ANGLE)
        })
        .or_else(|| pick(from.area, MAX_REGION_FALLBACK_ANGLE))
        .map(|(_, _, key)| key)
}

/// Half a point: scores and drifts closer than this are the same distance on screen.
const TIE: f32 = 0.5;

/// Whether a candidate at (`score`, `drift`) beats the best so far, visited in tree order: lower
/// score, then less drift, then the later control wins.
///
/// Two controls that both count as straight ahead ([`direction_delta`]) score the same and the
/// better-centred one wins: Up from a keypad's Cancel reaches the key above it. A control centred
/// over a pair is a true tie, so the later footer button wins and Down from the last digit
/// continues to the dialog's action.
fn better(score: f32, drift: f32, best: f32, best_drift: f32) -> bool {
    if (score - best).abs() > TIE {
        score < best
    } else if (drift - best_drift).abs() > TIE {
        drift < best_drift
    } else {
        true
    }
}

/// How far `cand`'s centre sits off `current`'s, across the direction of travel.
fn center_drift(dir: NavDirection, current: Rect, cand: Rect) -> f32 {
    let (cx, cy) = center(current);
    let (nx, ny) = center(cand);
    match dir {
        NavDirection::Up | NavDirection::Down => (nx - cx).abs(),
        NavDirection::Left | NavDirection::Right => (ny - cy).abs(),
    }
}
