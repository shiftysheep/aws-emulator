// SPDX-License-Identifier: CC0-1.0

//! WHOM the crate's one census of the campaign writers the configuration-state gate leaves
//! alone names, and what it claims of them — all of it read back out of the source and the
//! model this suite was compiled beside.
//!
//! The rule: a comment that is the crate's single enumeration of a class of operations names
//! every operation that class holds, and claims of them only what the model and the code bear
//! out. A census naming a subset tells a reader that the operations it leaves out are not
//! members at all — that a plane which writes the resource does not write it — and a
//! justification drawn from part of the class (an error only some of them declare, a resolver
//! only some of them reach their record through) tells a later change to treat the rest the
//! same way, which is how an operation ends up routed through a gate its own model declares
//! no error for.
//!
//! [`drift`] is the whole reading: handed the census paragraph and the writers the code
//! really holds, it answers every disagreement between the two — a member the census leaves
//! out, an operation it names that writes no campaign record outside the gate, a member none
//! of whose record writers it names, a store resolver it names that no member reaches its
//! campaign through, and an error it claims of members whose model does not declare it.
//! Nothing of the census is restated here: the class is derived from this crate's own
//! `src/state.rs` and `src/ops/`, and each member's declared errors from `smithy-model/`.
//!
//! The rows span what the rule generalises over: every member of the class rather than the
//! writers of one plane — the id-addressed rename, the two channel-subtype-config operations
//! and the ARN-addressed tagging pair, arriving by both of the methods the model binds them
//! to — plus a table of fabricated censuses that each differ from an agreeing one in ONE way.
//! The wire side is driven too, through the plane whose members the census had left out.

use serde_json::{json, Value};

use super::common::{
    call, campaign_state, create_campaign_with, describe_campaign, drive_lifecycle, instant,
    router, tag_path, untag_path,
};
use super::configuration_gate_membership_is_the_models::model;
use super::gate_membership_is_stated_once::{
    comment_paragraphs, crate_file, handled_operation, handler_sources, names, operation_names,
};

/// The error whose declaration decides which side of the gate a writer is on, as the model
/// names it: the census defines its class by that declaration, so no member of the class
/// declares it.
const STATE_ERROR: &str = "InvalidCampaignStateException";

/// The gate itself, by the name of the store method a handler comes through it by.
const GATE: &str = "configurable_campaign";

/// The fixed text of the sentence that does the enumerating. The census itself is read off
/// `src/state.rs`; only the sentence that introduces it is named here, the way this crate's
/// other readings of a counted or enumerated statement name theirs.
const CENSUS_SENTENCE: &str = "A writer of the campaign whose own model declares NO";

/// One method of this crate's state module as its source declares it: the name, the signature
/// up to the brace that opens the body, and the body.
#[derive(Debug, Clone)]
struct StateMethod {
    name: String,
    signature: String,
    body: String,
}

/// Every public method of this crate's state module, read off the source rather than listed:
/// a resolver or a record writer added later is classified without being named here.
fn state_methods(source: &str) -> Vec<StateMethod> {
    // A method of an `impl` block of this module, as this crate's formatting lays one out:
    // the declaration at one indent level, the body closed by a brace at that same level.
    const DECLARATION: &str = "    pub fn ";
    const CLOSE: &str = "    }";
    let lines: Vec<&str> = source.lines().collect();
    let mut methods: Vec<StateMethod> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let Some(rest) = line.strip_prefix(DECLARATION) else {
            continue;
        };
        let name: String = rest
            .chars()
            .take_while(|character| character.is_alphanumeric() || *character == '_')
            .collect();
        // A signature may be broken over several lines; it ends at the brace that opens
        // the body.
        let opens = (at..lines.len())
            .find(|index| lines[*index].contains('{'))
            .unwrap_or(at);
        let signature = lines[at..=opens].join(" ");
        let closes = ((opens + 1)..lines.len())
            .find(|index| lines[*index] == CLOSE)
            .unwrap_or(opens);
        let body = lines[(opens + 1)..closes].join("\n");
        methods.push(StateMethod {
            name,
            signature,
            body,
        });
    }
    methods
}

