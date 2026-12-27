//! The comment commands as every kit offers them (KitCommon CM-C): their words, parameters and answers are
//! kition-sdk's (`kition_kit::comments::commands`), with the places a thread may be on an image
//! ([`PhotoAnchors`]). The engine runs them ([`kition_photo_engine::comments_cmds`]).

use kition_kit::KitCommand;
use kition_photo_engine::comments_cmds::PhotoAnchors;
use serde_json::{Value, json};

/// What an image adds to the shared description of `id`; `agent`: as an agent reads it.
fn more(id: &str, agent: bool) -> &'static str {
    match id {
        "comment.list" if agent => " A thread whose layers are all gone is `orphaned`.",
        "comment.list" => {
            " An anchor about layers has their numbers in `layers` beside their object ids; a thread whose layers are all gone is `orphaned`."
        }
        "comment.add" => " A thread sits beside the image; a PSD saves it as a note.",
        _ => "",
    }
}

/// Describes the comment commands of `commands`, for the person's editor or (`agent`) for an agent.
pub fn declare(commands: &mut [KitCommand], agent: bool) {
    for shared in kition_kit::comments::commands(&PhotoAnchors { agent, ..Default::default() }) {
        let Some(command) = commands.iter_mut().find(|command| command.id == shared.id) else { continue };
        command.description = shared.description + more(&shared.id, agent);
        command.params = shared.params;
        command.schema = shared.schema;
        command.output_schema = shared.output_schema;
        if command.id == "comment.add"
            && !agent
            && let Some(Value::Object(schema)) = command.schema.as_mut()
        {
            schema.insert(
                "color".into(),
                json!({ "type": "object", "additionalProperties": true, "description": "The note icon's colour a PSD shows it with, a colour object such as {\"rgb\": \"#FFFF82\"} (pale yellow by default)" }),
            );
        }
    }
}
