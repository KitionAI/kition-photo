//! The image's comment threads as the shared `CommentThread` and `Comment` objects
//! (`kition_kit::kdm::comment`, KitModel M23): beside the content, nothing in it points at them,
//! so a person who may only comment changes only them. A thread object has the id the engine gave
//! the thread ([`kition_photo_doc::CommentThread::id`]), and each comment the id of its comment,
//! so every KDM state names them alike. Photo adds two optional fields to a thread: the `color` and
//! `popup` a PSD note shows it with.
//!
//! The anchor is KitCommon's (CM-C3): `{ ids, point: { x, y }, quote?, label? }`, `ids` the image's
//! id or layers' object ids, `point` in document pixels, `quote` a type layer's words; Photo adds
//! `area: { x, y, width, height }`, the part of the image a thread on a selection is about.

use std::collections::{HashMap, HashSet};

use kition_kit::comments::{Anchors, COMMENT, Caller, THREAD};
use kition_kit::kdm::comment::{self, COMMENT_THREAD_TYPE, COMMENT_TYPE};
use kition_kit::kdm::comments_part::KitionComments;
use kition_kit::kdm::{KdmError, KdmState, ObjectId, Origin, Tx};
use kition_kit::session::KitError;
use kition_photo_color::{ColorMode, SampleType};
use kition_photo_doc::comments::{DEFAULT_THREAD_COLOR, IMAGE_OBJECT, sort_threads};
use kition_photo_doc::{Color, Comment, CommentThread, Document, Size, ThreadAnchor};
use serde_json::{Map, Value, json};

use crate::lists::{set_if, splice_text};
use crate::{PhotoSession, kdm_err, kit_err};

type KdmResult<T> = Result<T, KdmError>;

/// A thread's anchor as the KDM state keeps it.
pub fn anchor_json(anchor: &ThreadAnchor) -> Value {
    let mut out = json!({ "ids": anchor.ids, "point": { "x": anchor.point[0], "y": anchor.point[1] } });
    if let Some(fields) = out.as_object_mut() {
        if let Some([x, y, width, height]) = anchor.area {
            fields.insert("area".into(), json!({ "x": x, "y": y, "width": width, "height": height }));
        }
        if let Some(quote) = &anchor.quote {
            fields.insert("quote".into(), json!(quote));
        }
        if let Some(label) = &anchor.label {
            fields.insert("label".into(), json!(label));
        }
    }
    out
}

/// The anchor a stored value names: the image and its origin for whatever it does not say.
pub fn anchor_of(value: &Value) -> ThreadAnchor {
    let ids: Vec<String> =
        value.get("ids").and_then(Value::as_array).map(|ids| ids.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default();
    let number = |key: &str| {
        value.get("point").and_then(|point| point.get(key).or_else(|| point.get(usize::from(key == "y")))).and_then(Value::as_f64).unwrap_or(0.0)
    };
    let area = value.get("area").and_then(|area| {
        let member = |key: &str| area.get(key).and_then(Value::as_f64);
        Some([member("x")?, member("y")?, member("width")?, member("height")?])
    });
    ThreadAnchor {
        ids: if ids.is_empty() { vec![IMAGE_OBJECT.to_owned()] } else { ids },
        point: [number("x"), number("y")],
        area,
        quote: value.get("quote").and_then(Value::as_str).map(str::to_owned),
        label: value.get("label").and_then(Value::as_str).map(str::to_owned),
    }
}

/// The threads of `now` (the document's, as its file's notes gave them) with what a note cannot hold
/// given back from the comments part `part` the host stored with the file: each thread the part
/// holds under the same id, still written as the same note
/// (`kition_photo_io::annotations_map::keep_stored_threads`), takes its anchor (layers, area,
/// quote, label), whether it is resolved, and its comments apart. `object_of` gives the object id
/// of the layer a number names, for a layer whose object id the part knew is not in this KDM state
/// (a PSD read anew gives its layers new ones, and keeps their numbers); a thread whose layers are
/// all gone keeps the ids it had and reads as orphaned.
pub(crate) fn given_back(
    now: &[CommentThread],
    part: &KitionComments,
    known: impl Fn(&str) -> bool,
    object_of: impl Fn(u64) -> Option<String>,
) -> Vec<CommentThread> {
    let stored: Vec<CommentThread> = part
        .threads
        .iter()
        .filter_map(|thread| {
            // The note's own colour and popup are the file's.
            let read = now.iter().find(|read| thread.id.strip_prefix(THREAD) == Some(read.id.as_str()))?;
            let mut anchor = anchor_of(&thread.anchor);
            if !anchor.ids.iter().all(|id| id == IMAGE_OBJECT || known(id)) {
                let numbers = thread.anchor.get("layers").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64);
                let found: Vec<String> = numbers.filter_map(&object_of).collect();
                if !found.is_empty() {
                    anchor.ids = found;
                }
            }
            let comments = thread
                .comments
                .iter()
                .map(|comment| {
                    Some(Comment {
                        id: comment.id.strip_prefix(COMMENT)?.to_owned(),
                        author: comment.author.clone(),
                        name: comment.name.clone(),
                        body: comment.body.clone(),
                        created: comment.created.clone(),
                        mentions: comment.mentions.clone(),
                    })
                })
                .collect::<Option<Vec<Comment>>>()?;
            Some(CommentThread { id: read.id.clone(), anchor, resolved: thread.resolved, comments, color: read.color, popup: read.popup })
        })
        .collect();
    let mut after = now.to_vec();
    kition_photo_io::annotations_map::keep_stored_threads(&stored, &mut after);
    after
}

