// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests pinning that EVERY reader of one index reports that index's whole record
//! — the reading the sibling suites leave open, because each of them drives a single reader
//! ([`super::index_schema_enriched_read_members`] the member set the modelled read serves,
//! [`super::index_schema_declared_aliases`] the names that point at the index,
//! [`super::index_settings_api`] the index's own settings API).
//!
//! The rule asserted, over a table of indexes rather than over one call: an index's record is
//! reported keyed by the index's own name and carries three sibling sections — `aliases` as an
//! object (EMPTY for an index no alias names rather than a member a client has to test for),
//! `mappings` carrying, for every property configured for automatic semantic enrichment, the
//! descriptor the service settles for it (the field the enrichment writes the property's
//! encoding into and the language it analyses the property in) and nothing of the kind on a
//! property configured for none, and `settings.index` carrying the index's own configuration
//! (the layout it was cut with, its replication, the ingest and search pipelines its enrichment
//! installs) beside the members the cluster fills in itself (the name the index was created
//! under, the id the cluster gave it, when it was created and the engine build it was created
//! on). That record is the index's, not one reader's: the modelled index read and the data
//! plane's own whole-index read answer the SAME three sections for one index, so a client
//! cannot be told two different configurations for it.
//!
//! The rows differ along how many properties the index enriches, which write enriched them
//! (the create, a later update), what each configuration names, whether the create named the
//! index's own layout and whether a name points at the index — so no row's expectation can be
//! met by a case keyed to the shape of one request. The id, the creation instant and the engine
//! build are values the cluster draws per index and per domain: the cases assert they are
//! PRESENT and of the form a settings read carries them in, never a literal.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::cluster_health::{
    NUMBER_OF_REPLICAS, NUMBER_OF_SHARDS,
};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::semantic_enrichment::{
    embedding_field, ingest_pipeline_id, search_pipeline_id, DEFAULT_LANGUAGE_OPTION,
    EMBEDDING_FIELD, LANGUAGE_OPTION, PROPERTY_ENRICHMENT,
};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    CREATED_NUMBER_OF_REPLICAS, CREATED_NUMBER_OF_SHARDS, CREATED_REPLICATION_TYPE, CREATION_DATE,
    PROVIDED_NAME, SETTING_VERSION, UUID, VERSION_CREATED,
};

use super::domain_lifecycle::{Emulator, DEFAULT_ACCESS_KEY_ID};
use super::domain_rest_data_plane::{endpoint_of, rest};
use super::index_registry::{created_index, index_serving_domain};
use super::index_schema_updates::{read_schema, updated_index};

/// The domain every case of this suite drives, created and settled once per test.
const DOMAIN: &str = "readers-agree";

/// The property every row maps WITHOUT asking for any enrichment, so each case also states
/// what a reader must not invent: a mapped property no write configured carries no descriptor.
const PLAIN_PROPERTY: &str = "kind";

/// The three sections an index's record is made of, the ones every reader of it answers.
const SECTIONS: [&str; 3] = ["aliases", "mappings", "settings"];

/// The index the second test drives, created with one enriched property.
const PUBLISHED_FORMS_INDEX: &str = "published-forms";

/// The property that index enriches, and the embedding field, language, layout and pipeline
/// names the service settles for it, each written out as the form AWS publishes rather than
/// read off the crate — so a change to any of those forms fails this suite instead of being
/// compared against itself.
const PUBLISHED_PROPERTY: &str = "title";
const PUBLISHED_EMBEDDING_FIELD: &str = "title_embedding";
const PUBLISHED_LANGUAGE: &str = "ENGLISH";
const PUBLISHED_SHARDS: &str = "5";
const PUBLISHED_REPLICAS: &str = "1";
const PUBLISHED_REPLICATION: &str = "DOCUMENT";
const PUBLISHED_INGEST_PIPELINE: &str = "published-forms-ingest-pipeline";
const PUBLISHED_SEARCH_PIPELINE: &str = "published-forms-search-pipeline";

/// The value standing at a `/`-separated path of a reported document, so a case states one
/// expectation per member whatever the nesting around it.
fn at<'v>(document: &'v Value, path: &str) -> Option<&'v Value> {
    let mut node = document;
    for section in path.split('/') {
        node = node.get(section)?;
    }
    Some(node)
}

