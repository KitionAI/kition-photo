//! Each person's own view of a document, which the KDM state does not hold: whether a group is
//! expanded in the Layers panel, the timeline's playhead, and
//! which layer comp was applied last (with the Last Document State it saved). A read of the
//! KDM state keeps the view's own; a fresh read starts them as a new document would.

use std::collections::HashMap;

use kition_photo_doc::{Document, Layer, LayerContent, LayerId, MAX_GROUP_DEPTH};

fn groups(layers: &[Layer], out: &mut HashMap<LayerId, bool>, depth: usize) {
    if depth > MAX_GROUP_DEPTH {
        return;
    }
    for layer in layers {
        if let LayerContent::Group(group) = &layer.content {
            out.insert(layer.id, group.expanded);
            groups(&group.children, out, depth + 1);
        }
    }
}

fn set_groups(layers: &mut [Layer], expanded: &dyn Fn(LayerId) -> Option<bool>, depth: usize) {
    if depth > MAX_GROUP_DEPTH {
        return;
    }
    for layer in layers {
        let id = layer.id;
        if let LayerContent::Group(group) = &mut layer.content {
            if let Some(value) = expanded(id) {
                group.expanded = value;
            }
            set_groups(&mut group.children, expanded, depth + 1);
        }
    }
}

/// Puts `previous`'s view state on `document`, read again from the KDM state.
pub(crate) fn carry(previous: &Document, document: &mut Document) {
    let mut expanded = HashMap::new();
    groups(&previous.layers, &mut expanded, 0);
    set_groups(&mut document.layers, &|id| expanded.get(&id).copied(), 0);
    if let (Some(timeline), Some(before)) = (document.timeline.as_mut(), previous.timeline.as_ref()) {
        timeline.current = before.current.min(timeline.duration.saturating_sub(1));
    }
    document.last_applied_comp = previous.last_applied_comp.filter(|id| document.layer_comps.iter().any(|comp| comp.id == *id));
    document.last_document_state.clone_from(&previous.last_document_state);
}

/// `document` with no view state of its own (nor its file title): what two views of one KDM state
/// must agree on.
pub(crate) fn shared(document: &Document) -> Document {
    let mut document = document.clone();
    document.name = String::new();
    set_groups(&mut document.layers, &|_| Some(true), 0);
    if let Some(timeline) = document.timeline.as_mut() {
        timeline.current = 0;
    }
    document.last_applied_comp = None;
    document.last_document_state = None;
    document
}
