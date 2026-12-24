//! Live moves: the Move tool's drag shown as its release will leave it. While the pointer drags,
//! the canvas draws the document with the moving layers (or the selected pixels) already at the
//! pointer, so stacking, blend modes, masks and layer styles look as they will after the release,
//! which runs `layer.translate` (or `select.float` and `select.drop`) as before. The document
//! stays as it is meanwhile, and the preview is dropped as soon as it changes.
//!
//! Like the live strokes ([`crate::stroke`]) these are Photo's own methods (`dragShow`, `dragEnd`
//! in [`crate::web`]), not commands: nothing an agent runs, and nothing a host records.

use std::sync::Arc;

use kition_photo_compose::change_bounds;
use kition_photo_compose::effects::has_effects;
use kition_photo_engine::doc::{Document, Layer, LayerContent, LayerId};
use kition_photo_engine::float_cmds::{Floating, lift};
use kition_photo_engine::layer_multi_cmds::{move_targets, moved, with_copies};
use kition_photo_geom::Rect;
use serde_json::Value;

use crate::PhotoDocument;
use crate::context::{disabled, invalid};
use crate::stroke::{Stamp, corners};

/// What moves.
enum Moving {
    /// These layers of the document, or of the copy of it that holds their duplicates.
    Layers { with_copies: Option<Box<Document>>, ids: Vec<LayerId> },
    /// The active layer's selected pixels.
    Pixels(Box<Floating>),
}

/// The document pixels a move can change.
enum Covers {
    /// Any of them (an adjustment layer, or a layer in a group with a layer style).
    Canvas,
    /// This much where the document has it, past the canvas too, and as much where it is dragged.
    Moved(Rect),
    /// All this layer draws: pixels moved in a layer with a style, which is drawn around them all.
    Layer(LayerId),
}

impl Covers {
    /// The pixels in question of `doc`, which shows the move at `offset`.
    fn at(&self, doc: &Document, offset: (i32, i32)) -> Rect {
        let canvas = doc.bounds();
        match self {
            Self::Canvas => canvas,
            Self::Moved(covers) if covers.is_empty() => *covers,
            Self::Moved(covers) => covers.translate(offset.0, offset.1).inflate(1).intersect(&canvas),
            Self::Layer(id) => doc.layer(*id).and_then(|layer| change_bounds(layer, canvas)).unwrap_or(canvas),
        }
    }
}

/// A move being dragged.
pub(crate) struct Dragged {
    stamp: Stamp,
    request: Value,
    moving: Moving,
    covers: Covers,
    /// What the move covers in the document as it is, and in the preview shown now.
    still: Rect,
    drawn: Rect,
    shown: Arc<Document>,
}

/// The smallest rectangle holding both.
fn both(a: Rect, b: Rect) -> Rect {
    if a.is_empty() {
        b
    } else if b.is_empty() {
        a
    } else {
        a.union(&b)
    }
}

/// `request`'s flag `name` (absent: false).
fn flag(request: &Value, name: &str) -> bool {
    request.get(name).and_then(Value::as_bool).unwrap_or(false)
}

/// Far enough past every canvas that a layer's own bounds are never cut.
const ANYWHERE: Rect = Rect { x0: i32::MIN / 2, y0: i32::MIN / 2, x1: i32::MAX / 2, y1: i32::MAX / 2 };

/// Whether `layer`, or a group in it, has a layer style and holds one of `ids`.
fn styled_around(layer: &Layer, ids: &[LayerId]) -> bool {
    let LayerContent::Group(group) = &layer.content else { return false };
    let holds = has_effects(layer) && group.children.iter().any(|child| holds_any(child, ids));
    holds || group.children.iter().any(|child| styled_around(child, ids))
}

/// Whether `layer` is, or holds, one of `ids`.
fn holds_any(layer: &Layer, ids: &[LayerId]) -> bool {
    ids.contains(&layer.id) || matches!(&layer.content, LayerContent::Group(group) if group.children.iter().any(|child| holds_any(child, ids)))
}

/// What moving the layers `ids` of `doc` can change.
fn covers_of_layers(doc: &Document, ids: &[LayerId]) -> Covers {
    // A group's layer style is drawn around what is in it.
    if doc.layers.iter().any(|layer| styled_around(layer, ids)) {
        return Covers::Canvas;
    }
    ids.iter().try_fold(Rect::EMPTY, |all, id| Some(both(all, change_bounds(doc.layer(*id)?, ANYWHERE)?))).map_or(Covers::Canvas, Covers::Moved)
}