/// The text standing at that path, and `None` where nothing or a non-text value stands there.
fn text(document: &Value, path: &str) -> Option<String> {
    at(document, path)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Whether `value` is written as a string of digits — the form every reported setting that
/// counts something carries, since a setting is reported as the text it spells.
fn is_digits(value: Option<&str>) -> bool {
    value.is_some_and(|value| !value.is_empty() && value.chars().all(|digit| digit.is_ascii_digit()))
}

/// One property an index enriches: the configuration its mapping asks for, and the language
/// the readers must then report for it.
struct Enriched {
    property: &'static str,
    configuration: Value,
    language: &'static str,
}

/// An enrichment a client turns on by the flag alone, which the service analyses in the
/// language it settles where none is named.
fn enabled(property: &'static str) -> Enriched {
    Enriched {
        property,
        configuration: json!({ "enabled": true }),
        language: DEFAULT_LANGUAGE_OPTION,
    }
}

/// The mappings document a write carries for `properties`, beside the plain property every
/// row maps.
fn mapping(properties: &[&Enriched], plain: bool) -> Value {
    let mut mapped: serde_json::Map<String, Value> = properties
        .iter()
        .map(|enriched| {
            (
                enriched.property.to_string(),
                json!({
                    "type": "text",
                    PROPERTY_ENRICHMENT: enriched.configuration.clone()
                }),
            )
        })
        .collect();
    if plain {
        mapped.insert(PLAIN_PROPERTY.to_string(), json!({ "type": "keyword" }));
    }
    json!({ "mappings": { "properties": mapped } })
}

/// One index whose record both readers are asked for: the aliases and the layout its create
/// declared, the properties that create enriched, the properties a later update enriched, and
/// the layout the readers must therefore report.
struct Row {
    case: &'static str,
    index: &'static str,
    aliases: Option<Value>,
    layout: Option<Value>,
    created: Vec<Enriched>,
    updated: Vec<Enriched>,
    shards: String,
    replicas: String,
}

/// The table: one row per way an index comes to hold the record it holds.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one property enriched by the create, no name pointing at the index",
            index: "agreed-enriched",
            aliases: None,
            layout: None,
            created: vec![enabled("title")],
            updated: Vec::new(),
            shards: CREATED_NUMBER_OF_SHARDS.to_string(),
            replicas: CREATED_NUMBER_OF_REPLICAS.to_string(),
        },
        Row {
            case: "a second property enriched by a later update, beside a declared name",
            index: "agreed-aliased",
            aliases: Some(json!({ "agreed-catalog": {} })),
            layout: None,
            created: vec![enabled("title")],
            updated: vec![enabled("summary")],
            shards: CREATED_NUMBER_OF_SHARDS.to_string(),
            replicas: CREATED_NUMBER_OF_REPLICAS.to_string(),
        },
        Row {
            case: "a create naming its own layout and enriching two properties, one of them \
                   naming its language",
            index: "agreed-laid-out",
            aliases: None,
            layout: Some(json!({ NUMBER_OF_SHARDS: 2, NUMBER_OF_REPLICAS: 0 })),
            created: vec![
                enabled("title"),
                Enriched {
                    property: "summary",
                    configuration: json!({ LANGUAGE_OPTION: "FRENCH" }),
                    language: "FRENCH",
                },
            ],
            updated: Vec::new(),
            shards: "2".to_string(),
            replicas: "0".to_string(),
        },
        Row {
            case: "an index that enriches no property at all",
            index: "agreed-plain",
            aliases: None,
            layout: None,
            created: Vec::new(),
            updated: Vec::new(),
            shards: CREATED_NUMBER_OF_SHARDS.to_string(),
            replicas: CREATED_NUMBER_OF_REPLICAS.to_string(),
        },
    ]
}

/// The schema the row's create carries: the mappings it writes, beside the layout and the
/// aliases it declares where it declares any.
fn created_schema(row: &Row) -> Value {
    let mut schema = mapping(&row.created.iter().collect::<Vec<_>>(), true);
    if let Some(layout) = &row.layout {
        schema["settings"] = json!({ "index": layout.clone() });
    }
    if let Some(aliases) = &row.aliases {
        schema["aliases"] = aliases.clone();
    }
    schema
}

