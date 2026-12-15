//! Comment threads on the image (KitCommon CM-C): the shared `CommentThread` and `Comment` of
//! the document's replica, as the engine keeps them. A thread sits at a point of the image and may
//! name the layer it is about; a PSD file's notes (the `Anno` block) open as threads of one comment
//! each, and threads are written back as notes. Pure data; the commands live in the engine.

use kition_photo_color::Color;
use serde::{Deserialize, Serialize};

/// The object id of the image itself: a thread on the image (no layer) names it.
pub const IMAGE_OBJECT: &str = "image";

/// The colour a new thread's note icon gets in a PSD file (pale yellow).
pub const DEFAULT_THREAD_COLOR: Color = Color::rgb(1.0, 1.0, 0.51);

/// Where a thread is: a point of the image in document pixels (a PSD note's icon corner), on the
/// image or on the layers `ids` names (their object ids), with an optional short name of the place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadAnchor {
    /// The objects the thread is about: [`IMAGE_OBJECT`], or layers' object ids.
    pub ids: Vec<String>,
    /// `[x, y]` in document pixels.
    pub point: [f64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl ThreadAnchor {
    /// A thread on the image at `point`.
    pub fn on_image(point: [f64; 2]) -> Self {
        Self { ids: vec![IMAGE_OBJECT.to_owned()], point, label: None }
    }
}

/// One comment of a thread.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    /// Its object id in the document's replica.
    pub id: String,
    /// Who wrote it: a principal, or a file's own author name for a comment read from a file.
    pub author: String,
    /// Their display name when they wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub body: String,
    /// When it was written, ISO 8601 UTC (`2026-12-03T09:00:00Z`); left out when a file did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
}

/// A comment thread: its place, whether it is resolved, and its comments in order (the first
/// opened it). `color` and `popup` are what a PSD note shows it with (its icon's colour and its
/// popup rectangle `[left, top, right, bottom]`, all zero for the default place beside the icon).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommentThread {
    /// Its object id in the document's replica: what the comment commands name.
    pub id: String,
    pub anchor: ThreadAnchor,
    #[serde(default)]
    pub resolved: bool,
    pub comments: Vec<Comment>,
    #[serde(default = "default_color")]
    pub color: Color,
    #[serde(default, with = "crate::stored::named::ltrb_frame")]
    pub popup: [f64; 4],
}

fn default_color() -> Color {
    DEFAULT_THREAD_COLOR
}

impl CommentThread {
    /// A new thread at `anchor` opened by `first`.
    pub fn new(id: impl Into<String>, anchor: ThreadAnchor, first: Comment) -> Self {
        Self { id: id.into(), anchor, resolved: false, comments: vec![first], color: DEFAULT_THREAD_COLOR, popup: [0.0; 4] }
    }

    /// When it was opened: its first comment's `created` (empty without one).
    pub fn opened(&self) -> &str {
        self.comments.first().and_then(|comment| comment.created.as_deref()).unwrap_or("")
    }
}

/// The order threads are listed in, as the replica lists them: by when they were opened, then by id.
pub fn sort_threads(threads: &mut [CommentThread]) {
    threads.sort_by(|a, b| a.opened().cmp(b.opened()).then_with(|| a.id.cmp(&b.id)));
}

/// A new object id for a thread or a comment read from a file: a random UUID (version 4), in the
/// lowercase hyphenated form the replica keeps; `None` without entropy.
pub fn fresh_object_id() -> Option<String> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).ok()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Some(format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_ids_are_lowercase_uuids() {
        let id = fresh_object_id().unwrap();
        assert_eq!(id.len(), 36);
        assert_eq!(id.as_bytes()[14], b'4');
        assert!(id.chars().all(|c| c == '-' || c.is_ascii_digit() || c.is_ascii_lowercase()));
        assert_ne!(fresh_object_id(), Some(id));
    }

    #[test]
    fn threads_sort_by_when_they_were_opened() {
        let comment =
            |created: &str| Comment { id: format!("c{created}"), author: "a".into(), name: None, body: "b".into(), created: Some(created.into()) };
        let mut threads = vec![
            CommentThread::new("b", ThreadAnchor::on_image([0.0, 0.0]), comment("2026-02-01T00:00:00Z")),
            CommentThread::new("a", ThreadAnchor::on_image([0.0, 0.0]), comment("2026-02-01T00:00:00Z")),
            CommentThread::new("c", ThreadAnchor::on_image([0.0, 0.0]), comment("2025-01-01T00:00:00Z")),
        ];
        sort_threads(&mut threads);
        assert_eq!(threads.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["c", "a", "b"]);
        let back: CommentThread = serde_json::from_str(&serde_json::to_string(&threads[0]).unwrap()).unwrap();
        assert_eq!(back, threads[0]);
    }
}
