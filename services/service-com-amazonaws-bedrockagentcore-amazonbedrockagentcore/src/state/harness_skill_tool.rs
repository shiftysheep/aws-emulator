// SPDX-License-Identifier: CC0-1.0

//! The LOAD of a skill, as the caller of an invocation is told about it: the tool call the
//! harness's own runtime carried out to get the skill's documents, and the result it produced.
//!
//! A skill is "a skill available to the agent" and names where that agent FETCHES its
//! instructions from, so getting them is work the RUNTIME does on the agent's behalf rather than
//! something it asks the caller for: the fetch is made with the harness's execution role
//! ([`super::fetched_skills`]) and it has already happened by the time the agent loop runs. A
//! caller therefore learns about it the way it learns about any tool call that was carried out —
//! as a call and the result it produced — and not as a request it is expected to answer: the
//! stream carries the call as a `toolUse` content block of `server_tool_use` kind
//! ([`SERVER_TOOL_USE_TYPE`], the member of `HarnessToolUseType` for a tool the server itself
//! runs) and then the documents the fetch read as the `toolResult` content block answering it
//! ([`crate::ops::invoke_harness`]).
//!
//! What such a result CARRIES is the skill document itself, byte for byte as the object store
//! served it: the whole contract of a skill is what its document says, so a caller that
//! configured one is told what the agent was given rather than a summary of it or a notice that
//! something was loaded. Nothing is reported for a skill the fetch read nothing under: a load
//! that produced no document is no result.

/// The tool one skill is loaded by, which is the tool the stream reports the load under.
///
/// `HarnessSkill` and `HarnessSkills` model where a skill stands, and no shape of this API names
/// the tool that reads them, so the name is the runtime's own: the plural noun the API itself
/// calls these resources by (`skills`), which is what a client sees a load of one reported as.
pub const SKILLS_TOOL_NAME: &str = "skills";

/// `HarnessToolUseType` for a tool the SERVER runs itself, rather than one it requests of the
/// caller or one an MCP server serves (source: `smithy_query(query="shape",
/// shape="HarnessToolUseType")`, values `tool_use | server_tool_use | mcp_tool_use`).
///
/// A skill's documents are read by the harness's own runtime, under the harness's own execution
/// role, so a load of one is a call of that kind and never a request the caller answers.
pub const SERVER_TOOL_USE_TYPE: &str = "server_tool_use";

/// The member a load of a skill names the URI it read in the arguments it was made with: the
/// `uri` of `HarnessSkillS3Source`, "the S3 URI pointing to the skill directory" (source:
/// `smithy_query(query="shape", shape="HarnessSkillS3Source")`), which is the member the
/// invocation configured the skill with.
const SKILL_URI_ARGUMENT: &str = "uri";

/// One load of a skill the runtime carried out: the call, and the documents it produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillsToolRun {
    /// The id the call is reported under, which the result answering it carries.
    pub tool_use_id: String,
    /// The tool that was called ([`SKILLS_TOOL_NAME`]).
    pub name: String,
    /// The skill URI the call was made for, which is the argument it carried.
    pub uri: String,
    /// How the call ended, as `HarnessToolUseStatus` spells it: a load composed here read at
    /// least one document, so it produced the result it was made for.
    pub status: String,
    /// The documents the load read, in the order the fetch read them — the content of the
    /// result, each one a text block of it.
    pub documents: Vec<String>,
}

impl SkillsToolRun {
    /// The arguments the call was made with: the skill URI it was asked to load.
    pub fn input_json(&self) -> ::serde_json::Value {
        ::serde_json::json!({ SKILL_URI_ARGUMENT: self.uri })
    }
}

/// The loads of the skills tool one invocation carried out, in the order the skills are
/// configured in.
///
/// One run per skill the fetch really READ a document under ([`super::FetchedSkill`]): a skill
/// this emulator does not reach, and a URI the object store holds nothing under, were loaded by
/// no call and are reported by none.
///
/// `seq` is the invocation's own sequence value, which the ids are minted from
/// ([`skill_tool_use_id`]).
pub fn skills_tool_runs(fetched: &[super::FetchedSkill], seq: u64) -> Vec<SkillsToolRun> {
    fetched
        .iter()
        .enumerate()
        .map(|(ordinal, skill)| SkillsToolRun {
            tool_use_id: skill_tool_use_id(seq, ordinal),
            name: SKILLS_TOOL_NAME.to_string(),
            uri: skill.uri.clone(),
            status: super::HARNESS_TOOL_RESULT_STATUS_SUCCESS.to_string(),
            documents: skill.documents.clone(),
        })
        .collect()
}