/// The record the data plane's own whole-index read (`GET /{index}`) answers for `index`,
/// taken out from under the name the read asked about.
async fn plane_record(emulator: &Emulator, host: &str, index: &str, case: &str) -> Value {
    let answer = rest(
        emulator,
        DEFAULT_ACCESS_KEY_ID,
        host,
        "GET",
        &format!("/{index}"),
        None,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected GET /{index} to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body[index].clone()
}

/// RULE: the index's whole record stands in `record` — the aliases that point at it, the
/// descriptor of every property enriched so far and of no other mapped property, and the
/// settings block with the layout, the enrichment pipelines and the members the cluster fills
/// in itself.
fn assert_whole_record(record: &Value, row: &Row, enriched: &[&Enriched], reader: &str) {
    let case = format!("{} ({reader})", row.case);
    for section in SECTIONS {
        assert!(
            at(record, section).is_some_and(Value::is_object),
            "case {case}: expected the {section} section as an object, got {:?}",
            at(record, section)
        );
    }
    let expected_aliases = row.aliases.clone().unwrap_or_else(|| json!({}));
    assert_eq!(
        at(record, "aliases"),
        Some(&expected_aliases),
        "case {case}: expected the aliases {expected_aliases:?}, got {:?}",
        at(record, "aliases")
    );

    // The descriptor of every property enriched so far, whichever write enriched it.
    for enriched in enriched {
        let configuration =
            format!("mappings/properties/{}/{PROPERTY_ENRICHMENT}", enriched.property);
        let expected = embedding_field(enriched.property);
        assert_eq!(
            text(record, &format!("{configuration}/{EMBEDDING_FIELD}")).as_deref(),
            Some(expected.as_str()),
            "case {case}: expected {} to carry the embedding field {expected:?}, got {:?}",
            enriched.property,
            at(record, &configuration)
        );
        assert_eq!(
            text(record, &format!("{configuration}/{LANGUAGE_OPTION}")).as_deref(),
            Some(enriched.language),
            "case {case}: expected {} to carry the language {:?}, got {:?}",
            enriched.property,
            enriched.language,
            at(record, &configuration)
        );
    }
    // And nothing of the kind on the property no write configured for enrichment.
    let plain = format!("mappings/properties/{PLAIN_PROPERTY}");
    assert!(
        at(record, &plain).is_some_and(Value::is_object),
        "case {case}: expected {PLAIN_PROPERTY} still mapped, got {:?}",
        at(record, &plain)
    );
    assert!(
        at(record, &format!("{plain}/{PROPERTY_ENRICHMENT}")).is_none(),
        "case {case}: expected no descriptor on the unenriched {PLAIN_PROPERTY}, got {:?}",
        at(record, &format!("{plain}/{PROPERTY_ENRICHMENT}"))
    );

    // Every settings member whose value FOLLOWS from the index's own record.
    let mut derived = vec![
        (PROVIDED_NAME.to_string(), row.index.to_string()),
        (NUMBER_OF_SHARDS.to_string(), row.shards.clone()),
        (NUMBER_OF_REPLICAS.to_string(), row.replicas.clone()),
        (
            "replication/type".to_string(),
            CREATED_REPLICATION_TYPE.to_string(),
        ),
    ];
    // The pipelines are the ones the ENRICHMENT installs, so an index enriching nothing names
    // neither of them.
    if enriched.is_empty() {
        for pipeline in ["default_pipeline", "search/default_pipeline"] {
            let path = format!("settings/index/{pipeline}");
            assert!(
                at(record, &path).is_none(),
                "case {case}: expected no {pipeline} for an index enriching nothing, got {:?}",
                at(record, &path)
            );
        }
    } else {
        derived.push(("default_pipeline".to_string(), ingest_pipeline_id(row.index)));
        derived.push((
            "search/default_pipeline".to_string(),
            search_pipeline_id(row.index),
        ));
    }
    for (member, expected) in derived {
        let path = format!("settings/index/{member}");
        assert_eq!(
            text(record, &path).as_deref(),
            Some(expected.as_str()),
            "case {case}: expected {member} reported as {expected:?}, got {:?}",
            at(record, &path)
        );
    }

    // And the members the cluster DRAWS: present, and of the form a settings read carries them
    // in — the id as text, the creation instant and the engine build as decimals.
    assert!(
        text(record, &format!("settings/index/{UUID}")).is_some_and(|id| !id.is_empty()),
        "case {case}: expected the id the cluster gave the index, got {:?}",
        at(record, &format!("settings/index/{UUID}"))
    );
    for member in [
        CREATION_DATE.to_string(),
        format!("{SETTING_VERSION}/{VERSION_CREATED}"),
    ] {
        let path = format!("settings/index/{member}");
        assert!(
            is_digits(text(record, &path).as_deref()),
            "case {case}: expected {member} reported as the text of a decimal, got {:?}",
            at(record, &path)
        );
    }
}

#[tokio::test]
async fn every_reader_of_one_index_reports_the_same_record() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;
    let host = endpoint_of(&emulator, DOMAIN);

    for row in rows() {
        created_index(&emulator, DOMAIN, row.index, &created_schema(&row), row.case).await;
        let mut enriched: Vec<&Enriched> = row.created.iter().collect();
        for property in &row.updated {
            updated_index(
                &emulator,
                DOMAIN,
                row.index,
                &mapping(&[property], false),
                row.case,
            )
            .await;
            enriched.push(property);
        }

        // Each reader answers the index's whole record …
        let modelled = read_schema(&emulator, DOMAIN, row.index, row.case).await;
        assert_whole_record(&modelled, &row, &enriched, "the modelled read");
        let plane = plane_record(&emulator, &host, row.index, row.case).await;
        assert_whole_record(&plane, &row, &enriched, "the data plane's whole-index read");

        // … and it is ONE record: the two readers answer the same three sections for it.
        for section in SECTIONS {
            assert_eq!(
                at(&modelled, section),
                at(&plane, section),
                "case {}: expected both readers to report the same {section}, got {:?} from the \
                 modelled read and {:?} from the data plane",
                row.case,
                at(&modelled, section),
                at(&plane, section)
            );
        }
    }
}

