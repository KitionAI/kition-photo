//! A dialog's values shown on the canvas without running its command on the document: the engine
//! tries the command out on a copy ([`kition_photo_engine::trial`]) and the canvas draws that copy.
//! The document, its history and what a host records of it stay as they are, so a value that moves
//! costs no history step to take back, and Cancel only drops the copy.
//!
//! While a value moves the caller gives what the canvas shows (`view`, `reduction`): the copy is
//! then the document reduced to that size, or only its visible part at full size, so each value
//! takes about as long as drawing the canvas. Once the value rests, the request without a view
//! shows exactly what OK will leave.
//!
//! Like the live strokes and moves ([`crate::stroke`], [`crate::drag`]) these are Photo's own
//! methods (`glimpseShow`, `glimpseEnd` in [`crate::web`]), not commands: nothing an agent runs,
//! and nothing a host records.

use std::sync::Arc;

use kition_photo_engine::doc::Document;
use kition_photo_engine::trial::{self, Reducer, Trial, leaves_pixels};
use kition_photo_geom::Rect;
use serde_json::Value;

use crate::PhotoDocument;
use crate::context::{disabled, invalid};
use crate::stroke::Stamp;

/// The most steps one request holds (Layer Style takes two).
const MAX_STEPS: usize = 16;

/// What a dialog's values look like.
pub(crate) struct Glimpse {
    stamp: Stamp,
    /// The copy the canvas draws, `reduction` times smaller than the document.
    shown: Arc<Document>,
    reduction: u32,
    /// Everything is worked out at full size: `shown` is what the command will leave.
    whole: bool,
}

/// The reductions of the document the next value starts from.
pub(crate) struct Reduced {
    stamp: Stamp,
    reducer: Reducer,
    /// The document itself reduced, for the commands that work on its pixels.
    doc: Option<Arc<Document>>,
}

/// What a request asks for.
struct Asked {
    steps: Vec<(String, Value)>,
    view: Option<View>,
    slice: Option<u32>,
}

/// What the canvas shows: this area of the document, one pixel for `reduction` of its own, with
/// at most `pixels` of them wanted.
struct View {
    area: Rect,
    reduction: u32,
    pixels: f64,
}