/// The id one load of a skill is reported under: the id this invocation's tool calls are minted
/// from ([`super::mint_tool_use_id`]) followed by the ordinal of the skill that was loaded, so
/// no two loads of one invocation — and no load and the request a turn of it makes — carry the
/// same id.
///
/// `HarnessToolUseId` is `@length(1..64)` `@pattern(^[a-zA-Z0-9_-]+$)` (source:
/// `smithy_query(query="shape", shape="HarnessToolResultBlockStart")`), which both parts
/// satisfy.
fn skill_tool_use_id(seq: u64, ordinal: usize) -> String {
    format!("{}_skill{ordinal}", super::mint_tool_use_id(seq))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::FetchedSkill;

    /// RULE: every skill the fetch read a document under is reported as one load of the skills
    /// tool — the URI it was asked for, the documents it produced, and the status of a call that
    /// produced them — under an id no other call of the invocation carries.
    ///
    /// The rows span what the rule generalises over: how many documents stood under one skill's
    /// URI, and how many skills one invocation loaded.
    #[test]
    fn every_read_skill_is_reported_as_one_load_carrying_its_documents() {
        let rows: Vec<(&str, Vec<FetchedSkill>)> = vec![
            (
                "one skill of one document",
                vec![FetchedSkill {
                    uri: "s3://skills/harbor-lookout/".to_string(),
                    documents: vec!["state the berth first".to_string()],
                }],
            ),
            (
                "one skill of three documents",
                vec![FetchedSkill {
                    uri: "s3://skills/harbor-lookout/".to_string(),
                    documents: vec![
                        "state the berth first".to_string(),
                        "then the draught".to_string(),
                        "then the tide window".to_string(),
                    ],
                }],
            ),
            (
                "two skills",
                vec![
                    FetchedSkill {
                        uri: "s3://skills/harbor-lookout/".to_string(),
                        documents: vec!["state the berth first".to_string()],
                    },
                    FetchedSkill {
                        uri: "s3://skills/tide-tables/".to_string(),
                        documents: vec!["read the tide table".to_string()],
                    },
                ],
            ),
        ];
        for (case, fetched) in rows {
            let runs = skills_tool_runs(&fetched, 42);
            assert_eq!(
                runs.len(),
                fetched.len(),
                "case {case:?}: expected one load per read skill, got {runs:?}"
            );
            let mut ids: Vec<&str> = Vec::new();
            for (skill, run) in fetched.iter().zip(&runs) {
                assert_eq!(
                    (
                        run.name.as_str(),
                        run.uri.as_str(),
                        run.status.as_str(),
                        &run.documents
                    ),
                    (
                        SKILLS_TOOL_NAME,
                        skill.uri.as_str(),
                        super::super::HARNESS_TOOL_RESULT_STATUS_SUCCESS,
                        &skill.documents
                    ),
                    "case {case:?}: expected the load of {:?} to carry its own documents, got \
                     {run:?}",
                    skill.uri
                );
                assert_eq!(
                    run.input_json(),
                    ::serde_json::json!({"uri": skill.uri}),
                    "case {case:?}: expected the load to be made for the URI it was configured \
                     with, got {:?}",
                    run.input_json()
                );
                ids.push(run.tool_use_id.as_str());
            }
            let mut unique = ids.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(
                unique.len(),
                ids.len(),
                "case {case:?}: expected every load to carry its own id, got {ids:?}"
            );
            assert!(
                ids.iter()
                    .all(|id| *id != super::super::mint_tool_use_id(42)),
                "case {case:?}: expected no load to carry the id a tool request of the same \
                 invocation is issued under, got {ids:?}"
            );
            assert!(
                ids.iter().all(|id| id.len() <= 64
                    && id
                        .chars()
                        .all(|glyph| glyph.is_ascii_alphanumeric() || glyph == '_' || glyph == '-')),
                "case {case:?}: expected every id to satisfy HarnessToolUseId, got {ids:?}"
            );
        }
    }

    /// RULE: a skill the fetch read nothing under is reported by no load at all.
    #[test]
    fn a_skill_nothing_was_read_under_is_reported_by_no_load() {
        let runs = skills_tool_runs(&[], 7);
        assert!(
            runs.is_empty(),
            "case \"no skill read\": expected no load to be reported, got {runs:?}"
        );
    }
}
