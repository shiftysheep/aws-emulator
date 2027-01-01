// SPDX-License-Identifier: CC0-1.0

//! What ONE turn of a submitted conversation may carry, beside what each of its
//! blocks says.
//!
//! # The rule this module implements
//!
//! A conversation is a sequence of TURNS, and a turn is everything one side says
//! before the other answers: `Messages` is a plain list of `Message`, so the
//! messages a request appends under one `ConversationRole` without the other side
//! speaking in between are one turn of that side
//! ([`turns`]).
//!
//! Inside one turn, a tool REQUEST and a tool RESULT cannot both appear. A
//! `toolUse` block is the model asking for a tool to be run, and a `toolResult`
//! block is the answer that run produced; the answer belongs to the side that ran
//! the tool, which is the other side of the conversation, so a turn that carries
//! both says a thing and its answer in the same breath and Amazon Bedrock refuses
//! it ([`SAME_TURN_TOOL_BLOCKS`]) rather than serving a conversation no model
//! could have produced. The refusal names the offending turn by the position of
//! its FIRST message in the submitted list, which is how a caller finds the
//! message it has to move the block out of.
//!
//! A message also carries a BOUNDED number of attachments of each kind: "you can
//! include up to 20 images" and "up to five documents"
//! (`smithy_query(query="doc",shape="Message",member="content")`), so a content
//! list carrying more attachments of a kind than the model reads is refused naming
//! that message's own `content`.
//!
//! Both Converse surfaces read this from here, so one conversation is accepted or
//! refused identically by `Converse` and `ConverseStream`.

use crate::ops::types::{ContentBlock, Message};

/// What a turn carrying both a tool request and a tool result is refused with.
///
/// Fixed text for this refusal class, with ONE variable part: the path of the
/// offending turn's own `content`, which is `messages.<index>` for the index of the
/// turn's first message in the submitted list.
pub const SAME_TURN_TOOL_BLOCKS: &str =
    "Tool use blocks and tool result blocks cannot be provided in the same turn.";

/// The refusal sentence for the turn whose first message is at `index`.
#[must_use]
pub fn same_turn_tool_blocks_message(index: usize) -> String {
    format!("messages.{index}.content: {SAME_TURN_TOOL_BLOCKS}")
}

/// `Err` with that sentence where one turn of `messages` carries both a tool
/// request and a tool result, and `Ok` otherwise.
///
/// The caller answers it with its own modelled `ValidationException` (400).
pub fn validate_turn_composition(messages: &[Message]) -> Result<(), String> {
    for message in messages {
        if let Some(refusal) = attachment_violation(message) {
            return Err(refusal.to_string());
        }
    }
    for (index, turn) in turns(messages) {
        let requests = turn
            .iter()
            .any(|message| carries(message, |block| matches!(block, ContentBlock::toolUse(_))));
        let results = turn
            .iter()
            .any(|message| carries(message, |block| matches!(block, ContentBlock::toolResult(_))));
        if requests && results {
            return Err(same_turn_tool_blocks_message(index));
        }
    }
    Ok(())
}

/// Whether one message carries a block `wanted` accepts.
fn carries(message: &Message, wanted: impl Fn(&ContentBlock) -> bool) -> bool {
    message.content.iter().any(wanted)
}

/// The most IMAGES one message's content may carry: "you can include up to 20
/// images" (`smithy_query(query="doc",shape="Message",member="content")`).
pub const MAX_IMAGES_PER_MESSAGE: usize = 20;

/// The most DOCUMENTS one message's content may carry: "you can include up to five
/// documents" (the same member's documentation).
pub const MAX_DOCUMENTS_PER_MESSAGE: usize = 5;

/// What a message carrying more IMAGES than the model reads is refused with.
///
/// Fixed text for this refusal class — it names neither the message nor the count
/// submitted, so the wording is the whole requirement — closing on the published
/// restriction itself, "you can include up to 20 images"
/// (`smithy_query(query="doc",shape="Message",member="content")`).
pub const TOO_MANY_IMAGES_MESSAGE: &str =
    "Too many images in the request. You can include up to 20 images.";

/// What a message carrying more DOCUMENTS than the model reads is refused with,
/// closing on that member's other published restriction, "you can include up to
/// five documents".
pub const TOO_MANY_DOCUMENTS_MESSAGE: &str =
    "Too many documents in the request. You can include up to five documents.";

/// The refusal one message earns for the first kind of attachment it carries more
/// of than the model reads, or `None` when it is inside every published limit.
///
/// Counted over the message's OWN content list, which is what the member's
/// documentation bounds, and over the attachments as the request carries them — a
/// block referring to its payload by location counts like one carrying it inline,
/// since the model reads the same attachment either way.
fn attachment_violation(message: &Message) -> Option<&'static str> {
    let counted = |wanted: fn(&ContentBlock) -> bool| {
        message.content.iter().filter(|block| wanted(block)).count()
    };
    if counted(|block| matches!(block, ContentBlock::Image(_))) > MAX_IMAGES_PER_MESSAGE {
        return Some(TOO_MANY_IMAGES_MESSAGE);
    }
    if counted(|block| matches!(block, ContentBlock::Document(_))) > MAX_DOCUMENTS_PER_MESSAGE {
        return Some(TOO_MANY_DOCUMENTS_MESSAGE);
    }
    None
}

