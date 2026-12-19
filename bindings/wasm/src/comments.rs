//! The comment commands' schemas and the objects their parameters name (KitCommon CM-C): the
//! engine runs them ([`kition_photo_engine::comments_cmds`]); here an agent and the editor's
//! frame learn their parameters (the frame passes `author` and `name` where the schema takes
//! them), and the premise guard which parameters name threads, comments and layers.

use kition_kit::KitCommand;
use serde_json::{Value, json};

fn text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn required(mut node: Value) -> Value {
    if let Some(fields) = node.as_object_mut() {
        fields.insert("required".into(), json!(true));
    }
    node
}

/// A Photo anchor (`kition_photo_engine::comments_cmds`): a point of the image, on the image or
/// about layers.
fn anchor() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "description": "Where the thread is: { ids?, point, label? }",
        "properties": {
            "ids": { "type": "array", "items": { "type": "string" }, "description": "What the thread is about: \"image\" (the default) or layers by their object ids" },
            "point": {
                "oneOf": [
                    { "type": "array", "items": { "type": "number" } },
                    { "type": "object", "additionalProperties": false, "properties": { "x": { "type": "number" }, "y": { "type": "number" } } },
                ],
                "required": true,
                "description": "Where its pin is, in image pixels: [x, y], or {x, y} as comment.list reads it",
            },
            "label": text("A short name of the place, shown with the thread"),
        },
    })
}

fn thread_id() -> Value {
    required(text("The thread's id, as comment.list answers it"))
}

fn author() -> Value {
    text("The principal writing it: the caller (by default)")
}

fn created() -> Value {
    text("When it was written, ISO 8601 UTC (now by default)")
}

/// The people a comment's text mentions (`kdm.CommentMentions`, KitCommon CM-C13), as the shared
/// comment commands take them.
fn mentions() -> Value {
    json!({
        "type": "array",
        "x-khp-type": "kdm.CommentMentions",
        "description": "The people its text mentions, in the order they appear: each one's `person` id, `name`, and the `@Name` it covers in `body` (`start`, `length`, in UTF-16 code units); left out when it mentions nobody",
        "items": {
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "person": { "type": "string", "required": true },
                "name": { "type": "string", "required": true },
                "start": { "type": "integer", "required": true },
                "length": { "type": "integer", "required": true },
            },
        },
    })
}

/// The schema of comment command `id`; `None` for any other command.
fn schema(id: &str) -> Option<Value> {
    Some(match id {
        "comment.list" => json!({
            "resolved": { "type": "boolean", "description": "Only resolved threads (true) or only open ones (false)" },
            "author": text("Only threads with a comment by this principal"),
        }),
        "comment.add" => json!({
            "anchor": required(anchor()),
            "body": required(text("The comment's text")),
            "mentions": mentions(),
            "author": author(),
            "name": text("The author's display name"),
            "created": created(),
            "color": json!({ "type": "object", "additionalProperties": true, "description": "The note icon's colour a PSD shows it with, a colour object such as {\"rgb\": \"#FFFF82\"} (pale yellow by default)" }),
        }),
        "comment.reply" => json!({
            "id": thread_id(),
            "body": required(text("The reply's text")),
            "mentions": mentions(),
            "author": author(),
            "name": text("The author's display name"),
            "created": created(),
        }),
        "comment.edit" => json!({
            "id": thread_id(),
            "comment": required(text("The comment's id")),
            "body": required(text("The comment's new text")),
            "mentions": mentions(),
            "author": author(),
        }),
        "comment.resolve" => json!({
            "id": thread_id(),
            "resolved": { "type": "boolean", "description": "false opens the thread again (true by default)" },
        }),
        "comment.move" => json!({ "id": thread_id(), "anchor": required(anchor()), "author": author() }),
        "comment.delete" => json!({ "id": thread_id(), "comment": text("The comment's id; the whole thread without it"), "author": author() }),
        _ => return None,
    })
}

/// The parameters of a comment command that name objects, and their types.
fn objects(id: &str) -> (&'static [&'static str], &'static [(&'static str, &'static [&'static str])]) {
    const THREAD: (&str, &[&str]) = ("id", &["CommentThread"]);
    const COMMENT: (&str, &[&str]) = ("comment", &["Comment"]);
    const LAYERS: (&str, &[&str]) = ("anchor.ids", &["Image", "Layer"]);
    match id {
        "comment.add" => (&["anchor.ids"], &[LAYERS]),
        "comment.move" => (&["id", "anchor.ids"], &[THREAD, LAYERS]),
        "comment.reply" | "comment.resolve" => (&["id"], &[THREAD]),
        "comment.edit" | "comment.delete" => (&["id", "comment"], &[THREAD, COMMENT]),
        _ => (&[], &[]),
    }
}

/// Sets the comment commands' schemas and object parameters.
pub fn declare(commands: &mut [KitCommand]) {
    for command in commands {
        let Some(schema) = schema(&command.id) else { continue };
        command.schema = Some(schema);
        let (objects, types) = objects(&command.id);
        command.objects = objects;
        command.object_types = types;
    }
}