fn thread_fields(thread: &CommentThread) -> KdmResult<Map<String, Value>> {
    let mut fields = Map::new();
    fields.insert("anchor".into(), anchor_json(&thread.anchor));
    fields.insert("resolved".into(), Value::Bool(thread.resolved));
    fields.insert("color".into(), kition_photo_doc::stored::to_value(&thread.color).map_err(kdm_err)?);
    fields.insert(
        "popup".into(),
        kition_photo_doc::stored::named::ltrb_frame::serialize(&thread.popup, serde_json::value::Serializer).map_err(kdm_err)?,
    );
    Ok(fields)
}

fn comment_fields(comment: &Comment) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert("author".into(), json!(comment.author));
    if let Some(name) = &comment.name {
        fields.insert("name".into(), json!(name));
    }
    if let Some(created) = &comment.created {
        fields.insert("created".into(), json!(created));
    }
    if !comment.mentions.is_empty() {
        fields.insert("mentions".into(), json!(comment.mentions));
    }
    fields
}

fn create_comment(tx: &mut Tx<'_>, comment: &Comment) -> KdmResult<ObjectId> {
    let id = tx.create_with_id(COMMENT_TYPE, &ObjectId::from_string(comment.id.clone()), comment_fields(comment))?;
    if !comment.body.is_empty() {
        tx.text_insert(&id, "body", 0, &comment.body)?;
    }
    Ok(id)
}

fn create_thread(tx: &mut Tx<'_>, thread: &CommentThread) -> KdmResult<()> {
    let id = tx.create_with_id(COMMENT_THREAD_TYPE, &ObjectId::from_string(thread.id.clone()), thread_fields(thread)?)?;
    for (index, comment) in thread.comments.iter().enumerate() {
        let made = create_comment(tx, comment)?;
        tx.list_insert(&id, "comments", index, &made)?;
    }
    Ok(())
}

fn update_comment(tx: &mut Tx<'_>, before: &Comment, after: &Comment) -> KdmResult<bool> {
    let id = ObjectId::from_string(after.id.clone());
    let (old, new) = (comment_fields(before), comment_fields(after));
    let mut wrote = false;
    for (field, value) in new {
        wrote |= set_if(tx, &id, &field, old.get(&field).unwrap_or(&Value::Null), value)?;
    }
    if before.name.is_some() && after.name.is_none() {
        tx.set(&id, "name", Value::Null)?;
        wrote = true;
    }
    if !before.mentions.is_empty() && after.mentions.is_empty() {
        tx.set(&id, "mentions", Value::Null)?;
        wrote = true;
    }
    wrote |= splice_text(tx, &id, "body", &before.body, &after.body)?;
    Ok(wrote)
}

fn update_thread(tx: &mut Tx<'_>, before: &CommentThread, after: &CommentThread) -> KdmResult<bool> {
    let id = ObjectId::from_string(after.id.clone());
    let (old, new) = (thread_fields(before)?, thread_fields(after)?);
    let mut wrote = false;
    for (field, value) in new {
        wrote |= set_if(tx, &id, &field, old.get(&field).unwrap_or(&Value::Null), value)?;
    }
    // Comments gone: out of the list and deleted.
    let kept: HashSet<&str> = after.comments.iter().map(|comment| comment.id.as_str()).collect();
    let stored = tx.list_items(&id, "comments")?;
    for (index, object) in stored.iter().enumerate().rev() {
        if !kept.contains(object.as_str()) {
            tx.list_remove(&id, "comments", index)?;
            if tx.exists(object) {
                tx.delete(object)?;
            }
            wrote = true;
        }
    }
    // Comments changed in place, and new ones at their place.
    let previous: HashMap<&str, &Comment> = before.comments.iter().map(|comment| (comment.id.as_str(), comment)).collect();
    for (index, comment) in after.comments.iter().enumerate() {
        let object = ObjectId::from_string(comment.id.clone());
        match previous.get(comment.id.as_str()) {
            Some(prior) if tx.exists(&object) => wrote |= update_comment(tx, prior, comment)?,
            _ => {
                let made = create_comment(tx, comment)?;
                let at = index.min(tx.list_items(&id, "comments")?.len());
                tx.list_insert(&id, "comments", at, &made)?;
                wrote = true;
            }
        }
    }
    Ok(wrote)
}

