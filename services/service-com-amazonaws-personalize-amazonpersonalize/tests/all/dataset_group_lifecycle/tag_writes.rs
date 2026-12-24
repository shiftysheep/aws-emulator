// SPDX-License-Identifier: CC0-1.0

//! What a tag WRITE leaves behind for the next read, over the wire.
//!
//! RULE: `TagResource` UPSERTS the submitted tags onto the set the store holds for the
//! resource its `resourceArn` addresses — a key already held takes the submitted value in
//! the position it occupies, a key not held is appended — and `UntagResource` DELETES
//! exactly the keys its `tagKeys` names; the tag listing that follows reports the resulting
//! set, for every KIND of resource an ARN addresses, and an ARN addressing no resource of
//! this account is refused by both with `ResourceNotFoundException` worded for the KIND the
//! ARN names.
//!
//! The tables vary what the rule generalises over: which keys a write re-values, adds or
//! removes, how many tags the resource holds before and after, whether a write names a key
//! the resource does not hold or no key at all, the KIND of resource the ARN addresses, and
//! the per-resource ceiling at its bound and one past it. The recorded case — a write that
//! re-values one create-time key and adds another — is one row among them.

use serde_json::{json, Value};

use crate::dataset_group_lifecycle::{
    assert_lists_tags, avro_schema, create_schema, create_tagged_group, error_code, error_message,
    tag, Emulator, ACCOUNT, REGION,
};

/// How many tags one resource holds at most: "The request contains more tag keys than can
/// be associated with a resource (50 tag keys per resource)"
/// (`smithy_query(query="shape", shape="TooManyTagKeysException")`).
const MAX_TAGS_PER_RESOURCE: usize = 50;

/// One row of the lifecycle table: the tags the resource is created with, the tag writes
/// applied to it in order, and the tag set every later read must report.
struct Row {
    case: &'static str,
    created_with: Vec<Value>,
    writes: Vec<Write>,
    expected: Vec<Value>,
}

/// One tag write of a row: either an upsert of `tags` or a removal of `tagKeys`.
enum Write {
    Tag(Vec<Value>),
    Untag(Vec<&'static str>),
}

impl Write {
    /// The operation and request body this write is, for `arn`.
    fn request(&self, arn: &str) -> (&'static str, Value) {
        match self {
            Write::Tag(tags) => (
                "TagResource",
                json!({ "resourceArn": arn, "tags": tags.clone() }),
            ),
            Write::Untag(keys) => (
                "UntagResource",
                json!({ "resourceArn": arn, "tagKeys": keys.clone() }),
            ),
        }
    }
}

/// Apply `write` to `arn` and assert it is accepted with the empty body its output is.
async fn apply(emulator: &Emulator, arn: &str, write: &Write, case: &str) {
    let (operation, body) = write.request(arn);
    let (status, answered) = emulator.call(operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} {answered:?}"
    );
}