/// What moving the selected pixels of `layer` can change.
fn covers_of_pixels(doc: &Document, layer: LayerId) -> Covers {
    if doc.layers.iter().any(|root| styled_around(root, &[layer])) {
        return Covers::Canvas;
    }
    if doc.layer(layer).is_some_and(has_effects) {
        return Covers::Layer(layer);
    }
    Covers::Moved(doc.selection.as_ref().map_or(Rect::EMPTY, |selection| selection.content_bounds()))
}

impl PhotoDocument {
    /// Shows the move `request` asks for at the whole-pixel offset (`dx`, `dy`) from where the
    /// document has it, and answers the area to draw again. `request` is `{layers?: [id],
    /// pixels?: bool, copy?: bool}`: the named layers (else the selected ones), each with the
    /// layers linked to it, or with `pixels` the active layer's selected pixels; with `copy` a
    /// duplicate moves and the original stays. Refused, showing nothing, when the release could
    /// not move them either (a locked position).
    pub fn drag_show(&mut self, request: &Value, dx: i32, dy: i32) -> Result<[i32; 4], String> {
        let stamp = self.stamp().ok_or_else(|| disabled("no image is open"))?;
        let held = self.dragged.take().filter(|held| held.stamp == stamp);
        let (mut dragged, before) = match held {
            Some(held) if held.request == *request => {
                let before = held.drawn;
                (held, before)
            }
            other => {
                // Another move's preview goes: what it covered is drawn again too.
                let left = other.map_or(Rect::EMPTY, |held| both(held.drawn, held.still));
                let begun = self.drag_begin(request, stamp)?;
                let before = both(left, begun.still);
                (begun, before)
            }
        };
        let doc = &self.state()?.doc;
        let shown = match &dragged.moving {
            Moving::Layers { with_copies, ids } => moved(with_copies.as_deref().unwrap_or(doc), ids, dx, dy),
            Moving::Pixels(piece) => piece.parts.moved(doc, piece.offset.0.saturating_add(dx), piece.offset.1.saturating_add(dy)),
        };
        dragged.shown = Arc::new(shown.map_err(crate::engine_error)?);
        dragged.drawn = dragged.covers.at(&dragged.shown, (dx, dy));
        let area = both(before, dragged.drawn);
        self.dragged = Some(dragged);
        Ok(corners(area))
    }

    /// The preview of `request`, not moved yet.
    fn drag_begin(&self, request: &Value, stamp: Stamp) -> Result<Dragged, String> {
        let state = self.state()?;
        let doc = &state.doc;
        let copy = flag(request, "copy");
        let (moving, covers) = if flag(request, "pixels") {
            let piece = lift(state, copy, self.session.tools.background).map_err(crate::engine_error)?;
            let covers = covers_of_pixels(doc, piece.layer);
            (Moving::Pixels(Box::new(piece)), covers)
        } else {
            let roots = match request.get("layers").and_then(Value::as_array) {
                Some(layers) => layers
                    .iter()
                    .map(|layer| {
                        layer.as_u64().map(LayerId).filter(|id| doc.layer(*id).is_some()).ok_or_else(|| invalid(format!("no layer {layer}")))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                None => state.selected_layers(),
            };
            let ids = move_targets(doc, &roots);
            if ids.is_empty() {
                return Err(invalid("no layer to move"));
            }
            let covers = covers_of_layers(doc, &ids);
            if copy {
                let (copied, ids) = with_copies(doc, &ids).map_err(crate::engine_error)?;
                (Moving::Layers { with_copies: Some(Box::new(copied)), ids }, covers)
            } else {
                (Moving::Layers { with_copies: None, ids }, covers)
            }
        };
        let still = covers.at(doc, (0, 0));
        Ok(Dragged { stamp, request: request.clone(), moving, covers, still, drawn: still, shown: doc.clone() })
    }

    /// Ends the preview of a move; answers the area to draw again from the document.
    pub fn drag_end(&mut self) -> [i32; 4] {
        let Some(dragged) = self.dragged.take() else { return [0; 4] };
        corners(both(dragged.drawn, dragged.still))
    }

    /// The document at the dragged offset, while the document it was dragged from is still there.
    pub(crate) fn dragged_document(&self) -> Option<&Document> {
        self.dragged.as_ref().filter(|dragged| Some(dragged.stamp) == self.stamp()).map(|dragged| &*dragged.shown)
    }
}