/// Every state method through which a handler writes the record of a campaign already in the
/// store: one that hands the record back for writing, and one that stamps it. Derived, never
/// listed — the stamp is the record's own single writer
/// (`StoredCampaign::mark_modified`), so a method that moves it writes what a reader
/// projects, and a method that moves none of it (a lifecycle move, a buffer take, a removal)
/// is no writer of the record.
fn record_writers(source: &str) -> Vec<String> {
    state_methods(source)
        .into_iter()
        .filter(|method| {
            method.signature.contains("&mut StoredCampaign") || method.body.contains("mark_modified(")
        })
        .map(|method| method.name)
        .collect()
}

/// Whether `source` CALLS the state method `method` — a name a comment merely mentions is no
/// call of it.
fn calls(source: &str, method: &str) -> bool {
    source.contains(&format!(".{method}("))
}

/// One member of the class the census enumerates: an operation whose handler writes a stored
/// campaign's record without coming through the gate, and the record writers it does that
/// through.
#[derive(Debug, Clone)]
struct Censused {
    operation: String,
    writers: Vec<String>,
}

/// The class itself, read off `src/ops/`: every handler that calls a record writer of a
/// campaign and does not resolve its campaign through the gate.
fn censused(writers: &[String]) -> Vec<Censused> {
    handler_sources()
        .into_iter()
        .filter(|(_, source)| !calls(source, GATE))
        .map(|(path, source)| {
            let reached: Vec<String> = writers
                .iter()
                .filter(|writer| calls(&source, writer))
                .cloned()
                .collect();
            Censused {
                operation: handled_operation(&source, &path),
                writers: reached,
            }
        })
        .filter(|member| !member.writers.is_empty())
        .collect()
}

/// The error shapes `operation`'s own model declares, by short name.
fn declared_errors(model: &Value, operation: &str) -> Vec<String> {
    let shape = &model["shapes"][format!("com.amazonaws.connectcampaignsv2#{operation}")];
    shape["errors"]
        .as_array()
        .unwrap_or_else(|| panic!("case {operation:?}: expected a declared error list, got {shape}"))
        .iter()
        .filter_map(|error| error["target"].as_str())
        .filter_map(|target| target.rsplit('#').next())
        .map(str::to_string)
        .collect()
}

