//! Comment threads on the image (KitCommon CM-C): the shared `CommentThread` and `Comment` of
//! the document's KDM state, as the engine keeps them. A thread sits at a point of the image and may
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
/// A thread on an area of the image (a selection's bounds) has that `area`; a thread on a type
/// layer's words carries them as its `quote`. The point of a thread on a layer keeps its place in
/// the layer's bounds as the layer moves or changes size ([`follow`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadAnchor {
    /// The objects the thread is about: [`IMAGE_OBJECT`], or layers' object ids.
    pub ids: Vec<String>,
    /// `[x, y]` in document pixels.
    pub point: [f64; 2],
    /// `[x, y, width, height]` in document pixels: the part of the image the thread is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<[f64; 4]>,
    /// The words of a type layer the thread is about, as they read when it was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl ThreadAnchor {
    /// A thread on the image at `point`.
    pub fn on_image(point: [f64; 2]) -> Self {
        Self { ids: vec![IMAGE_OBJECT.to_owned()], point, area: None, quote: None, label: None }
    }
}

/// `point` keeping its place in a box that went from `before` to `after` (`[x0, y0, x1, y1]`): the
/// same fraction of the box's width and height from its top-left corner, so a point on a corner
/// stays on that corner as the box moves and changes size. A box without size moves the point by
/// its top-left corner's move.
pub fn follow(point: [f64; 2], before: [f64; 4], after: [f64; 4]) -> [f64; 2] {
    let along = |p: f64, a0: f64, a1: f64, b0: f64, b1: f64| {
        let span = a1 - a0;
        if span.abs() < f64::EPSILON { p - a0 + b0 } else { b0 + (p - a0) / span * (b1 - b0) }
    };
    [along(point[0], before[0], before[2], after[0], after[2]), along(point[1], before[1], before[3], after[1], after[3])]
}

/// One comment of a thread.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    /// Its object id in the document's KDM state.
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
    /// The people its text mentions (`kdm.CommentMentions`, KitCommon CM-C13), in the order they
    /// appear; empty when it mentions nobody. A PSD note holds only the text, so a file gives none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<kition_kdm::comment::CommentMention>,
}

/// A comment thread: its place, whether it is resolved, and its comments in order (the first
/// opened it). `color` and `popup` are what a PSD note shows it with (its icon's colour and its
/// popup rectangle `[left, top, right, bottom]`, all zero for the default place beside the icon).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommentThread {
    /// Its object id in the document's KDM state: what the comment commands name.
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

/// The order threads are listed in, as the KDM state lists them: by when they were opened, then by id.
pub fn sort_threads(threads: &mut [CommentThread]) {
    threads.sort_by(|a, b| a.opened().cmp(b.opened()).then_with(|| a.id.cmp(&b.id)));
}

/// Writes the change of the threads from `before` to `after` into `threads`, another state of the same ones: what it
/// added, removed or set, and nothing else. A comment added to a thread that `threads` does not hold stands there in
/// that thread alone. `deleted` is the thread the change deleted as a whole. Any other thread that is gone went with
/// its last comment, so a comment only `threads` still holds of it stays; a thread left without a comment is gone.
pub fn carry(threads: &mut Vec<CommentThread>, before: &[CommentThread], after: &[CommentThread], deleted: Option<&str>) {
    fn set<T: Clone + PartialEq>(at: &mut T, before: &T, after: &T) {
        if before != after {
            at.clone_from(after);
        }
    }
    let holds = |comments: &[Comment], id: &str| comments.iter().any(|comment| comment.id == id);
    threads.retain(|thread| deleted != Some(thread.id.as_str()));
    for was in before {
        let Some(thread) = threads.iter_mut().find(|thread| thread.id == was.id) else { continue };
        let now = after.iter().find(|now| now.id == was.id);
        let kept = now.map_or(&[][..], |now| now.comments.as_slice());
        thread.comments.retain(|comment| holds(kept, &comment.id) || !holds(&was.comments, &comment.id));
        for comment in kept {
            match (was.comments.iter().find(|was| was.id == comment.id), thread.comments.iter_mut().find(|at| at.id == comment.id)) {
                (Some(was), Some(at)) => set(at, was, comment),
                (None, None) => thread.comments.push(comment.clone()),
                _ => {}
            }
        }
        if let Some(now) = now {
            set(&mut thread.anchor, &was.anchor, &now.anchor);
            set(&mut thread.resolved, &was.resolved, &now.resolved);
            set(&mut thread.color, &was.color, &now.color);
            set(&mut thread.popup, &was.popup, &now.popup);
        }
    }
    for now in after {
        if threads.iter().any(|thread| thread.id == now.id) {
            continue;
        }
        let was = before.iter().find(|was| was.id == now.id).map_or(&[][..], |was| was.comments.as_slice());
        let comments = now.comments.iter().filter(|comment| !holds(was, &comment.id)).cloned().collect();
        threads.push(CommentThread { comments, ..now.clone() });
    }
    threads.retain(|thread| !thread.comments.is_empty());
    sort_threads(threads);
}