/// Writes what differs between `before`'s threads and `after`'s (matched by id). Answers whether
/// it wrote.
pub(crate) fn write_changes(tx: &mut Tx<'_>, before: &[CommentThread], after: &[CommentThread]) -> KdmResult<bool> {
    if before == after {
        return Ok(false);
    }
    let mut wrote = false;
    let wanted: HashSet<&str> = after.iter().map(|thread| thread.id.as_str()).collect();
    for thread in before {
        let id = ObjectId::from_string(thread.id.clone());
        if !wanted.contains(thread.id.as_str()) && tx.exists(&id) {
            comment::delete_thread(tx, &id)?;
            wrote = true;
        }
    }
    let previous: HashMap<&str, &CommentThread> = before.iter().map(|thread| (thread.id.as_str(), thread)).collect();
    for thread in after {
        let id = ObjectId::from_string(thread.id.clone());
        match previous.get(thread.id.as_str()) {
            Some(prior) if tx.exists(&id) => wrote |= update_thread(tx, prior, thread)?,
            _ => {
                create_thread(tx, thread)?;
                wrote = true;
            }
        }
    }
    Ok(wrote)
}

/// The document's threads as the KDM state holds them, in its order.
pub(crate) fn read(kdm_state: &KdmState) -> KdmResult<Vec<CommentThread>> {
    let mut threads: Vec<CommentThread> = comment::threads(kdm_state)?
        .into_iter()
        .map(|thread| {
            let id = thread.id.clone();
            let color = kdm_state
                .get(&id, "color")
                .ok()
                .filter(|value| !value.is_null())
                .and_then(|value| kition_photo_doc::stored::from_value::<Color>(value).ok());
            let popup = kdm_state.get(&id, "popup").ok().and_then(|value| kition_photo_doc::stored::named::ltrb_frame::deserialize(value).ok());
            CommentThread {
                id: id.as_str().to_owned(),
                anchor: anchor_of(&thread.anchor),
                resolved: thread.resolved,
                comments: thread
                    .comments
                    .into_iter()
                    .map(|comment| Comment {
                        id: comment.id.as_str().to_owned(),
                        author: comment.author,
                        name: comment.name,
                        body: comment.body,
                        created: comment.created,
                        mentions: comment.mentions,
                    })
                    .collect(),
                color: color.unwrap_or(DEFAULT_THREAD_COLOR),
                popup: popup.unwrap_or_default(),
            }
        })
        .collect();
    sort_threads(&mut threads);
    Ok(threads)
}

/// Runs the comment write `command` (`kition_kit::comments::write`, every kit's) on `threads`, an image's, and
/// answers what it does with the threads as it leaves them, in their order. The threads alone are written, in a
/// KDM state of their own, so an image that has made none yet takes comments; the engine takes them over as an edit
/// of the image. What a PSD note shows a thread with stays as it was.
pub fn written(
    threads: &[CommentThread],
    command: &str,
    params: &Value,
    caller: &Caller,
    anchors: &dyn Anchors,
) -> Result<(Value, Vec<CommentThread>), KitError> {
    let mut image = Document::new(String::new(), Size::new(1, 1), ColorMode::Rgb, SampleType::U8);
    image.comments = threads.to_vec();
    let mut state = PhotoSession::create(&image)?.into_kdm_state();
    let mut refused = None;
    let answer = state.transact(&Origin::system("comments"), |tx| {
        kition_kit::comments::write(tx, command, params, caller, anchors).map_err(|error| {
            let message = error.to_string();
            refused = Some(error);
            KdmError::Engine(message)
        })
    });
    if let Some(refused) = refused {
        return Err(refused);
    }
    let answer = answer.map_err(kit_err)?;
    let mut after = read(&state).map_err(kit_err)?;
    for thread in &mut after {
        let Some(before) = threads.iter().find(|before| before.id == thread.id) else { continue };
        (thread.color, thread.popup) = (before.color.clone(), before.popup);
    }
    Ok((answer, after))
}

/// Whether `id` is a thread or a comment: one the KDM state holds, or one `known` held.
pub(crate) fn is_comment_object(kdm_state: &KdmState, known: &[CommentThread], id: &ObjectId) -> bool {
    match kdm_state.object_type(id) {
        Ok(ty) => comment::is_comment_type(&ty),
        Err(_) => known.iter().any(|thread| thread.id == id.as_str() || thread.comments.iter().any(|comment| comment.id == id.as_str())),
    }
}