fn asked(request: &Value) -> Result<Asked, String> {
    let steps = request.get("steps").and_then(Value::as_array).filter(|steps| !steps.is_empty() && steps.len() <= MAX_STEPS);
    let steps = steps
        .ok_or_else(|| invalid(format!("`steps` is a list of 1 to {MAX_STEPS} commands")))?
        .iter()
        .map(|step| {
            let command = step.get("command").and_then(Value::as_str).ok_or_else(|| invalid("a step names its `command`"))?;
            Ok((command.to_owned(), step.get("params").cloned().unwrap_or(Value::Null)))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let view = match request.get("view").and_then(Value::as_array) {
        None => None,
        Some(corners) => {
            let at = |index: usize| corners.get(index).and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok());
            let (Some(x0), Some(y0), Some(x1), Some(y1)) = (at(0), at(1), at(2), at(3)) else {
                return Err(invalid("`view` is [x0, y0, x1, y1] in image pixels"));
            };
            let reduction = request.get("reduction").and_then(Value::as_u64).and_then(|k| u32::try_from(k).ok()).unwrap_or(1).max(1);
            let pixels = request.get("pixels").and_then(Value::as_f64).filter(|n| *n >= 1.0).unwrap_or(f64::INFINITY);
            Some(View { area: Rect::new(x0, y0, x1.max(x0), y1.max(y0)), reduction, pixels })
        }
    };
    let slice = request.get("slice").and_then(Value::as_u64).map(|pixels| u32::try_from(pixels).unwrap_or(u32::MAX));
    Ok(Asked { steps, view, slice })
}

impl PhotoDocument {
    /// Shows what `request`'s steps would leave: `{steps: [{command, params}], view?: [x0, y0, x1,
    /// y1], reduction?, pixels?, slice?}`. With `view` (what the canvas shows, `reduction` image pixels to
    /// one of its own) only that much is worked out, on a document reduced as far as the canvas
    /// needs, further when more than `pixels` would be left; without it, the whole at full size,
    /// about `slice` pixels of it a call so nobody waits long for the engine: while it answers 0,
    /// what was shown stays and the same request goes on. Answers the reduction it is shown at. Refused, leaving what was shown, when a step is, and
    /// when a reduced document can't show it.
    pub fn glimpse_show(&mut self, request: &Value) -> Result<u32, String> {
        let stamp = self.stamp().ok_or_else(|| disabled("no image is open"))?;
        let Asked { steps, view, slice } = asked(request)?;
        for (command, params) in &steps {
            crate::params::check(command, params)?;
        }
        let doc = self.state()?.doc.clone();
        let whole = view.is_none();
        let (shown, reduction) = match view {
            None => {
                let shown = self.session.try_out(&doc, Trial { slice, ..Trial::EXACT }, &steps).map_err(crate::engine_error)?;
                if trial::unfinished() {
                    return Ok(0);
                }
                (shown, 1)
            }
            Some(view) => self.glimpsed(&doc, stamp, &steps, &view)?,
        };
        self.glimpse = Some(Glimpse { stamp, shown, reduction, whole });
        Ok(reduction)
    }

    /// What `steps` leave of `doc` as far as `view` shows it, and how many times smaller it is.
    fn glimpsed(&mut self, doc: &Arc<Document>, stamp: Stamp, steps: &[(String, Value)], view: &View) -> Result<(Arc<Document>, u32), String> {
        let area = view.area.intersect(&doc.bounds());
        let wanted = f64::from(area.width()) * f64::from(area.height());
        let mut k = view.reduction;
        while wanted / (f64::from(k) * f64::from(k)) > view.pixels {
            k = k.saturating_add(view.reduction);
        }
        if k == 1 {
            let trial = Trial { window: Some(area), ..Trial::EXACT };
            return Ok((self.session.try_out(doc, trial, steps).map_err(crate::engine_error)?, 1));
        }
        if self.reduced.as_ref().is_none_or(|held| held.stamp != stamp || held.reducer.reduction() != k) {
            self.reduced = Some(Reduced { stamp, reducer: Reducer::new(k), doc: None });
        }
        let held = self.reduced.as_mut().ok_or_else(|| disabled("no image is open"))?;
        // What changes no pixels itself runs on the document as it is, which costs next to nothing.
        if steps.iter().all(|(command, _)| leaves_pixels(command)) {
            let full = self.session.try_out(doc, Trial::EXACT, steps).map_err(crate::engine_error)?;
            return Ok((Arc::new(held.reducer.reduce(&full)), k));
        }
        let base = match &held.doc {
            Some(base) => base.clone(),
            None => held.doc.insert(Arc::new(held.reducer.reduce(doc))).clone(),
        };
        let trial = Trial { reduction: k, window: Some(held.reducer.area(area)), slice: None };
        Ok((self.session.try_out(&base, trial, steps).map_err(crate::engine_error)?, k))
    }

    /// Takes the glimpse away: the canvas shows the document again. `kept`: its command runs next,
    /// and may take the pixels of the last exact one.
    pub fn glimpse_end(&mut self, kept: bool) {
        self.glimpse = None;
        self.reduced = None;
        if !kept {
            trial::forget();
        }
    }

    /// Encodes up to `tiles` of the tiles the next edit records, while nobody waits for the engine
    /// ([`kition_photo_engine::ahead`]): the document's own before its first edit, and what a
    /// dialog's values shown whole have changed. `again`: looks anew at which those are. Answers
    /// whether any are left.
    pub fn encode_ahead(&mut self, tiles: usize, again: bool) -> bool {
        if again || self.ahead.is_none() {
            let next = self.glimpse.as_ref().filter(|glimpse| glimpse.whole && Some(glimpse.stamp) == self.stamp());
            self.ahead = Some(self.session.to_record(next.map(|glimpse| &*glimpse.shown)));
        }
        let more = self.ahead.as_mut().is_some_and(|ahead| ahead.encode(tiles));
        if !more {
            self.ahead = None;
        }
        more
    }

    /// The copy shown in place of the document, while that is as it was, and how many times
    /// smaller it is.
    pub(crate) fn glimpsed_document(&self) -> Option<(&Document, u32)> {
        self.glimpse.as_ref().filter(|glimpse| Some(glimpse.stamp) == self.stamp()).map(|glimpse| (&*glimpse.shown, glimpse.reduction))
    }

    /// `area` of the document at `width` x `height`, drawn from `small`, `k` times smaller.
    pub(crate) fn enlarged(&self, small: &Document, k: u32, area: Rect, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let k = k.min(1 << 20) as i32;
        let up = |v: i32| v.div_euclid(k) + i32::from(v.rem_euclid(k) != 0);
        let source = Rect::new(area.x0.div_euclid(k), area.y0.div_euclid(k), up(area.x1), up(area.y1));
        if width <= source.width() && height <= source.height() {
            return self.canvas_pixels(small, source, width, height);
        }
        let pixels = self.canvas_pixels(small, source, source.width(), source.height())?;
        let (sw, sh) = (source.width() as usize, source.height() as usize);
        // Each output pixel's place between two source pixels, their centres aligned.
        let places = |out: u32, from: i32, to: i32, start: i32, n: usize| -> Vec<(usize, usize, f32)> {
            let step = f64::from(to - from) / f64::from(out) / f64::from(k);
            let first = f64::from(from) / f64::from(k) - f64::from(start);
            (0..out)
                .map(|at| {
                    let place = (first + (f64::from(at) + 0.5) * step - 0.5).clamp(0.0, (n - 1) as f64);
                    let low = place.floor();
                    (low as usize, (low as usize + 1).min(n - 1), (place - low) as f32)
                })
                .collect()
        };
        let (columns, rows) = (places(width, area.x0, area.x1, source.x0, sw), places(height, area.y0, area.y1, source.y0, sh));
        let (pixels, _) = pixels.as_chunks::<4>();
        let mut out = Vec::with_capacity(width as usize * height as usize * 4);
        for (top, bottom, down) in rows {
            let (top, bottom) = (&pixels[top * sw..][..sw], &pixels[bottom * sw..][..sw]);
            for (left, right, across) in &columns {
                let corners = [top[*left], top[*right], bottom[*left], bottom[*right]];
                out.extend((0..4).map(|channel| {
                    let [a, b, c, d] = corners.map(|pixel| f32::from(pixel[channel]));
                    let (above, below) = (a + (b - a) * across, c + (d - c) * across);
                    (above + (below - above) * down + 0.5) as u8
                }));
            }
        }
        Ok(out)
    }
}