/// A new object id for a thread or a comment read from a file: a random UUID (version 4), in the
/// lowercase hyphenated form the KDM state keeps; `None` without entropy.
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
    fn a_point_keeps_its_place_in_a_box() {
        // A move: the corner moves with it.
        assert_eq!(follow([110.0, 20.0], [10.0, 20.0, 110.0, 70.0], [40.0, 0.0, 140.0, 50.0]), [140.0, 0.0]);
        // Twice as wide and tall from the same top-left: the top-right corner stays the corner.
        assert_eq!(follow([110.0, 20.0], [10.0, 20.0, 110.0, 70.0], [10.0, 20.0, 210.0, 120.0]), [210.0, 20.0]);
        // A point inside stays at the same fraction.
        assert_eq!(follow([60.0, 45.0], [10.0, 20.0, 110.0, 70.0], [0.0, 0.0, 200.0, 100.0]), [100.0, 50.0]);
        // A box without width moves the point by its corner.
        assert_eq!(follow([5.0, 5.0], [5.0, 5.0, 5.0, 5.0], [8.0, 9.0, 8.0, 9.0]), [8.0, 9.0]);
    }

    fn said(id: &str, body: &str) -> Comment {
        Comment { id: id.into(), author: "a".into(), name: None, body: body.into(), created: None, mentions: Vec::new() }
    }

    /// A thread with the comments `said` in it, each named by its text.
    fn thread(id: &str, bodies: &[&str]) -> CommentThread {
        let mut thread = CommentThread::new(id, ThreadAnchor::on_image([1.0, 1.0]), said("", ""));
        thread.comments = bodies.iter().map(|body| said(body, body)).collect();
        thread
    }

    /// Another state of the threads takes what changed, and keeps what else is different in it.
    #[test]
    fn a_change_is_carried_into_another_state_of_the_threads() {
        let before = [thread("a", &["one"]), thread("b", &["gone"]), thread("d", &["later"])];
        let mut after = [thread("a", &["one", "reply"]), thread("c", &["new"]), thread("d", &["later"])];
        after[2].resolved = true;
        // The state as it was: "a" read otherwise, and "d" was not there yet.
        let mut earlier = vec![thread("a", &["one"]), thread("b", &["gone"])];
        earlier[0].comments[0].body = "Then".into();
        carry(&mut earlier, &before, &after, None);
        let mut kept = thread("a", &["one", "reply"]);
        kept.comments[0].body = "Then".into();
        assert_eq!(earlier, [kept, thread("c", &["new"])]);
        // A state before the thread was opened holds the reply alone, and nothing once that is deleted.
        let mut earlier = Vec::new();
        carry(&mut earlier, &[thread("a", &["one"])], &[thread("a", &["one", "reply"])], None);
        assert_eq!(earlier, [thread("a", &["reply"])]);
        carry(&mut earlier, &[thread("a", &["one", "reply"])], &[thread("a", &["one"])], None);
        assert_eq!(earlier, []);
    }

    /// Deleting a comment takes that one alone from another state, where the thread goes with its last comment and
    /// stays with one this state no longer has. Deleting the thread takes it from every state.
    #[test]
    fn a_deleted_comment_and_a_deleted_thread_are_told_apart() {
        // The thread's first comment is deleted; the other state had no other.
        let mut earlier = vec![thread("t", &["first"])];
        carry(&mut earlier, &[thread("t", &["first", "reply"])], &[thread("t", &["reply"])], None);
        assert_eq!(earlier, []);
        // Its only comment is deleted, and the thread with it; the other state had a reply too.
        let mut earlier = vec![thread("t", &["first", "reply"])];
        carry(&mut earlier, &[thread("t", &["first"])], &[], None);
        assert_eq!(earlier, [thread("t", &["reply"])]);
        // The thread is deleted.
        let mut earlier = vec![thread("t", &["first", "reply"])];
        carry(&mut earlier, &[thread("t", &["first"])], &[], Some("t"));
        assert_eq!(earlier, []);
    }

    #[test]
    fn threads_sort_by_when_they_were_opened() {
        let comment = |created: &str| Comment {
            id: format!("c{created}"),
            author: "a".into(),
            name: None,
            body: "b".into(),
            created: Some(created.into()),
            mentions: Vec::new(),
        };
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
