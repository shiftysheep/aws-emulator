// SPDX-License-Identifier: CC0-1.0

//! The members a served `AccessDecision` carries that this checkout's Smithy model declares
//! nowhere: the flags that say HOW a principal's `SELECT` is narrowed, and the metadata each
//! contributing grant is reported with.
//!
//! # The gap this closes
//!
//! The model a service crate is generated from is a SNAPSHOT of the API, and the served wire
//! carries more of an access decision than it declares. `SelectActionDetails` declares the
//! three members that say WHAT the access is narrowed to — the columns, the one row predicate
//! and the per-column predicates — and `AccessContribution` the five that say what one record
//! hands over (`smithy_query(query="shape",shape="SelectActionDetails"`/`"AccessContribution",
//! model_path="services/service-com-amazonaws-lakeformation-awslakeformation/smithy-model/com-amazonaws-lakeformation-awslakeformation.json")`),
//! while the wire answers beside them:
//!
//! * on the `SELECT` details, one boolean per DIMENSION the access is narrowed along —
//!   columns, cells, rows — and one for whether it is narrowed at all;
//! * on every contribution, a map naming what the record contributes (the whole of what it is
//!   held on, or part of it), the human-readable reason it contributes, the account that holds
//!   it and the kind of policy it is.
//!
//! `AnalyzeAccess` exists so a client can EXPLAIN an access decision, and those are the
//! members an explanation is read from: without them a client cannot tell that an access is
//! column-filtered and therefore partial, and reads no reason for any contribution at all.
//!
//! # Where the values come from
//!
//! Nothing here invents one. Each is DERIVED from the modelled members of the very body the
//! framework renderer just wrote out of the records the handler read
//! ([`crate::state::analyzed_access`]), so a flag and the member it is about can never report
//! two different answers:
//!
//! * a dimension's flag is whether the modelled member that reports that dimension is there,
//!   each of which is documented as "present only when access is limited to" that dimension,
//!   and the partial-access flag is whether ANY of them is;
//! * a contribution's metadata is read off the resource the record is held on and the source
//!   it applies through — the two members that say what the record is and where it comes from.
//!
//! # Why it is written here
//!
//! A member the model declares nowhere cannot be a field of a generated shape
//! (`smithy_macros::smithy` refuses a field no Smithy member backs), so neither a handler nor
//! the schema serializer in this crate can write it. It is written over the rendered body
//! instead, at the one seam this service owns over every answer it writes
//! ([`super::rest_json_error_body::LakeFormationRestJson`]), beside the sibling rule for the
//! members a served `DataLakeSettings` carries ([`super::served_data_lake_settings_members`]).
//!
//! The rewrite ITSELF is not this module's: the body is read and written back value by value
//! through the shared plumbing every service whose wire carries an unmodelled member uses
//! ([`::service_common::success_body_members`]), so every VALUE the renderer wrote is written
//! back byte for byte and a response this rule owns nothing about — a failure, a streamed
//! body, another operation's answer — is left exactly as the renderer wrote it. What the
//! rewrite does not preserve is the ORDER of the members of each object it rewrites, which
//! carries no meaning on this protocol.
//!
//! REMOVE this rewrite when the model is refreshed to a snapshot that declares the members:
//! they are then fields of the two shapes like any other, and
//! `tests/all/served_access_decision_members.rs` pins the wire form either way.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::serde_json::value::RawValue;
use ::serde_json::Value;
use ::service_common::success_body_members::{raw_value, with_rewritten_success_body, RawObject};

/// The operation whose success body carries an `AccessDecision`
/// (`smithy_query(query="operation",operation="AnalyzeAccess")` reports the single output
/// member `AccessDecision`).
const ANALYZE_ACCESS: &str = "AnalyzeAccess";

/// The member the analysis answers the decision under.
const ACCESS_DECISION: &str = "AccessDecision";

/// The decision's modelled `SELECT` details (`AccessDecision$SelectActionDetails`).
const SELECT_ACTION_DETAILS: &str = "SelectActionDetails";

/// The decision's modelled contributions (`AccessDecision$ContributingGrants`).
const CONTRIBUTING_GRANTS: &str = "ContributingGrants";