/// Every accepted tag write is what the next listing reports: the merged set after an
/// upsert, only the survivors after a removal.
#[tokio::test]
async fn a_tag_write_is_what_the_next_listing_reports() {
    let emulator = Emulator::new();

    let rows: Vec<Row> = vec![
        Row {
            case: "a write that re-values one key and adds another",
            created_with: vec![tag("env", "test"), tag("team", "recs")],
            writes: vec![Write::Tag(vec![
                tag("env", "staging"),
                tag("cost-center", "4100"),
            ])],
            expected: vec![
                tag("env", "staging"),
                tag("team", "recs"),
                tag("cost-center", "4100"),
            ],
        },
        Row {
            case: "a write onto a resource created with no tags",
            created_with: vec![],
            writes: vec![Write::Tag(vec![tag("owner", "data-team")])],
            expected: vec![tag("owner", "data-team")],
        },
        Row {
            case: "a write carrying no tags at all leaves the set alone",
            created_with: vec![tag("env", "test")],
            writes: vec![Write::Tag(vec![])],
            expected: vec![tag("env", "test")],
        },
        Row {
            case: "the same key submitted twice keeps the last value",
            created_with: vec![],
            writes: vec![Write::Tag(vec![tag("env", "first"), tag("env", "second")])],
            expected: vec![tag("env", "second")],
        },
        Row {
            case: "a removal of one create-time key leaves the other",
            created_with: vec![tag("env", "test"), tag("team", "recs")],
            writes: vec![Write::Untag(vec!["team"])],
            expected: vec![tag("env", "test")],
        },
        Row {
            case: "a removal of keys the resource does not hold removes nothing",
            created_with: vec![tag("env", "test")],
            writes: vec![Write::Untag(vec!["absent", "also-absent"])],
            expected: vec![tag("env", "test")],
        },
        Row {
            case: "a removal naming no key leaves the set alone",
            created_with: vec![tag("env", "test")],
            writes: vec![Write::Untag(vec![])],
            expected: vec![tag("env", "test")],
        },
        Row {
            case: "every create-time key removed, then one added",
            created_with: vec![tag("env", "test"), tag("team", "recs")],
            writes: vec![
                Write::Untag(vec!["env", "team"]),
                Write::Tag(vec![tag("owner", "data-team")]),
            ],
            expected: vec![tag("owner", "data-team")],
        },
        Row {
            case: "an upsert, then a removal of the key it added",
            created_with: vec![tag("env", "test")],
            writes: vec![
                Write::Tag(vec![tag("env", "staging"), tag("cost-center", "4100")]),
                Write::Untag(vec!["cost-center"]),
            ],
            expected: vec![tag("env", "staging")],
        },
        Row {
            case: "a re-value to the empty value, and one at the longest value the model \
                   admits",
            created_with: vec![tag("env", "test"), tag("note", "set")],
            // `TagValue` is `len 0..256` (`smithy_query(query="shape", shape="Tag")`).
            writes: vec![Write::Tag(vec![
                tag("env", ""),
                tag("note", &"v".repeat(256)),
            ])],
            expected: vec![tag("env", ""), tag("note", &"v".repeat(256))],
        },
        Row {
            case: "every write of the recorded lifecycle, in order",
            created_with: vec![tag("env", "test"), tag("team", "recs")],
            writes: vec![
                Write::Tag(vec![tag("env", "staging"), tag("cost-center", "4100")]),
                Write::Untag(vec!["team"]),
            ],
            expected: vec![tag("env", "staging"), tag("cost-center", "4100")],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let arn = create_tagged_group(
            &emulator,
            &format!("tag-write-group-{index}"),
            Some(&row.created_with),
            row.case,
        )
        .await;

        for write in &row.writes {
            apply(&emulator, &arn, write, row.case).await;
        }

        assert_lists_tags(&emulator, &arn, &row.expected, row.case).await;
    }
}

/// The ARN alone addresses the resource, so a tag write reaches every KIND of resource the
/// account holds — including a schema, whose create takes no `tags` member at all
/// (`smithy_query(query="operation", operation="CreateSchema")`) and which therefore starts
/// out holding none.
#[tokio::test]
async fn a_tag_write_reaches_every_kind_of_resource_an_arn_addresses() {
    let emulator = Emulator::new();
    let case = "resource kinds";

    let group = create_tagged_group(
        &emulator,
        "kinds-write-group",
        Some(&[tag("kind", "dataset-group")]),
        case,
    )
    .await;
    let schema = create_schema(
        &emulator,
        "kinds-write-schema",
        &avro_schema("Interactions"),
        case,
    )
    .await;

    // A schema holds no tags until one is attached.
    assert_lists_tags(&emulator, &schema, &[], "a schema before any tag write").await;

    let rows: Vec<(&str, String, Vec<Value>)> = vec![
        (
            "a dataset group",
            group,
            vec![tag("kind", "dataset-group"), tag("env", "staging")],
        ),
        ("a schema", schema, vec![tag("env", "staging")]),
    ];

    for (kind, arn, merged) in rows {
        apply(
            &emulator,
            &arn,
            &Write::Tag(vec![tag("env", "staging")]),
            kind,
        )
        .await;
        assert_lists_tags(&emulator, &arn, &merged, kind).await;

        apply(&emulator, &arn, &Write::Untag(vec!["env"]), kind).await;
        let survivors: Vec<Value> = merged
            .into_iter()
            .filter(|held| held["tagKey"] != json!("env"))
            .collect();
        assert_lists_tags(&emulator, &arn, &survivors, kind).await;
    }
}

/// An ARN that addresses no resource of this account is refused by BOTH tag writes, in the
/// wording Amazon Personalize uses for the KIND the ARN names — and nothing is created for
/// it, so the listing still refuses it too.
///
/// The expectations are written out rather than read from `crate::state`, for the reason
/// `refusal_wording.rs` gives: a test that asserted the handler's own helper would pass
/// whatever that helper said.
#[tokio::test]
async fn a_tag_write_refuses_an_arn_that_addresses_nothing() {
    let emulator = Emulator::new();

    // One resource that DOES exist, so each refusal below is about the ARN and not about
    // an empty store.
    let held = create_tagged_group(
        &emulator,
        "held-write-group",
        Some(&[tag("env", "test")]),
        "setup",
    )
    .await;

    let arn = |resource: &str| format!("arn:aws:personalize:{REGION}:{ACCOUNT}:{resource}");
    // The rows vary the KIND the resource field names: kinds this store keeps a map for and
    // words a sentence of their own for, kinds that read the Arn-generic sentence, a kind
    // Amazon Personalize has that this service does not address, and a resource field
    // naming no kind at all.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a dataset group that was never created",
            arn("dataset-group/absent"),
            format!(
                "The given dataset group does not exist: {}",
                arn("dataset-group/absent")
            ),
        ),
        (
            "a dataset of a group that does exist",
            arn("dataset/held-write-group/ITEMS"),
            format!(
                "The given dataset does not exist: {}",
                arn("dataset/held-write-group/ITEMS")
            ),
        ),
        (
            "a solution that was never created",
            arn("solution/absent"),
            format!(
                "The given solution does not exist: {}",
                arn("solution/absent")
            ),
        ),
        (
            "a campaign that was never created",
            arn("campaign/absent"),
            format!("Resource Arn {} does not exist.", arn("campaign/absent")),
        ),
        (
            "a schema that was never created",
            arn("schema/absent"),
            format!("Resource Arn {} does not exist.", arn("schema/absent")),
        ),
        (
            "a kind of resource this service holds none of",
            arn("recommender/absent"),
            format!("Resource Arn {} does not exist.", arn("recommender/absent")),
        ),
        (
            "an ARN of this service's form carrying no resource kind",
            arn("absent"),
            format!("Resource Arn {} does not exist.", arn("absent")),
        ),
    ];

    for (case, absent, expected_message) in rows {
        for write in [
            Write::Tag(vec![tag("env", "staging")]),
            Write::Untag(vec!["env"]),
        ] {
            let (operation, body) = write.request(&absent);
            let (status, answered) = emulator.call(operation, body).await;
            // An awsJson1_1 service answers every client error with the protocol's one
            // client status, with the shape in `__type` (`client_error_status.rs`).
            assert_eq!(
                status, 400,
                "case {case:?}: expected {operation} to answer HTTP 400, got {status} \
                 {answered:?}"
            );
            assert!(
                error_code(&answered).contains("ResourceNotFoundException"),
                "case {case:?}: expected {operation} to answer ResourceNotFoundException, \
                 got {answered:?}"
            );
            let message = error_message(&answered);
            assert_eq!(
                message, expected_message,
                "case {case:?}: expected {expected_message:?} from {operation}, got \
                 {message:?}"
            );
        }

        // The refusals created nothing: the ARN still addresses no resource.
        let (status, listed) = emulator
            .call("ListTagsForResource", json!({ "resourceArn": &absent }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the ARN to still address nothing, got {status} \
             {listed:?}"
        );
    }

    // Resolving the resource comes FIRST: a removal naming more keys than a resource can
    // hold at all, addressed to an ARN that addresses nothing, still reads the not-found
    // refusal rather than the key-count one.
    let absent = arn("dataset-group/absent");
    let too_many: Vec<String> = (0..=MAX_TAGS_PER_RESOURCE)
        .map(|index| format!("key-{index}"))
        .collect();
    let (status, answered) = emulator
        .call(
            "UntagResource",
            json!({ "resourceArn": &absent, "tagKeys": too_many }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"an absent resource named with more keys than one can hold\": expected HTTP \
         400, got {status} {answered:?}"
    );
    assert!(
        error_code(&answered).contains("ResourceNotFoundException"),
        "case \"an absent resource named with more keys than one can hold\": expected \
         ResourceNotFoundException, got {answered:?}"
    );

    // None of the refusals touched the resource the account does hold.
    assert_lists_tags(
        &emulator,
        &held,
        &[tag("env", "test")],
        "the held group after the refusals",
    )
    .await;
}

/// A resource holds at most [`MAX_TAGS_PER_RESOURCE`] tags: a write landing exactly on the
/// ceiling is accepted, one that would take the resource past it is refused and stores
/// nothing, and a removal naming more keys than a resource can hold is refused too.
#[tokio::test]
async fn a_tag_write_past_the_per_resource_ceiling_is_refused() {
    let emulator = Emulator::new();
    let case = "the per-resource ceiling";

    let filling: Vec<Value> = (0..MAX_TAGS_PER_RESOURCE)
        .map(|index| tag(&format!("key-{index}"), &format!("value-{index}")))
        .collect();
    let arn = create_tagged_group(&emulator, "ceiling-group", Some(&[]), case).await;

    // Exactly the ceiling.
    apply(
        &emulator,
        &arn,
        &Write::Tag(filling.clone()),
        "exactly the ceiling",
    )
    .await;
    assert_lists_tags(&emulator, &arn, &filling, "exactly the ceiling").await;

    // Re-valuing a key the resource already holds adds none, so it stays accepted at the
    // ceiling.
    apply(
        &emulator,
        &arn,
        &Write::Tag(vec![tag("key-0", "re-valued")]),
        "a re-value at the ceiling",
    )
    .await;
    let mut expected = filling.clone();
    expected[0] = tag("key-0", "re-valued");
    assert_lists_tags(&emulator, &arn, &expected, "a re-value at the ceiling").await;

    // One past it.
    let (operation, body) = Write::Tag(vec![tag("one-too-many", "x")]).request(&arn);
    let (status, answered) = emulator.call(operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a write past the ceiling to be refused, got {status} \
         {answered:?}"
    );
    assert!(
        error_code(&answered).contains("TooManyTagsException"),
        "case {case:?}: expected TooManyTagsException, got {answered:?}"
    );
    assert_eq!(
        error_message(&answered),
        "You have exceeded the maximum number of tags you can apply to this resource.",
        "case {case:?}: expected the sentence this class is worded with, got {answered:?}"
    );

    // The refused write stored nothing.
    assert_lists_tags(&emulator, &arn, &expected, "after a refused write").await;

    // A removal naming more keys than a resource can hold at all is refused, and removes
    // nothing. The member itself admits up to 200 (`TagKeys`, `len 0..200`), so this is the
    // service's own bound rather than the model's.
    let too_many: Vec<String> = (0..=MAX_TAGS_PER_RESOURCE)
        .map(|index| format!("key-{index}"))
        .collect();
    let (status, answered) = emulator
        .call(
            "UntagResource",
            json!({ "resourceArn": &arn, "tagKeys": too_many }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a removal of more keys than a resource holds to be \
         refused, got {status} {answered:?}"
    );
    assert!(
        error_code(&answered).contains("TooManyTagKeysException"),
        "case {case:?}: expected TooManyTagKeysException, got {answered:?}"
    );
    assert_lists_tags(&emulator, &arn, &expected, "after a refused removal").await;
}
