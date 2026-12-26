// SPDX-License-Identifier: CC0-1.0

//! The `TagKeys` / `TagValues` filter every tag-filtered read of this service
//! carries, over the SAME fixture read through three of them.
//!
//! The rule under test: **a `TagKeys` list alone selects a resource carrying a
//! tag whose key is one of them, a `TagValues` list alone selects a resource
//! carrying a tag whose value is one of them, and the two together name the
//! key/value COMBINATIONS the lists span — a resource matches when ONE of its
//! tags is such a combination, so a resource holding a named key on one tag and
//! a named value on another is not selected.** Source:
//! `smithy_query(query="doc", operation="DescribeTags")` — "If you specify both
//! tag keys and tag values in the same request, Amazon Redshift returns all
//! resources that match any combination of the specified keys and values. For
//! example, if you have owner and environment for tag keys, and admin and test
//! for tag values, all resources that have any combination of those values are
//! returned. If both tag keys and values are omitted from the request,
//! resources are returned regardless of whether they have tag keys or values
//! associated with them." — the sentence `DescribeEventSubscriptions`,
//! `DescribeClusters` and the rest of the tag-filtered reads each carry with
//! their own noun in it (`smithy_query(query="doc",
//! operation="DescribeEventSubscriptions")`, `operation="DescribeClusters"`),
//! together with the per-member sentences that make each list inclusive on its
//! own ("either or both of these tag keys", "either or both of these tag
//! values").
//!
//! The rows differ along what the rule generalises over: which half of the
//! filter is named, how many entries each half carries, whether the named key
//! and the named value sit on ONE tag or on two of a resource's tags, a
//! resource that carries no tag at all, and halves nothing carries. The same
//! table is read through `DescribeEventSubscriptions` (the read the filter was
//! reported against), through `DescribeClusters` (another resource kind, with
//! the identifier filter applied beside it) and through `DescribeTags` (which
//! reports the tags themselves), because the filter is ONE rule shared by the
//! whole read surface rather than one operation's own.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{all_text, Answer, Emulator, HARNESS_MASTER_PASSWORD, REGION};

/// One fixture resource: the suffix its identifier carries and the tags it is
/// created with.
struct Resource {
    suffix: &'static str,
    tags: &'static [(&'static str, &'static str)],
}

/// The fixture every row below is read against: a resource carrying a named key
/// and a named value on ONE tag, one carrying them on TWO different tags, one
/// carrying neither, and one carrying no tag at all.
const FIXTURE: [Resource; 4] = [
    Resource {
        suffix: "pair",
        tags: &[("owner", "alice"), ("environment", "prod")],
    },
    Resource {
        suffix: "split",
        tags: &[("owner", "bob"), ("environment", "alice")],
    },
    Resource {
        suffix: "other",
        tags: &[("team", "alice"), ("environment", "dev")],
    },
    Resource {
        suffix: "bare",
        tags: &[],
    },
];

/// One row: the case, the filter the request carries, and the fixture suffixes
/// it must select.
struct Row {
    case: &'static str,
    keys: &'static [&'static str],
    values: &'static [&'static str],
    selected: &'static [&'static str],
}

/// The rows.
const ROWS: [Row; 11] = [
    Row {
        case: "no filter at all reports every resource, tagged or not",
        keys: &[],
        values: &[],
        selected: &["pair", "split", "other", "bare"],
    },
    Row {
        case: "one tag key",
        keys: &["owner"],
        values: &[],
        selected: &["pair", "split"],
    },
    Row {
        case: "two tag keys are inclusive",
        keys: &["owner", "team"],
        values: &[],
        selected: &["pair", "split", "other"],
    },
    Row {
        case: "one tag value",
        keys: &[],
        values: &["alice"],
        selected: &["pair", "split", "other"],
    },
    Row {
        case: "two tag values are inclusive",
        keys: &[],
        values: &["prod", "dev"],
        selected: &["pair", "other"],
    },
    Row {
        case: "a key and a value carried by ONE tag",
        keys: &["owner"],
        values: &["alice"],
        selected: &["pair"],
    },
    Row {
        case: "a key and a value whose only carrier holds them on one tag of its own",
        keys: &["environment"],
        values: &["alice"],
        selected: &["split"],
    },
    Row {
        case: "a key and a value no single tag combines",
        keys: &["owner"],
        values: &["dev"],
        selected: &[],
    },
    Row {
        case: "two keys and one value, matched by each carrier's own tag",
        keys: &["owner", "team"],
        values: &["alice"],
        selected: &["pair", "other"],
    },
    Row {
        case: "a key nothing carries",
        keys: &["absent"],
        values: &[],
        selected: &[],
    },
    Row {
        case: "a value nothing carries",
        keys: &[],
        values: &["absent"],
        selected: &[],
    },
];