/// The turns `messages` is, each as (the index of its first message, its messages).
///
/// A turn is the run of consecutive messages carrying one `ConversationRole`: the
/// other side speaking is what ends it, so appending two messages under the same
/// role before the other side answers appends to one turn rather than starting a
/// second.
#[must_use]
pub fn turns(messages: &[Message]) -> Vec<(usize, &[Message])> {
    let mut turns = Vec::new();
    let mut start = 0usize;
    while let Some(first) = messages.get(start) {
        let mut end = start + 1;
        while messages
            .get(end)
            .is_some_and(|message| message.role == first.role)
        {
            end += 1;
        }
        turns.push((start, messages.get(start..end).unwrap_or_default()));
        start = end;
    }
    turns
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{ToolResultBlock, ToolUseBlock};

    /// A message of `role` carrying `blocks`.
    fn message(role: &str, blocks: Vec<ContentBlock>) -> Message {
        Message {
            role: role.to_string(),
            content: blocks,
        }
    }

    fn text(words: &str) -> ContentBlock {
        ContentBlock::Text(words.to_string())
    }

    fn tool_use(id: &str) -> ContentBlock {
        ContentBlock::toolUse(ToolUseBlock {
            tool_use_id: id.to_string(),
            name: "top_song".to_string(),
            input: ::aws_smithy_types::Document::Null,
            r#type: None,
        })
    }

    fn tool_result(id: &str) -> ContentBlock {
        ContentBlock::toolResult(ToolResultBlock {
            tool_use_id: id.to_string(),
            content: Vec::new(),
            status: None,
            r#type: None,
        })
    }

    /// One case of [`consecutive_messages_of_one_role_are_one_turn`]: the roles
    /// submitted, and the turns they are as (the index of each turn's first
    /// message, how many messages it holds).
    struct TurnsCase {
        case: &'static str,
        roles: Vec<&'static str>,
        expected: Vec<(usize, usize)>,
    }

    /// RULE: the messages appended under one role without the other side speaking
    /// are ONE turn.
    #[test]
    fn consecutive_messages_of_one_role_are_one_turn() {
        let row = |case, roles: Vec<&'static str>, expected: Vec<(usize, usize)>| TurnsCase {
            case,
            roles,
            expected,
        };
        let rows = vec![
            row("no message at all", vec![], vec![]),
            row("one turn", vec!["user"], vec![(0, 1)]),
            row(
                "a user turn and the model's answer",
                vec!["user", "assistant"],
                vec![(0, 1), (1, 1)],
            ),
            row(
                "two messages appended under one role",
                vec!["user", "assistant", "assistant"],
                vec![(0, 1), (1, 2)],
            ),
            row(
                "a role repeated after the other side spoke",
                vec!["user", "assistant", "user", "user", "assistant"],
                vec![(0, 1), (1, 1), (2, 2), (4, 1)],
            ),
        ];
        for TurnsCase {
            case,
            roles,
            expected,
        } in rows
        {
            let messages: Vec<Message> = roles
                .iter()
                .map(|role| message(role, vec![text("hello")]))
                .collect();
            let actual: Vec<(usize, usize)> = turns(&messages)
                .into_iter()
                .map(|(index, turn)| (index, turn.len()))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: one turn may not carry both a tool request and a tool result, and the
    /// refusal names that turn's own first message.
    #[test]
    fn a_turn_carries_either_tool_requests_or_tool_results() {
        // (case, the conversation, the refusal owed)
        let rows: Vec<(&str, Vec<Message>, Option<String>)> = vec![
            (
                "the tool round trip, the result under the other side",
                vec![
                    message("user", vec![text("Which song?")]),
                    message("assistant", vec![tool_use("tooluse_1")]),
                    message("user", vec![tool_result("tooluse_1")]),
                ],
                None,
            ),
            (
                "the result appended under the side that asked",
                vec![
                    message("user", vec![text("Which song?")]),
                    message("assistant", vec![tool_use("tooluse_1")]),
                    message("assistant", vec![tool_result("tooluse_1")]),
                ],
                Some(same_turn_tool_blocks_message(1)),
            ),
            (
                "both blocks inside one message",
                vec![
                    message("user", vec![text("Which song?")]),
                    message(
                        "assistant",
                        vec![tool_use("tooluse_1"), tool_result("tooluse_1")],
                    ),
                ],
                Some(same_turn_tool_blocks_message(1)),
            ),
            (
                "both blocks inside one USER turn",
                vec![message(
                    "user",
                    vec![tool_use("tooluse_1"), tool_result("tooluse_1")],
                )],
                Some(same_turn_tool_blocks_message(0)),
            ),
            (
                "a second round trip, the second one wrong",
                vec![
                    message("user", vec![text("Which song?")]),
                    message("assistant", vec![tool_use("tooluse_1")]),
                    message("user", vec![tool_result("tooluse_1")]),
                    message("assistant", vec![tool_use("tooluse_2")]),
                    message("assistant", vec![tool_result("tooluse_2")]),
                ],
                Some(same_turn_tool_blocks_message(3)),
            ),
            (
                "a conversation carrying no tool block at all",
                vec![
                    message("user", vec![text("Hello.")]),
                    message("assistant", vec![text("Hello to you.")]),
                ],
                None,
            ),
            (
                "two tool requests in one turn",
                vec![
                    message("user", vec![text("Which songs?")]),
                    message("assistant", vec![tool_use("tooluse_1")]),
                    message("assistant", vec![tool_use("tooluse_2")]),
                ],
                None,
            ),
            (
                "two tool results in one turn",
                vec![
                    message("user", vec![text("Which songs?")]),
                    message(
                        "assistant",
                        vec![tool_use("tooluse_1"), tool_use("tooluse_2")],
                    ),
                    message("user", vec![tool_result("tooluse_1")]),
                    message("user", vec![tool_result("tooluse_2")]),
                ],
                None,
            ),
        ];
        for (case, messages, expected) in rows {
            let actual = validate_turn_composition(&messages).err();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
