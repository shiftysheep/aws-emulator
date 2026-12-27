// SPDX-License-Identifier: CC0-1.0

//! WHICH topic-level configuration keys a reader of one topic is answered, driven end
//! to end over the same `MultiServiceRouter` the emulator serves from.
//!
//! RULE under test: the effective configuration a topic reads back with holds EXACTLY
//! the topic-level keys Amazon MSK's own broker software defines — the keys of the
//! Apache Kafka release MSK runs plus the one MSK adds for its own brokers, and no key
//! of an Apache release MSK does not run — each at that build's default, with the
//! entries the topic's own `Configs` set applied on top. A client can therefore ask for
//! any key the brokers define and be told its value, and never reads a key the brokers
//! do not define as defined.
//!
//! The key set is the crate's ONE statement of that configuration
//! ([`crate::kafka_harness::PUBLISHED_TOPIC_CONFIG_DEFAULTS`]), written out from the
//! broker software's published topic-level configuration rather than from the service's
//! own table, so an assertion cannot agree with a table that is wrong. The rows differ
//! along what the rule generalises over:
//! whether the topic sets any entries at all, how many, which FORM its `Configs` carried
//! them in (the JSON object an API client sends and the `name=value` lines of a Kafka
//! configuration file), whether the entries override published defaults, whether one of
//! them is the MSK-added key itself, and whether an entry names a key no default table
//! holds.
//!
//! The suite waits for the CONDITION a call needs (a cluster reporting `ACTIVE`) by
//! looking again, never for a span.

use std::collections::BTreeMap;

use serde_json::json;

use crate::kafka_harness::{
    pct, poll_until_active, reported_topic_configs, ClusterRequest, Emulator, Reply,
    PUBLISHED_TOPIC_CONFIG_DEFAULTS, TOPIC_CONFIG_KEYS_MSK_DOES_NOT_DEFINE,
};

/// One row: what the create submits as the topic's `Configs`, and the entries that
/// configuration SETS — reported over the defaults for every other key.
#[derive(Debug)]
struct Row {
    case: &'static str,
    topic: &'static str,
    /// The configuration text the create carries, `None` for a create that omits the
    /// member; encoded on the way out, since `Configs` is "Topic configurations
    /// encoded as a Base64 string".
    submitted: Option<&'static str>,
    /// `(name, value)` for each entry that configuration sets.
    sets: &'static [(&'static str, &'static str)],
}

/// `CreateTopic`: `POST /v1/clusters/{ClusterArn}/topics`.
async fn create_topic(emulator: &Emulator, cluster_arn: &str, row: &Row) -> Reply {
    let mut body = json!({
        "topicName": row.topic,
        "partitionCount": 2,
        "replicationFactor": 2,
    });
    if let Some(submitted) = row.submitted {
        body["configs"] = json!(::aws_smithy_types::base64::encode(submitted));
    }
    emulator
        .call(
            "POST",
            &format!("/v1/clusters/{}/topics", pct(cluster_arn)),
            Some(body),
        )
        .await
}

/// `DescribeTopic`: `GET /v1/clusters/{ClusterArn}/topics/{TopicName}`.
async fn describe_topic(emulator: &Emulator, cluster_arn: &str, name: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!("/v1/clusters/{}/topics/{}", pct(cluster_arn), pct(name)),
            None,
        )
        .await
}