/// The filter `row` sends, as the form fields an awsQuery request carries.
fn filter_of(row: &Row) -> Vec<(String, String)> {
    let mut params: Vec<(String, String)> = Vec::new();
    for (position, key) in row.keys.iter().enumerate() {
        params.push((
            format!("TagKeys.TagKey.{}", position + 1),
            (*key).to_string(),
        ));
    }
    for (position, value) in row.values.iter().enumerate() {
        params.push((
            format!("TagValues.TagValue.{}", position + 1),
            (*value).to_string(),
        ));
    }
    params
}

/// Drive one action with owned parameters.
async fn call_with(emulator: &Emulator, action: &str, params: &[(String, String)]) -> Answer {
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call(action, &borrowed).await
}

/// The `Tags` members a write carries for `tags`.
fn tag_params(tags: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut params = Vec::new();
    for (position, (key, value)) in tags.iter().enumerate() {
        params.push((
            format!("Tags.Tag.{}.Key", position + 1),
            (*key).to_string(),
        ));
        params.push((
            format!("Tags.Tag.{}.Value", position + 1),
            (*value).to_string(),
        ));
    }
    params
}

/// The fixture suffixes a row selects, as the identifiers the fixture names
/// them by.
fn expected_names(row: &Row) -> Vec<String> {
    row.selected
        .iter()
        .map(|suffix| format!("tagflt-{suffix}"))
        .collect()
}

/// RULE: `DescribeEventSubscriptions` selects the subscriptions the filter's
/// keys, values and key/value combinations name.
#[tokio::test]
async fn event_subscriptions_are_selected_by_key_value_and_combination() {
    let emulator = Emulator::new();
    for resource in &FIXTURE {
        let name = format!("tagflt-{}", resource.suffix);
        let mut params: Vec<(String, String)> = vec![
            ("SubscriptionName".to_string(), name.clone()),
            (
                "SnsTopicArn".to_string(),
                format!(
                    "arn:aws:sns:{REGION}:{}:tagflt-topic",
                    ::engine::emulator_account_id()
                ),
            ),
        ];
        params.extend(tag_params(resource.tags));
        let created = call_with(&emulator, "CreateEventSubscription", &params).await;
        assert_eq!(
            created.status, 200,
            "case seeding {name}: expected the create to be served, got {} with body {}",
            created.status, created.body
        );
    }

    for row in &ROWS {
        let answer = call_with(&emulator, "DescribeEventSubscriptions", &filter_of(row)).await;
        assert_eq!(
            answer.status, 200,
            "case {}: expected the read to be served, got {} with body {}",
            row.case, answer.status, answer.body
        );
        let expected = expected_names(row);
        let reported = all_text(&answer.body, "CustSubscriptionId");
        assert_eq!(
            reported, expected,
            "case {}: expected {expected:?}, got {reported:?}",
            row.case
        );
    }
}

