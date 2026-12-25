// SPDX-License-Identifier: CC0-1.0

//! ONE statement of the `(teamId, channelId)` clauses, for every operation that carries the
//! pair.
//!
//! THE RULE UNDER TEST: the clauses a `(teamId, channelId)` pair draws from the constraints
//! those two members declare — which member path each clause names, which requirement it
//! states and in which order they travel in the one counted envelope — are a property of the
//! MEMBERS, not of the operation that carried them. So the operation that carries the pair
//! ALONE (`DeleteSlackChannelConfiguration`) and the operations that carry it beside
//! `channelName` and `channelRoleArn` (`CreateSlackChannelConfiguration` and
//! `UpdateSlackChannelConfiguration`) answer the very same request-validation message for the
//! same two values, and a pair all three admit is refused by none of them.
//!
//! Why this suite exists: the pair's clause list used to be spelled once for the delete and
//! once again inside the rule the two writes go through, so a reordering or a path rename on
//! one side would have made the delete name its clauses differently from the writes for
//! exactly the same two members, with nothing failing. The clause list is now stated once and
//! every one of the three operations draws from it; this suite is what holds the three to one
//! answer.
//!
//! The table is that rule rather than one recorded request: its rows differ along which of
//! the two members is outside its declared constraint, which of the member's two constraints
//! it is outside of (the `@length` bounds and the `@pattern`), which reading of the expression
//! refuses the value (a plain space, which the engine the request boundary compiles a
//! `@pattern` with refuses too, and U+FEFF, which only the modelled expression refuses), how
//! many clauses the request draws (one, two and four) and the published bound a value sits at
//! or one past. The values each row submits for the members the writes carry BESIDE the pair
//! are ones those members admit, so the only clauses any row draws are the pair's.

use serde_json::{json, Value};

use crate::error_message_templates::refusal;
use crate::slack_channel_configurations::{role_arn, Emulator, Reply};

/// `teamId` and `channelId` are `@length min 1 max 256`
/// (`smithy_query(query="shape",shape="teamId,channelId")`), so a 256-character id sits AT the
/// published maximum and a 257-character one is past it.
const SLACK_ID_MIN_LEN: usize = 1;
const SLACK_ID_MAX_LEN: usize = 256;

/// The expression those two members declare, as a clause STATES it: the model's `^\S+$`
/// (`smithy_query(query="shape",shape="teamId,channelId")`) without the anchor pair this
/// service drops from a reported expression. Written out so the text this suite expects is
/// not read back off the code under test.
const SLACK_ID_STATED_PATTERN: &str = r"\S+";

/// The valid value of whichever member a row does not spoil.
const TEAM_ID: &str = "T012ABCDEFG";
const CHANNEL_ID: &str = "C01234A5BCD";

/// Values the members the writes carry BESIDE the pair admit, so no clause of theirs can
/// enter a row's envelope.
const CHANNEL_NAME: &str = "aws-support";
const ROLE_NAME: &str = "SupportAppRole";

/// The two members, in the order the model declares them — which is the order a clause about
/// each of them appears in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Member {
    TeamId,
    ChannelId,
}

impl Member {
    /// The member path a clause about it names, in the lowerCamel spelling the validation
    /// envelope states a member with.
    fn path(self) -> &'static str {
        match self {
            Member::TeamId => "teamId",
            Member::ChannelId => "channelId",
        }
    }
}

/// Which requirement of a member a clause states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Requirement {
    /// The declared `@length` minimum.
    MinLength,
    /// The declared `@length` maximum.
    MaxLength,
    /// The declared `@pattern`.
    Pattern,
}

impl Requirement {
    /// The requirement as the clause words it, after the member path.
    fn stated(self) -> String {
        match self {
            Requirement::MinLength => format!(
                "Member must have length greater than or equal to {SLACK_ID_MIN_LEN}"
            ),
            Requirement::MaxLength => {
                format!("Member must have length less than or equal to {SLACK_ID_MAX_LEN}")
            }
            Requirement::Pattern => format!(
                "Member must satisfy regular expression pattern: {SLACK_ID_STATED_PATTERN}"
            ),
        }
    }
}

/// The clause `value` draws from `requirement` on `member`.
fn clause(member: Member, value: &str, requirement: Requirement) -> String {
    format!(
        "Value '{value}' at '{path}' failed to satisfy constraint: {stated}",
        path = member.path(),
        stated = requirement.stated()
    )
}