#[tokio::test]
async fn an_enriched_index_is_read_back_in_the_forms_the_service_publishes() {
    // The sibling test above states every expectation as a function of the index's record; this
    // one pins the FORMS those functions have to produce, written out as literals, so a change
    // to the embedding field's naming, the language the service settles, the layout a create
    // cuts an index with or the names of the pipelines an enrichment installs fails here rather
    // than being compared against itself.
    let emulator = Emulator::new();
    index_serving_domain(&emulator, "published-forms-domain").await;
    let host = endpoint_of(&emulator, "published-forms-domain");
    let case = "an index enriching one property by its create";

    created_index(
        &emulator,
        "published-forms-domain",
        PUBLISHED_FORMS_INDEX,
        &json!({
            "mappings": {
                "properties": {
                    PUBLISHED_PROPERTY: {
                        "type": "text",
                        PROPERTY_ENRICHMENT: { "enabled": true }
                    }
                }
            }
        }),
        case,
    )
    .await;

    let modelled = read_schema(
        &emulator,
        "published-forms-domain",
        PUBLISHED_FORMS_INDEX,
        case,
    )
    .await;
    let plane = plane_record(&emulator, &host, PUBLISHED_FORMS_INDEX, case).await;

    let expected = [
        (
            format!("mappings/properties/{PUBLISHED_PROPERTY}/{PROPERTY_ENRICHMENT}/{EMBEDDING_FIELD}"),
            PUBLISHED_EMBEDDING_FIELD,
        ),
        (
            format!("mappings/properties/{PUBLISHED_PROPERTY}/{PROPERTY_ENRICHMENT}/{LANGUAGE_OPTION}"),
            PUBLISHED_LANGUAGE,
        ),
        (
            format!("settings/index/{NUMBER_OF_SHARDS}"),
            PUBLISHED_SHARDS,
        ),
        (
            format!("settings/index/{NUMBER_OF_REPLICAS}"),
            PUBLISHED_REPLICAS,
        ),
        (
            "settings/index/replication/type".to_string(),
            PUBLISHED_REPLICATION,
        ),
        (
            "settings/index/default_pipeline".to_string(),
            PUBLISHED_INGEST_PIPELINE,
        ),
        (
            "settings/index/search/default_pipeline".to_string(),
            PUBLISHED_SEARCH_PIPELINE,
        ),
    ];
    for (reader, record) in [("the modelled read", &modelled), ("the data plane", &plane)] {
        for (path, published) in &expected {
            assert_eq!(
                text(record, path).as_deref(),
                Some(*published),
                "case {case} ({reader}): expected {path} reported as {published:?}, got {:?}",
                at(record, path)
            );
        }
    }
}