/// RULE: the same filter selects CLUSTERS the same way — the rule is the read
/// surface's, not one operation's — and it is applied beside the identifier
/// filter rather than instead of it.
#[tokio::test]
async fn clusters_are_selected_by_the_same_filter() {
    let emulator = Emulator::new();
    for resource in &FIXTURE {
        let identifier = format!("tagflt-{}", resource.suffix);
        let mut params: Vec<(String, String)> = vec![
            ("ClusterIdentifier".to_string(), identifier.clone()),
            ("NodeType".to_string(), "ra3.xlplus".to_string()),
            ("MasterUsername".to_string(), "admin".to_string()),
            (
                "MasterUserPassword".to_string(),
                HARNESS_MASTER_PASSWORD.to_string(),
            ),
            ("ClusterType".to_string(), "single-node".to_string()),
        ];
        params.extend(tag_params(resource.tags));
        let created = call_with(&emulator, "CreateCluster", &params).await;
        assert_eq!(
            created.status, 200,
            "case seeding {identifier}: expected the create to be served, got {} with body {}",
            created.status, created.body
        );
    }

    for row in &ROWS {
        let answer = call_with(&emulator, "DescribeClusters", &filter_of(row)).await;
        assert_eq!(
            answer.status, 200,
            "case {}: expected the read to be served, got {} with body {}",
            row.case, answer.status, answer.body
        );
        let expected = expected_names(row);
        let reported = all_text(&answer.body, "ClusterIdentifier");
        assert_eq!(
            reported, expected,
            "case {}: expected {expected:?}, got {reported:?}",
            row.case
        );

        // The identifier filter and the tag filter are applied TOGETHER: the
        // one cluster the identifier names is reported only when the tags
        // select it too.
        let mut named = filter_of(row);
        named.push(("ClusterIdentifier".to_string(), "tagflt-pair".to_string()));
        let one = call_with(&emulator, "DescribeClusters", &named).await;
        let expected_one: Vec<String> = expected
            .iter()
            .filter(|name| name.as_str() == "tagflt-pair")
            .cloned()
            .collect();
        let reported_one = all_text(&one.body, "ClusterIdentifier");
        assert_eq!(
            reported_one, expected_one,
            "case {} with the identifier named: expected {expected_one:?}, got {reported_one:?}",
            row.case
        );
    }
}

/// RULE: `DescribeTags`, which reports the tags themselves, selects by the same
/// rule — and a resource one combination selects reports EVERY tag it carries,
/// not only the tag that matched.
#[tokio::test]
async fn described_tags_are_selected_by_the_same_filter() {
    let emulator = Emulator::new();
    for resource in &FIXTURE {
        let name = format!("tagflt-{}", resource.suffix);
        let created = emulator
            .call(
                "CreateClusterParameterGroup",
                &[
                    ("ParameterGroupName", name.as_str()),
                    (
                        "ParameterGroupFamily",
                        state::DEFAULT_PARAMETER_GROUP_FAMILY,
                    ),
                    ("Description", "a tag-filter fixture"),
                ],
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case seeding {name}: expected the create to be served, got {} with body {}",
            created.status, created.body
        );
        if resource.tags.is_empty() {
            continue;
        }
        let mut params: Vec<(String, String)> = vec![(
            "ResourceName".to_string(),
            state::parameter_group_arn(&name, REGION),
        )];
        params.extend(tag_params(resource.tags));
        let tagged = call_with(&emulator, "CreateTags", &params).await;
        assert_eq!(
            tagged.status, 200,
            "case tagging {name}: expected the write to be served, got {} with body {}",
            tagged.status, tagged.body
        );
    }

    for row in &ROWS {
        let answer = call_with(&emulator, "DescribeTags", &filter_of(row)).await;
        assert_eq!(
            answer.status, 200,
            "case {}: expected the read to be served, got {} with body {}",
            row.case, answer.status, answer.body
        );
        // Every tag of every resource the row selects, in the order the report
        // lists them: one resource's tags come in their keys' order.
        let mut expected: Vec<String> = Vec::new();
        for suffix in row.selected {
            let resource = FIXTURE
                .iter()
                .find(|resource| resource.suffix == *suffix)
                .expect("the fixture holds every selected suffix");
            let mut keys: Vec<&str> = resource.tags.iter().map(|(key, _)| *key).collect();
            keys.sort_unstable();
            expected.extend(keys.into_iter().map(str::to_string));
        }
        let reported = all_text(&answer.body, "Key");
        assert_eq!(
            reported, expected,
            "case {}: expected the tags of the selected resources ({expected:?}), got {reported:?}",
            row.case
        );
    }
}