/// One row: the pair it submits and, for each member, the requirements that member's value is
/// outside of — in the order the member's own constraints are judged.
struct Case {
    label: &'static str,
    team_id: String,
    channel_id: String,
    outside: Vec<(Member, Vec<Requirement>)>,
}

impl Case {
    fn value(&self, member: Member) -> &str {
        match member {
            Member::TeamId => &self.team_id,
            Member::ChannelId => &self.channel_id,
        }
    }

    /// The whole message all three operations owe this row: one counted envelope over one
    /// clause per violation, in the order the model declares the members.
    fn expected_message(&self) -> String {
        let clauses: Vec<String> = [Member::TeamId, Member::ChannelId]
            .into_iter()
            .flat_map(|member| {
                self.outside
                    .iter()
                    .filter(move |(spoiled, _)| *spoiled == member)
                    .flat_map(move |(_, requirements)| {
                        requirements
                            .iter()
                            .map(move |requirement| clause(member, self.value(member), *requirement))
                    })
            })
            .collect();
        if clauses.len() == 1 {
            return format!("1 validation error detected: {}", clauses[0]);
        }
        format!(
            "{} validation errors detected: {}",
            clauses.len(),
            clauses.join("; ")
        )
    }

    /// The member paths this row's clauses name, in order.
    fn expected_clause_members(&self) -> Vec<String> {
        [Member::TeamId, Member::ChannelId]
            .into_iter()
            .flat_map(|member| {
                self.outside
                    .iter()
                    .filter(move |(spoiled, _)| *spoiled == member)
                    .flat_map(move |(_, requirements)| {
                        requirements.iter().map(move |_| member.path().to_string())
                    })
            })
            .collect()
    }

    /// The body the two writes carry: this row's pair, plus a value every other member they
    /// read admits.
    fn write_body(&self) -> Value {
        json!({
            "teamId": self.team_id,
            "channelId": self.channel_id,
            "channelName": CHANNEL_NAME,
            "notifyOnCaseSeverity": "none",
            "channelRoleArn": role_arn(ROLE_NAME),
        })
    }
}

/// The table: every row carries a pair at least one member of which is outside a constraint
/// that member declares.
fn cases() -> Vec<Case> {
    let past_the_maximum = "T".repeat(SLACK_ID_MAX_LEN + 1);
    vec![
        Case {
            label: "an empty teamId: too short AND outside the expression",
            team_id: String::new(),
            channel_id: CHANNEL_ID.to_string(),
            outside: vec![(
                Member::TeamId,
                vec![Requirement::MinLength, Requirement::Pattern],
            )],
        },
        Case {
            label: "an empty channelId: too short AND outside the expression",
            team_id: TEAM_ID.to_string(),
            channel_id: String::new(),
            outside: vec![(
                Member::ChannelId,
                vec![Requirement::MinLength, Requirement::Pattern],
            )],
        },
        Case {
            label: "a space inside the teamId, which both readings of the expression refuse",
            team_id: "T012 ABCDEFG".to_string(),
            channel_id: CHANNEL_ID.to_string(),
            outside: vec![(Member::TeamId, vec![Requirement::Pattern])],
        },
        Case {
            label: "a tab inside the channelId, which both readings refuse",
            team_id: TEAM_ID.to_string(),
            channel_id: "C01234\tA5BCD".to_string(),
            outside: vec![(Member::ChannelId, vec![Requirement::Pattern])],
        },
        Case {
            label: "U+FEFF inside the teamId, which only the modelled reading refuses",
            team_id: "T012\u{FEFF}ABCDEFG".to_string(),
            channel_id: CHANNEL_ID.to_string(),
            outside: vec![(Member::TeamId, vec![Requirement::Pattern])],
        },
        Case {
            label: "U+FEFF inside the channelId, which only the modelled reading refuses",
            team_id: TEAM_ID.to_string(),
            channel_id: "C01234\u{FEFF}A5BCD".to_string(),
            outside: vec![(Member::ChannelId, vec![Requirement::Pattern])],
        },
        Case {
            label: "a teamId one character past the published maximum",
            team_id: past_the_maximum.clone(),
            channel_id: CHANNEL_ID.to_string(),
            outside: vec![(Member::TeamId, vec![Requirement::MaxLength])],
        },
        Case {
            label: "a channelId one character past the published maximum",
            team_id: TEAM_ID.to_string(),
            channel_id: "C".repeat(SLACK_ID_MAX_LEN + 1),
            outside: vec![(Member::ChannelId, vec![Requirement::MaxLength])],
        },
        Case {
            label: "both ids empty: four clauses, in model order",
            team_id: String::new(),
            channel_id: String::new(),
            outside: vec![
                (
                    Member::TeamId,
                    vec![Requirement::MinLength, Requirement::Pattern],
                ),
                (
                    Member::ChannelId,
                    vec![Requirement::MinLength, Requirement::Pattern],
                ),
            ],
        },
        Case {
            label: "a teamId past the bound beside a channelId outside the expression",
            team_id: past_the_maximum,
            channel_id: "C01234 A5BCD".to_string(),
            outside: vec![
                (Member::TeamId, vec![Requirement::MaxLength]),
                (Member::ChannelId, vec![Requirement::Pattern]),
            ],
        },
    ]
}