/// One served flag per dimension the `SELECT` access can be narrowed along, each paired with
/// the modelled member that reports that dimension — the member whose own documentation is
/// the flag's rule ("Present only when access is limited to some columns" / "… to some rows" /
/// "… when different row filters apply to different columns").
const FILTERING_FLAGS: [(&str, &str); 3] = [
    ("IsColumnFiltering", "AuthorizedColumns"),
    ("IsRowFiltering", "RowFilter"),
    ("IsCellFiltering", "CellFilters"),
];

/// The served flag reporting whether the access is narrowed AT ALL: whether any dimension
/// above narrows it.
const IS_PARTIAL_ACCESS: &str = "IsPartialAccess";

/// The served map one contribution is reported with.
const METADATA_MAP: &str = "MetadataMap";

/// Its key naming what the record contributes of what it is held on.
const CONTRIBUTION: &str = "contribution";

/// Its key carrying the human-readable reason the record contributes.
const ISSUING_REASON: &str = "issuingReason";

/// Its key naming the account that holds the record.
const ISSUER: &str = "issuer";

/// Its key naming the kind of policy the record is.
const POLICY_TYPE: &str = "policyType";

/// What `contribution` reports for a record handing over the whole of what it is held on.
const ALLOW: &str = "ALLOW";

/// What it reports for one handing over only part of it.
const ALLOW_PARTIALLY: &str = "ALLOW_PARTIALLY";

/// What `policyType` reports: Lake Formation permissions are grants, and a record of this
/// store is only ever an allowance — nothing in this model denies a permission.
const ALLOW_POLICY: &str = "Allow";

/// What separates the source a record applies through from the reason it contributes.
const REASON_SEPARATOR: &str = " : ";

/// The modelled member naming how the record applies to the principal
/// (`AccessContribution$IssuingSource`).
const ISSUING_SOURCE: &str = "IssuingSource";

/// The modelled member naming what the record is held on (`AccessContribution$Resource`).
const RESOURCE: &str = "Resource";

/// The resource member a column-scoped record is held on (`Resource$TableWithColumns`).
const TABLE_WITH_COLUMNS: &str = "TableWithColumns";

/// The resource member a record scoped by a data cells filter is held on
/// (`Resource$DataCellsFilter`).
const DATA_CELLS_FILTER: &str = "DataCellsFilter";

/// The two ways a column-scoped record names the columns it admits, "at least one of" which it
/// carries (`TableWithColumnsResource$ColumnNames` / `$ColumnWildcard`), and the member a
/// wildcard names the columns it leaves out in.
const COLUMN_NAMES: &str = "ColumnNames";
const COLUMN_WILDCARD: &str = "ColumnWildcard";
const EXCLUDED_COLUMN_NAMES: &str = "ExcludedColumnNames";

/// Every kind of resource a record can be held on, each with the noun phrase the reason names
/// it by, in the order `Resource` declares its members
/// (`smithy_query(query="shape",shape="Resource")`).
///
/// A record held on a table's columns, and one held on a data cells filter of a table, are
/// both held on a TABLE: the column list and the filter are how such a record narrows the
/// table, not another kind of resource.
const RESOURCE_KINDS: [(&str, &str); 12] = [
    ("AnyResource", "a resource"),
    ("Catalog", "a catalog"),
    ("Database", "a database"),
    ("Table", "a table"),
    (TABLE_WITH_COLUMNS, "a table"),
    ("DataLocation", "a data location"),
    (DATA_CELLS_FILTER, "a table"),
    ("LFTag", "an LF-Tag"),
    ("LFTagPolicy", "an LF-Tag policy"),
    ("LFTagExpression", "an LF-Tag expression"),
    ("RLSPolicy", "a row-level security policy"),
    ("UserDefinedFunction", "a user-defined function"),
];

/// The resource member every kind of resource carries the Data Catalog it belongs to in, and
/// the name a data cells filter's resource carries the catalog of its TABLE under
/// (`DataCellsFilterResource$TableCatalogId`).
const CATALOG_ID: &str = "CatalogId";
const TABLE_CATALOG_ID: &str = "TableCatalogId";

/// One boolean as its own JSON bytes.
fn flag(value: bool) -> &'static str {
    if value {
        "true"
    } else {
        "false"
    }
}