/// Every error shape the service's model declares, by short name — what a claim the census
/// makes about an error is read against.
fn error_shapes(model: &Value) -> Vec<String> {
    model["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("the model declares shapes, got {}", model["shapes"]))
        .iter()
        .filter(|(_, shape)| !shape["traits"]["smithy.api#error"].is_null())
        .filter_map(|(id, _)| id.rsplit('#').next())
        .map(str::to_string)
        .collect()
}

/// Every disagreement between `paragraph` and the class it enumerates. Empty when the census
/// names every member, names nothing that is not one, and claims of them only what the model
/// and the code bear out.
fn drift(
    paragraph: &str,
    members: &[Censused],
    writers: &[String],
    model: &Value,
) -> Vec<String> {
    let mut drifted: Vec<String> = Vec::new();
    for member in members {
        if !names(paragraph, &member.operation) {
            drifted.push(format!(
                "it leaves out {}, a writer of the campaign record that does not come \
                 through the gate",
                member.operation
            ));
            continue;
        }
        if !member
            .writers
            .iter()
            .any(|writer| names(paragraph, writer))
        {
            drifted.push(format!(
                "it names none of the record writers {} reaches its campaign through ({:?})",
                member.operation, member.writers
            ));
        }
    }
    for operation in operation_names(model) {
        if names(paragraph, &operation)
            && !members.iter().any(|member| member.operation == operation)
        {
            drifted.push(format!(
                "it names {operation}, which writes no campaign record outside the gate"
            ));
        }
    }
    for writer in writers.iter().filter(|writer| *writer != GATE) {
        if names(paragraph, writer)
            && !members
                .iter()
                .any(|member| member.writers.contains(writer))
        {
            drifted.push(format!(
                "it names the record writer {writer}, which no member of the class reaches \
                 its campaign through"
            ));
        }
    }
    for error in error_shapes(model) {
        if !names(paragraph, &error) {
            continue;
        }
        let declaring: Vec<&str> = members
            .iter()
            .filter(|member| declared_errors(model, &member.operation).contains(&error))
            .map(|member| member.operation.as_str())
            .collect();
        // The error the census defines its class by is the one NO member declares; any
        // other error it mentions is a claim about the members, so every one of them must
        // declare it.
        let agrees = if error == STATE_ERROR {
            declaring.is_empty()
        } else {
            declaring.len() == members.len()
        };
        if !agrees {
            drifted.push(format!(
                "it speaks of {error}, which {declaring:?} of the class declare"
            ));
        }
    }
    drifted
}

/// The census paragraph of `src/state.rs`: the ONE paragraph of this crate's state module
/// that states [`CENSUS_SENTENCE`], asserted to be exactly one — two of them would be two
/// statements of one membership, which is what this rule exists to prevent.
fn census() -> String {
    let stated: Vec<String> = comment_paragraphs(&crate_file("src/state.rs"))
        .into_iter()
        .filter(|paragraph| paragraph.contains(CENSUS_SENTENCE))
        .collect();
    assert_eq!(
        stated.len(),
        1,
        "case \"src/state.rs\": expected ONE paragraph stating {CENSUS_SENTENCE:?}, got \
         {stated:?}"
    );
    stated
        .into_iter()
        .next()
        .expect("the one census paragraph, just counted")
}

/// The census names every writer of a campaign record that bypasses the gate, names nothing
/// else, and claims of them only what the model and the code bear out.
#[test]
fn the_census_names_every_writer_the_gate_leaves_alone() {
    let model = model();
    let writers = record_writers(&crate_file("src/state.rs"));
    assert!(
        writers.iter().any(|writer| writer == GATE),
        "case \"the record writers of a campaign\": expected the gate itself to be one of \
         them, got {writers:?}"
    );
    let members = censused(&writers);
    assert!(
        members.len() > 1,
        "case \"the class\": expected the crate to hold writers of a campaign outside the \
         gate, got {members:?}"
    );
    for member in &members {
        let declared = declared_errors(&model, &member.operation);
        assert!(
            !declared.contains(&STATE_ERROR.to_string()),
            "case {:?}: a writer resolving its campaign outside the gate declares no \
             {STATE_ERROR}, got {declared:?}",
            member.operation
        );
    }

    let drifted = drift(&census(), &members, &writers, &model);
    assert!(
        drifted.is_empty(),
        "case \"src/state.rs\": expected the census to name every writer the gate leaves \
         alone and to claim of them only what the model and the code bear out, got {drifted:?}"
    );
}

/// The reading itself, over censuses that each differ from an agreeing one in ONE way — so
/// the agreement above is an assertion and not an artefact of a reading that answers
/// everything clean.
#[test]
fn a_census_that_disagrees_with_the_code_is_answered() {
    let model = model();
    let members = vec![
        Censused {
            operation: "UpdateCampaignName".to_string(),
            writers: vec!["rename_campaign".to_string()],
        },
        Censused {
            operation: "TagResource".to_string(),
            writers: vec!["tagged_campaign_mut".to_string(), "set_tags".to_string()],
        },
    ];
    let writers = vec![
        "campaign_mut".to_string(),
        "rename_campaign".to_string(),
        "tagged_campaign_mut".to_string(),
        "set_tags".to_string(),
        GATE.to_string(),
    ];
    let cases: Vec<(&str, &str, usize)> = vec![
        (
            "a census naming both members and the resolvers each reaches its campaign through",
            "A writer of the campaign whose own model declares NO \
             `InvalidCampaignStateException` does not come through here: `UpdateCampaignName` \
             and `TagResource` resolve their campaign with `rename_campaign` and \
             `tagged_campaign_mut`.",
            0,
        ),
        (
            "a census leaving one member out",
            "A writer of the campaign whose own model declares NO \
             `InvalidCampaignStateException` does not come through here: `UpdateCampaignName` \
             resolves its campaign with `rename_campaign`.",
            1,
        ),
        (
            "a census naming an operation that comes through the gate",
            "A writer of the campaign whose own model declares NO \
             `InvalidCampaignStateException` does not come through here: `UpdateCampaignName`, \
             `TagResource` and `UpdateCampaignSource` resolve their campaign with \
             `rename_campaign` and `tagged_campaign_mut`.",
            1,
        ),
        (
            "a census naming one member's resolver for all of them",
            "A writer of the campaign whose own model declares NO \
             `InvalidCampaignStateException` does not come through here: `UpdateCampaignName` \
             and `TagResource` each resolve their campaign with `rename_campaign`.",
            1,
        ),
        (
            "a census naming a resolver no member reaches its campaign through",
            "A writer of the campaign whose own model declares NO \
             `InvalidCampaignStateException` does not come through here: `UpdateCampaignName` \
             and `TagResource` resolve their campaign with `rename_campaign`, \
             `tagged_campaign_mut` or `campaign_mut`.",
            1,
        ),
        (
            "a census claiming an error only some of the members declare",
            "A writer of the campaign whose own model declares NO \
             `InvalidCampaignStateException` does not come through here: `UpdateCampaignName` \
             and `TagResource` each declare `ConflictException`, so each resolves its \
             campaign with `rename_campaign` or `tagged_campaign_mut`.",
            1,
        ),
        (
            "a census claiming an error every member declares",
            "A writer of the campaign whose own model declares NO \
             `InvalidCampaignStateException` does not come through here: `UpdateCampaignName` \
             and `TagResource` each declare `ResourceNotFoundException`, so each resolves \
             its campaign with `rename_campaign` or `tagged_campaign_mut`.",
            0,
        ),
    ];

    for (case, paragraph, expected) in cases {
        let drifted = drift(paragraph, &members, &writers, &model);
        assert_eq!(
            drifted.len(),
            expected,
            "case {case:?}: expected {expected} disagreement(s), got {drifted:?}"
        );
    }
}

/// What the census claims of the plane it had left out, on the wire: the tagging operations
/// write the record of a campaign the lifecycle moves nothing out of — they are served there,
/// their write lands in the map every reader projects, and no lifecycle moves with it. The
/// id-addressed members of the class are driven on such a campaign by
/// `gate_membership_is_stated_once.rs`; which map each tag call leaves is `tag_removal.rs`'s.
#[tokio::test]
async fn the_tagging_plane_writes_a_campaign_the_gate_would_refuse() {
    let region = "us-west-2";
    let instance = "gate-census-tag-plane";
    let router = router();
    let case = "a campaign whose run window has closed";

    // A run window already closed: the terminal state the CLOCK owns, which every writer
    // the gate judges is refused in.
    let id = create_campaign_with(
        &router,
        region,
        instance,
        "gate-census-tagged",
        json!({
            "tags": {"owner": "campaigns"},
            "schedule": {"startTime": instant(-7_200.0), "endTime": instant(-3_600.0)},
        }),
    )
    .await;
    drive_lifecycle(&router, region, &id, &["start"], case).await;
    let reported = campaign_state(&router, region, &id, case).await;
    assert_eq!(
        reported, "Completed",
        "case {case:?}: expected the closed window to leave the campaign Completed, got \
         {reported:?}"
    );
    let described = describe_campaign(&router, region, &id, case).await;
    let arn = described["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the campaign to carry its arn, got {described}"))
        .to_string();

    let writes: Vec<(&str, &str, String, Value, Value)> = vec![
        (
            "TagResource",
            "POST",
            tag_path(&arn),
            json!({"tags": {"tier": "gold"}}),
            json!({"owner": "campaigns", "tier": "gold"}),
        ),
        (
            "UntagResource",
            "DELETE",
            untag_path(&arn, &["owner".to_string()]),
            Value::Null,
            json!({"tier": "gold"}),
        ),
    ];

    for (operation, method, path, body, written) in writes {
        let (status, answer) = call(&router, region, method, &path, &body).await;
        assert_eq!(
            status, 200,
            "case {operation:?}: a writer whose model declares no {STATE_ERROR} is served in \
             every state the store holds a campaign in, got {status} {answer}"
        );
        let after = describe_campaign(&router, region, &id, case).await;
        assert_eq!(
            after["tags"], written,
            "case {operation:?}: expected the campaign to project {written}, got {}",
            after["tags"]
        );
        let moved = campaign_state(&router, region, &id, case).await;
        assert_eq!(
            moved, reported,
            "case {operation:?}: a tag write moves no lifecycle, expected {reported:?}, got \
             {moved:?}"
        );
    }
}