/// The member paths a message's clauses name, in the order they appear — the shape of the
/// answer, with the values the clauses quote left out.
fn clause_members(message: &str) -> Vec<String> {
    message
        .split("; ")
        .filter_map(|clause| clause.split_once(" at '"))
        .filter_map(|(_, rest)| rest.split_once('\''))
        .map(|(member, _)| member.to_string())
        .collect()
}

/// The three operations that carry the pair, each driven on this row, on its own fresh
/// emulator: nothing is stored first, because every rule under test is a fact about the
/// REQUEST and is answered before any store is reached.
async fn answers(case: &Case) -> Vec<(&'static str, Reply)> {
    let emulator = Emulator::new();
    vec![
        (
            "DeleteSlackChannelConfiguration",
            emulator.delete(&case.team_id, &case.channel_id).await,
        ),
        (
            "CreateSlackChannelConfiguration",
            emulator.create(case.write_body()).await,
        ),
        (
            "UpdateSlackChannelConfiguration",
            emulator.update(case.write_body()).await,
        ),
    ]
}

#[tokio::test]
async fn every_operation_carrying_the_pair_words_its_clauses_the_same_way() {
    for case in cases() {
        let label = case.label;
        let expected = case.expected_message();
        for (operation, reply) in answers(&case).await {
            let scoped = format!("{label} / {operation}");
            let message = refusal(&scoped, &reply, 400, "ValidationException");
            assert_eq!(
                message, expected,
                "case {scoped:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_clauses_name_the_members_in_model_order_whichever_operation_answered() {
    // The same assertion with the quoted values left out, so a drift in WHICH member a clause
    // names, or in the order the clauses travel, is reported as that rather than as a long
    // string difference.
    for case in cases() {
        let label = case.label;
        let expected = case.expected_clause_members();
        for (operation, reply) in answers(&case).await {
            let scoped = format!("{label} / {operation}");
            let message = refusal(&scoped, &reply, 400, "ValidationException");
            let named = clause_members(&message);
            assert_eq!(
                named, expected,
                "case {scoped:?}: expected the clauses to name {expected:?} in that order, got \
                 {named:?} from {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_pair_at_the_published_bounds_is_refused_by_none_of_the_three() {
    // The other side of the same rule: a pair every constraint of the two members admits —
    // one id at the published minimum, the other at the published maximum — passes the shared
    // clause rule on all three operations, so the configuration is created, updated and
    // removed over the wire.
    let case = "ids at the published length bounds";
    let team_id = "T".repeat(SLACK_ID_MIN_LEN);
    let channel_id = "C".repeat(SLACK_ID_MAX_LEN);
    let body = json!({
        "teamId": team_id,
        "channelId": channel_id,
        "channelName": CHANNEL_NAME,
        "notifyOnCaseSeverity": "none",
        "channelRoleArn": role_arn(ROLE_NAME),
    });

    let emulator = Emulator::new();
    let created = emulator.create_in_registered_workspace(body.clone()).await;
    assert_eq!(
        created.status, 200,
        "case {case:?} / CreateSlackChannelConfiguration: expected HTTP 200, got {} / {}",
        created.status, created.body
    );

    let listed = emulator.listed(&team_id, &channel_id).await;
    assert!(
        listed.is_some(),
        "case {case:?}: expected the stored configuration to be reported, got {listed:?}"
    );

    let updated = emulator.update(body).await;
    assert_eq!(
        updated.status, 200,
        "case {case:?} / UpdateSlackChannelConfiguration: expected HTTP 200, got {} / {}",
        updated.status, updated.body
    );

    let deleted = emulator.delete(&team_id, &channel_id).await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?} / DeleteSlackChannelConfiguration: expected HTTP 200, got {} / {}",
        deleted.status, deleted.body
    );

    let after = emulator.listed(&team_id, &channel_id).await;
    assert!(
        after.is_none(),
        "case {case:?}: expected the removed configuration to be gone, got {after:?}"
    );
}