/// The `SELECT` details `details` as this service sends them — the filtering flags beside the
/// modelled members — or `None` when this rule owns nothing about them: a value that is not a
/// JSON object, or one already carrying every flag.
fn served_select_action_details(details: &RawValue) -> Option<Vec<u8>> {
    let mut object: RawObject = ::serde_json::from_str(details.get()).ok()?;
    let narrowed: Vec<(&str, bool)> = FILTERING_FLAGS
        .iter()
        .map(|(served, modelled)| (*served, object.contains_key(*modelled)))
        .collect();
    let partial = narrowed.iter().any(|(_, narrowed)| *narrowed);
    if narrowed
        .iter()
        .all(|(served, _)| object.contains_key(*served))
        && object.contains_key(IS_PARTIAL_ACCESS)
    {
        return None;
    }
    // Each flag is added only where the body does not carry it already, so a model refreshed
    // to declare ONE of them keeps the renderer's own value for that one and the others are
    // still reported.
    for (served, narrowed) in narrowed
        .iter()
        .copied()
        .chain(::std::iter::once((IS_PARTIAL_ACCESS, partial)))
    {
        object
            .entry(served.to_string())
            .or_insert(raw_value(flag(narrowed).as_bytes())?);
    }
    ::serde_json::to_vec(&object).ok()
}

/// Whether a record held on `resource` hands over only PART of the table it is held on: a
/// column-scoped record that names the columns it admits (or excludes some of them), and a
/// record scoped by a data cells filter, which admits the cells its filter admits.
///
/// A column-scoped record whose wildcard excludes nothing admits every column of the table, so
/// it narrows nothing — the same reading the typed side makes of that pair
/// ([`crate::state::admitted_columns`]).
fn narrows_the_resource(resource: &RawObject) -> bool {
    if resource.contains_key(DATA_CELLS_FILTER) {
        return true;
    }
    let Some(columns) = resource
        .get(TABLE_WITH_COLUMNS)
        .and_then(|columns| ::serde_json::from_str::<Value>(columns.get()).ok())
    else {
        return false;
    };
    let named = columns
        .get(COLUMN_NAMES)
        .and_then(Value::as_array)
        .is_some_and(|names| !names.is_empty());
    let excluded = columns
        .get(COLUMN_WILDCARD)
        .and_then(|wildcard| wildcard.get(EXCLUDED_COLUMN_NAMES))
        .and_then(Value::as_array)
        .is_some_and(|names| !names.is_empty());
    named || excluded
}

/// The noun phrase the reason names the kind of resource `resource` addresses by, or `None`
/// for a value naming no kind of resource this model declares.
fn resource_kind(resource: &RawObject) -> Option<&'static str> {
    RESOURCE_KINDS
        .iter()
        .find(|(member, _)| resource.contains_key(*member))
        .map(|(_, phrase)| *phrase)
}

/// The account that holds a record held on `resource`: the Data Catalog the resource belongs
/// to, which is an account id ("The identifier for the Data Catalog. By default, the account
/// ID."). A resource member naming none belongs to the caller's own catalog, which is the
/// catalog the analysis itself is made in ([`crate::state::resolve_catalog_id`]).
fn issuing_account(resource: &RawObject) -> String {
    let named = resource.values().find_map(|addressed| {
        let addressed: Value = ::serde_json::from_str(addressed.get()).ok()?;
        [CATALOG_ID, TABLE_CATALOG_ID]
            .iter()
            .find_map(|member| addressed.get(*member).and_then(Value::as_str))
            .filter(|catalog| !catalog.is_empty())
            .map(ToString::to_string)
    });
    named.unwrap_or_else(|| crate::state::resolve_catalog_id(None))
}