/// RULE: every topic is answered exactly the key set MSK's brokers define, each key at
/// its default unless the topic set it.
#[tokio::test]
async fn a_topic_reads_back_the_key_set_msk_brokers_define() {
    let emulator = Emulator::new();
    let cluster = emulator
        .create_ok(&ClusterRequest::named("topic-config-key-set"))
        .await;
    poll_until_active(&emulator, &cluster, "topic-config-key-set").await;

    let rows: &[Row] = &[
        Row {
            case: "a topic that sets nothing",
            topic: "sets-nothing",
            submitted: None,
            sets: &[],
        },
        Row {
            case: "a topic whose configuration is empty",
            topic: "empty-configuration",
            submitted: Some(""),
            sets: &[],
        },
        Row {
            case: "one entry, as the JSON object an API client sends",
            topic: "one-entry",
            submitted: Some(r#"{"retention.ms":"7200000"}"#),
            sets: &[("retention.ms", "7200000")],
        },
        Row {
            case: "three entries, as the lines of a Kafka configuration file",
            topic: "properties-form",
            submitted: Some(
                "cleanup.policy=compact\nmax.message.bytes=2097152\nsegment.ms=120000\n",
            ),
            sets: &[
                ("cleanup.policy", "compact"),
                ("max.message.bytes", "2097152"),
                ("segment.ms", "120000"),
            ],
        },
        Row {
            case: "the key MSK adds for its own brokers, set by the topic itself",
            topic: "msk-key-set",
            submitted: Some(
                r#"{"remote.log.msk.disable.policy":"Delete","max.decompressed.message.bytes":"1048588"}"#,
            ),
            sets: &[
                ("remote.log.msk.disable.policy", "Delete"),
                ("max.decompressed.message.bytes", "1048588"),
            ],
        },
        Row {
            case: "an entry no default table names",
            topic: "unknown-key",
            submitted: Some(r#"{"my.own.setting":"7"}"#),
            sets: &[("my.own.setting", "7")],
        },
    ];

    for row in rows {
        let created = create_topic(&emulator, &cluster, row).await;
        assert_eq!(
            created.status, 200,
            "case {}: expected CreateTopic to return 200, got {} {}",
            row.case, created.status, created.body
        );
        let described = describe_topic(&emulator, &cluster, row.topic).await;
        assert_eq!(
            described.status, 200,
            "case {}: expected DescribeTopic to return 200, got {} {}",
            row.case, described.status, described.body
        );
        let reported: BTreeMap<String, String> =
            reported_topic_configs(described.at("/configs"), row.case);

        // Every key the brokers define is reported, at the topic's own value where it
        // set one and at the published default everywhere else.
        for (name, default) in PUBLISHED_TOPIC_CONFIG_DEFAULTS {
            let expected = row
                .sets
                .iter()
                .find(|(set, _)| set == name)
                .map_or(*default, |(_, value)| *value);
            assert_eq!(
                reported.get(*name).map(String::as_str),
                Some(expected),
                "case {}: expected {name}={expected:?}, got {:?}",
                row.case,
                reported.get(*name)
            );
        }

        // And no key beyond them, apart from an entry the topic set itself: a key the
        // brokers do not define is one a client must not read as defined.
        let unexpected: Vec<&String> = reported
            .keys()
            .filter(|name| {
                !PUBLISHED_TOPIC_CONFIG_DEFAULTS
                    .iter()
                    .any(|(defined, _)| defined == &name.as_str())
                    && !row.sets.iter().any(|(set, _)| set == &name.as_str())
            })
            .collect();
        assert!(
            unexpected.is_empty(),
            "case {}: the reported configuration must hold no key beyond the ones MSK's \
             brokers define and the ones the topic set, got {unexpected:?}",
            row.case
        );
        for absent in TOPIC_CONFIG_KEYS_MSK_DOES_NOT_DEFINE {
            assert_eq!(
                reported.get(*absent),
                None,
                "case {}: {absent} is no key of the build MSK runs, got {:?}",
                row.case,
                reported.get(*absent)
            );
        }
    }
}

/// RULE, the other half: the key set a reader is answered does not depend on what the
/// topic set — two topics of one cluster are answered the same keys, differing only in
/// the entries each set.
#[tokio::test]
async fn the_key_set_is_the_same_whatever_a_topic_sets() {
    let emulator = Emulator::new();
    let cluster = emulator
        .create_ok(&ClusterRequest::named("topic-config-key-set-shared"))
        .await;
    poll_until_active(&emulator, &cluster, "topic-config-key-set-shared").await;

    let bare = Row {
        case: "a topic that sets nothing",
        topic: "bare",
        submitted: None,
        sets: &[],
    };
    let configured = Row {
        case: "a topic that sets two entries",
        topic: "configured",
        submitted: Some(r#"{"retention.ms":"1","min.insync.replicas":"2"}"#),
        sets: &[("retention.ms", "1"), ("min.insync.replicas", "2")],
    };

    let mut answered: Vec<Vec<String>> = Vec::new();
    for row in [&bare, &configured] {
        let created = create_topic(&emulator, &cluster, row).await;
        assert_eq!(
            created.status, 200,
            "case {}: expected CreateTopic to return 200, got {} {}",
            row.case, created.status, created.body
        );
        let described = describe_topic(&emulator, &cluster, row.topic).await;
        let reported = reported_topic_configs(described.at("/configs"), row.case);
        for (name, value) in row.sets {
            assert_eq!(
                reported.get(*name).map(String::as_str),
                Some(*value),
                "case {}: expected the topic's own {name}={value}, got {:?}",
                row.case,
                reported.get(*name)
            );
        }
        answered.push(reported.keys().cloned().collect());
    }

    let (first, second) = (&answered[0], &answered[1]);
    assert_eq!(
        first, second,
        "case \"two topics of one cluster\": both must be answered the same configuration \
         keys, got {first:?} and {second:?}"
    );
    assert_eq!(
        first.len(),
        PUBLISHED_TOPIC_CONFIG_DEFAULTS.len(),
        "case \"two topics of one cluster\": expected the {} keys MSK's brokers define, got \
         {first:?}",
        PUBLISHED_TOPIC_CONFIG_DEFAULTS.len()
    );
}