/// `token` as the `IssuingSource` documentation words that same source: each word of the
/// enumerated token capitalised ("Explicitly Granted", "Data Lake Administrator"), which is the
/// form a contribution's reason names its source in.
fn worded_source(token: &str) -> String {
    token
        .split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut letters = word.chars();
            match letters.next() {
                Some(first) => first
                    .to_uppercase()
                    .chain(letters.flat_map(char::to_lowercase))
                    .collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// What one contribution HANDS OVER of what it is held on, as its reason words it: the whole
/// of it, part of it, or — for the access a catalog's administrators hold with no grant behind
/// it — the administration itself.
fn contributed_scope(resource: &RawObject, source: &str) -> &'static str {
    if source == crate::state::DATA_LAKE_ADMINISTRATOR {
        return "Administrator access";
    }
    if narrows_the_resource(resource) {
        if resource.contains_key(DATA_CELLS_FILTER) {
            return "Partial cell grant";
        }
        return "Partial column grant";
    }
    "Full grant"
}

/// The contribution `entry` as this service sends it — the metadata map beside the modelled
/// members — or the bytes it was rendered with where this rule owns nothing about it: a value
/// that is not a JSON object, one naming no resource this model declares, and one already
/// carrying the map.
fn served_contribution(entry: &RawValue) -> Vec<u8> {
    let rendered = || entry.get().as_bytes().to_vec();
    let Ok(mut object) = ::serde_json::from_str::<RawObject>(entry.get()) else {
        return rendered();
    };
    if object.contains_key(METADATA_MAP) {
        return rendered();
    }
    let source = object
        .get(ISSUING_SOURCE)
        .and_then(|source| ::serde_json::from_str::<Value>(source.get()).ok())
        .and_then(|source| source.as_str().map(ToString::to_string))
        .unwrap_or_default();
    let Some(resource) = object
        .get(RESOURCE)
        .and_then(|resource| ::serde_json::from_str::<RawObject>(resource.get()).ok())
    else {
        return rendered();
    };
    let Some(kind) = resource_kind(&resource) else {
        return rendered();
    };
    let scope = contributed_scope(&resource, &source);
    let contributed = if narrows_the_resource(&resource) {
        ALLOW_PARTIALLY
    } else {
        ALLOW
    };
    let metadata: ::std::collections::BTreeMap<&str, String> = [
        (CONTRIBUTION, contributed.to_string()),
        (
            ISSUING_REASON,
            format!(
                "{}{REASON_SEPARATOR}{scope} on {kind}",
                worded_source(&source)
            ),
        ),
        (ISSUER, issuing_account(&resource)),
        (POLICY_TYPE, ALLOW_POLICY.to_string()),
    ]
    .into_iter()
    .collect();
    let Ok(metadata) = ::serde_json::to_vec(&metadata) else {
        return rendered();
    };
    let Some(metadata) = raw_value(&metadata) else {
        return rendered();
    };
    object.insert(METADATA_MAP.to_string(), metadata);
    ::serde_json::to_vec(&object).unwrap_or_else(|_| rendered())
}

/// Every contribution of `list` as this service sends them, or `None` when this rule adds
/// nothing to any of them.
fn served_contributing_grants(list: &RawValue) -> Option<Vec<u8>> {
    let entries: Vec<&RawValue> = ::serde_json::from_str(list.get()).ok()?;
    let served: Vec<Vec<u8>> = entries.iter().copied().map(served_contribution).collect();
    if served
        .iter()
        .zip(&entries)
        .all(|(served, rendered)| served.as_slice() == rendered.get().as_bytes())
    {
        return None;
    }
    let values: Vec<&RawValue> = served
        .iter()
        .map(|served| raw_value(served.as_slice()))
        .collect::<Option<Vec<&RawValue>>>()?;
    ::serde_json::to_vec(&values).ok()
}

/// The decision `decision` as this service sends it — the served members on the `SELECT`
/// details and on each contribution — or `None` when this rule owns nothing about it.
fn served_decision(decision: &RawValue) -> Option<Vec<u8>> {
    // Each member's own rewritten bytes, taken first so they outlive the object that carries
    // them.
    let details = {
        let object: RawObject = ::serde_json::from_str(decision.get()).ok()?;
        object
            .get(SELECT_ACTION_DETAILS)
            .copied()
            .and_then(served_select_action_details)
    };
    let grants = {
        let object: RawObject = ::serde_json::from_str(decision.get()).ok()?;
        object
            .get(CONTRIBUTING_GRANTS)
            .copied()
            .and_then(served_contributing_grants)
    };
    if details.is_none() && grants.is_none() {
        return None;
    }
    let mut object: RawObject = ::serde_json::from_str(decision.get()).ok()?;
    if let Some(details) = &details {
        object.insert(SELECT_ACTION_DETAILS.to_string(), raw_value(details)?);
    }
    if let Some(grants) = &grants {
        object.insert(CONTRIBUTING_GRANTS.to_string(), raw_value(grants)?);
    }
    ::serde_json::to_vec(&object).ok()
}

/// `body` as this service sends it for `operation` — the served members on the decision the
/// body carries — or `None` when this rule owns nothing about it: another operation's body, a
/// body carrying no decision, or one already carrying them.
#[must_use]
pub fn served_success_body(operation: &str, body: &[u8]) -> Option<Vec<u8>> {
    if operation != ANALYZE_ACCESS {
        return None;
    }
    let served = {
        let object: RawObject = ::serde_json::from_slice(body).ok()?;
        served_decision(object.get(ACCESS_DECISION).copied()?)?
    };
    let mut object: RawObject = ::serde_json::from_slice(body).ok()?;
    object.insert(ACCESS_DECISION.to_string(), raw_value(&served)?);
    ::serde_json::to_vec(&object).ok()
}

/// `resp` as this service answers `operation`: a success whose decision carries the members the
/// served wire carries ([`served_success_body`]).
#[must_use]
pub fn with_served_success_body(operation: &str, resp: RtResponse) -> RtResponse {
    with_rewritten_success_body(resp, |body| served_success_body(operation, body))
}

#[cfg(test)]
mod tests {
    //! The rewriting rule, driven on bodies built by hand. The wire behaviour it adds up to —
    //! what an analysis answers for a principal whose access each kind of record narrows, over
    //! this service's own wire — is `tests/all/served_access_decision_members.rs`.

    use super::*;

    /// An analysis' body carrying `decision` as its `AccessDecision`.
    fn body(decision: &str) -> String {
        format!(r#"{{"AccessDecision":{decision}}}"#)
    }

    /// The decision an analysis answers, rewritten, as a JSON value.
    fn served(decision: &str) -> Value {
        let rendered = body(decision);
        let rewritten = served_success_body(ANALYZE_ACCESS, rendered.as_bytes())
            .unwrap_or_else(|| panic!("case {decision:?}: expected a rewritten body"));
        let document: Value =
            ::serde_json::from_slice(&rewritten).expect("the rewritten body is JSON");
        document[ACCESS_DECISION].clone()
    }

    /// RULE: each filtering flag reports whether the modelled member that reports its
    /// dimension is there, and the partial-access flag whether any of them is. The rows differ
    /// along which dimensions the details report.
    #[test]
    fn the_filtering_flags_report_the_dimensions_the_details_narrow() {
        // (case, the details as rendered, column, row, cell)
        let rows: [(&str, &str, bool, bool, bool); 5] = [
            (
                "columns alone",
                r#"{"AuthorizedColumns":["id"]}"#,
                true,
                false,
                false,
            ),
            (
                "rows alone",
                r#"{"RowFilter":{"FilterExpression":"region='us'"}}"#,
                false,
                true,
                false,
            ),
            (
                "per-column predicates alone",
                r#"{"CellFilters":[{"ColumnName":"id","RowFilterExpression":"TRUE"}]}"#,
                false,
                false,
                true,
            ),
            (
                "columns and rows together",
                r#"{"AuthorizedColumns":["id"],"RowFilter":{"FilterExpression":"TRUE"}}"#,
                true,
                true,
                false,
            ),
            ("no dimension at all", "{}", false, false, false),
        ];

        for (case, details, column, row, cell) in rows {
            let answered = served(&format!(r#"{{"SelectActionDetails":{details}}}"#));
            let reported = &answered[SELECT_ACTION_DETAILS];
            for (served, expected) in [
                ("IsColumnFiltering", column),
                ("IsRowFiltering", row),
                ("IsCellFiltering", cell),
                (IS_PARTIAL_ACCESS, column || row || cell),
            ] {
                assert_eq!(
                    reported[served].as_bool(),
                    Some(expected),
                    "case {case:?}: expected {served} {expected}, got {reported}"
                );
            }
        }
    }

    /// RULE: a contribution's metadata names what the record hands over, the reason it
    /// contributes (its source as the documentation words it, then the scope and the kind of
    /// resource), the account that holds it and the kind of policy. The rows differ along the
    /// resource the record is held on, how it narrows it, and the source it applies through.
    #[test]
    fn a_contribution_carries_the_metadata_the_served_wire_carries() {
        // (case, the contribution as rendered, contribution, reason)
        let rows: [(&str, String, &str, &str); 5] = [
            (
                "a partial column grant on a table",
                format!(
                    r#"{{"IssuingSource":"{}","Resource":{{"TableWithColumns":
                        {{"CatalogId":"111122223333","DatabaseName":"sales","Name":"orders",
                          "ColumnNames":["id"]}}}}}}"#,
                    crate::state::EXPLICITLY_GRANTED
                ),
                ALLOW_PARTIALLY,
                "Explicitly Granted : Partial column grant on a table",
            ),
            (
                "a grant on the table itself",
                format!(
                    r#"{{"IssuingSource":"{}","Resource":{{"Table":
                        {{"CatalogId":"111122223333","DatabaseName":"sales","Name":"orders"}}}}}}"#,
                    crate::state::EXPLICITLY_GRANTED
                ),
                ALLOW,
                "Explicitly Granted : Full grant on a table",
            ),
            (
                "a grant on a data cells filter",
                format!(
                    r#"{{"IssuingSource":"{}","Resource":{{"DataCellsFilter":
                        {{"TableCatalogId":"111122223333","DatabaseName":"sales",
                          "TableName":"orders","Name":"east"}}}}}}"#,
                    crate::state::EXPLICITLY_GRANTED
                ),
                ALLOW_PARTIALLY,
                "Explicitly Granted : Partial cell grant on a table",
            ),
            (
                "a grant on a database",
                format!(
                    r#"{{"IssuingSource":"{}","Resource":{{"Database":
                        {{"CatalogId":"111122223333","Name":"sales"}}}}}}"#,
                    crate::state::EXPLICITLY_GRANTED
                ),
                ALLOW,
                "Explicitly Granted : Full grant on a database",
            ),
            (
                "the access a catalog's administrators hold",
                format!(
                    r#"{{"IssuingSource":"{}","Resource":{{"Catalog":
                        {{"Id":"111122223333"}}}}}}"#,
                    crate::state::DATA_LAKE_ADMINISTRATOR
                ),
                ALLOW,
                "Data Lake Administrator : Administrator access on a catalog",
            ),
        ];

        for (case, contribution, contributed, reason) in rows {
            let answered = served(&format!(r#"{{"ContributingGrants":[{contribution}]}}"#));
            let metadata = &answered[CONTRIBUTING_GRANTS][0][METADATA_MAP];
            assert_eq!(
                metadata[CONTRIBUTION].as_str(),
                Some(contributed),
                "case {case:?}: expected {contributed}, got {metadata}"
            );
            assert_eq!(
                metadata[ISSUING_REASON].as_str(),
                Some(reason),
                "case {case:?}: expected {reason:?}, got {metadata}"
            );
            assert_eq!(
                metadata[POLICY_TYPE].as_str(),
                Some(ALLOW_POLICY),
                "case {case:?}: expected the policy kind, got {metadata}"
            );
        }
    }

    /// RULE: the metadata's issuer is the Data Catalog the record is held in — the resource's
    /// own catalog, and the caller's own catalog for a resource naming none. The rows differ
    /// along which resource member carries the catalog.
    #[test]
    fn the_metadata_issuer_is_the_catalog_the_record_is_held_in() {
        let own = crate::state::resolve_catalog_id(None);
        let rows: [(&str, String, String); 3] = [
            (
                "a table's own catalog",
                r#"{"Resource":{"Table":{"CatalogId":"111122223333","Name":"orders"}}}"#
                    .to_string(),
                "111122223333".to_string(),
            ),
            (
                "a data cells filter's table catalog",
                r#"{"Resource":{"DataCellsFilter":{"TableCatalogId":"210987654321",
                    "Name":"east"}}}"#
                    .to_string(),
                "210987654321".to_string(),
            ),
            (
                "a resource naming no catalog",
                r#"{"Resource":{"Table":{"Name":"orders"}}}"#.to_string(),
                own.clone(),
            ),
        ];

        for (case, contribution, issuer) in rows {
            let answered = served(&format!(r#"{{"ContributingGrants":[{contribution}]}}"#));
            let metadata = &answered[CONTRIBUTING_GRANTS][0][METADATA_MAP];
            assert_eq!(
                metadata[ISSUER].as_str(),
                Some(issuer.as_str()),
                "case {case:?}: expected issuer {issuer:?}, got {metadata}"
            );
        }
    }

    /// RULE: every value the body already carried is written back byte for byte — the modelled
    /// members above all, whose rendering is the framework renderer's. The rows differ along
    /// the kind of value sitting beside the served members.
    #[test]
    fn every_value_the_body_already_carried_is_written_back_unchanged() {
        for (case, decision, kept) in [
            (
                "escaped text",
                r#"{"SelectActionDetails":{"AuthorizedColumns":["a \"quoted\" column"]}}"#,
                r#"a \"quoted\" column"#,
            ),
            (
                "a trailing zero a shorter rendering would drop",
                r#"{"SelectActionDetails":{"AuthorizedColumns":["id"]},"Score":1.2500}"#,
                "1.2500",
            ),
        ] {
            let rendered = body(decision);
            let rewritten = served_success_body(ANALYZE_ACCESS, rendered.as_bytes())
                .unwrap_or_else(|| panic!("case {case:?}: expected a rewritten body"));
            let text = String::from_utf8(rewritten).expect("the rewritten body is text");
            assert!(
                text.contains(kept),
                "case {case:?}: expected {kept:?} written back unchanged, got {text}"
            );
        }
    }

    /// Nothing to rewrite: another operation's body, a body carrying no decision, a decision
    /// carrying neither member, one whose members already carry the served members, and a body
    /// that is not JSON.
    #[test]
    fn a_body_this_rule_does_not_own_is_left_alone() {
        let decision = body(r#"{"SelectActionDetails":{"AuthorizedColumns":["id"]}}"#);
        for operation in ["GetDataCellsFilter", "ListPermissions"] {
            assert!(
                served_success_body(operation, decision.as_bytes()).is_none(),
                "case {operation:?}: the body must be left alone"
            );
        }

        for (case, rendered) in [
            ("no decision member", r#"{"Other":{}}"#),
            (
                "a decision carrying neither member",
                r#"{"AccessDecision":{"AuthorizedActions":["SELECT"]}}"#,
            ),
            (
                "details already carrying every flag",
                r#"{"AccessDecision":{"SelectActionDetails":{"AuthorizedColumns":["id"],
                    "IsColumnFiltering":true,"IsRowFiltering":false,"IsCellFiltering":false,
                    "IsPartialAccess":true}}}"#,
            ),
            (
                "contributions already carrying the map",
                r#"{"AccessDecision":{"ContributingGrants":[{"MetadataMap":{},
                    "Resource":{"Table":{"Name":"orders"}}}]}}"#,
            ),
            (
                "a contribution naming no resource",
                r#"{"AccessDecision":{"ContributingGrants":[{"IssuingSource":"X"}]}}"#,
            ),
            ("the decision is not an object", r#"{"AccessDecision":null}"#),
            ("not JSON", "<Error/>"),
        ] {
            assert!(
                served_success_body(ANALYZE_ACCESS, rendered.as_bytes()).is_none(),
                "case {case:?}: the body must be left alone"
            );
        }
    }

    /// A failure is never rewritten: its body is this service's own refusal, whose wording
    /// belongs to the error path.
    #[test]
    fn a_failure_body_is_left_alone() {
        let refusal = r#"{"Message":"no","AccessDecision":{"ContributingGrants":[]}}"#;
        let resp = RtResponse::new(
            ::aws_smithy_runtime_api::http::StatusCode::try_from(400u16).expect("a status"),
            ::aws_smithy_types::body::SdkBody::from(refusal),
        );
        let answered = with_served_success_body(ANALYZE_ACCESS, resp);
        assert_eq!(
            answered.body().bytes().expect("bytes"),
            refusal.as_bytes(),
            "a failure body must be byte-identical"
        );
    }
}
