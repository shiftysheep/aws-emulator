// SPDX-License-Identifier: CC0-1.0

//! The crate's census of the members a HANDLER judges — the module doc of
//! `src/ops/types/boundary_judged_shapes.rs` — held against the crate it describes.
//!
//! THE RULE: which members leave the dispatch boundary's constraint walk is a fact about
//! EVERY input shape of the service, so the census that records it holds only while it
//! names every `skip_validation` entry the crate carries and every member it names is
//! really off that walk. Neither half is visible to the compiler — a dropped entry changes
//! no signature, and the census is prose — so both are pinned here instead.
//!
//! WHAT IS READ FROM WHERE. Which members the crate takes off the walk is read out of the
//! crate's own source (every `skip_validation` under `src/`, at any depth), so a shape
//! added, renamed or re-rendered without its entry is caught rather than restated here. What
//! each
//! of those members' MODELLED constraint is comes from the model
//! (`smithy_query(query="shape", shape="Catalog,ResourceId,EntityId,EntityType,NextToken,\
//! ClientRequestToken,ChangeSetName,ChangeName,ChangeType,Identifier,SortBy,ResourceARN,\
//! AssessmentIdentifier,FrameworkId,Json")`) and is written out per row, with a value
//! outside it: a row whose value its member's own constraint admits anyway would pass
//! against a boundary that judges the member, which is exactly what must not happen.
//!
//! The walk itself is `aws_smithy_schema_server::validate` — the same call the dispatch
//! boundary makes before a handler runs — so what these rows ask is precisely what the
//! boundary would have answered.
//!
//! Five tests, spanning the class rather than one shape: every member the census names is
//! off the walk (all 19 shapes and every member, across each kind of constraint a value can
//! leave — a `@length` maximum, a `@range` minimum and a `@pattern`); a member the census
//! does NOT name is still refused by the walk, so being off it is a property of the named
//! members and not of a walk that judges nothing; the member the census names in order to
//! say it is NOT handler-judged is carried by no `skip_validation` and is still refused by
//! the walk, so the census's own disclaimer is checked rather than taken on trust; the
//! census names exactly the entries the crate carries, no more and no fewer; and every
//! shape carrying an entry — wherever it is declared, an operation's input shape or a
//! structure nested inside one — is named by that ONE census, while the module that
//! declares the hand-written shapes names no carrier it does not itself declare, so no
//! statement this crate makes about the division can describe a narrower set than the
//! crate carries.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::Violation;
use service_com_amazonaws_marketplacecatalog_awsmpseymour::ops::types::{
    CancelChangeSetInput, Change, DeleteResourcePolicyInput, DescribeAssessmentInput,
    DescribeChangeSetInput, DescribeEntityInput, EntityRequest, GetResourcePolicyInput,
    ListAssessmentsInput, ListChangeSetsInput, ListEntitiesInput, ListTagsForResourceInput,
    PutResourcePolicyInput, StartAssessmentInput, StartChangeSetInput, TagResourceInput,
    UntagResourceInput, CANCEL_CHANGE_SET_INPUT_SCHEMA, CHANGE_SCHEMA,
    DELETE_RESOURCE_POLICY_INPUT_SCHEMA, DESCRIBE_ASSESSMENT_INPUT_SCHEMA,
    DESCRIBE_CHANGE_SET_INPUT_SCHEMA, DESCRIBE_ENTITY_INPUT_SCHEMA, ENTITY_REQUEST_SCHEMA,
    GET_RESOURCE_POLICY_INPUT_SCHEMA, LIST_ASSESSMENTS_INPUT_SCHEMA, LIST_CHANGE_SETS_INPUT_SCHEMA,
    LIST_ENTITIES_INPUT_SCHEMA, LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    PUT_RESOURCE_POLICY_INPUT_SCHEMA, START_ASSESSMENT_INPUT_SCHEMA,
    START_CHANGE_SET_INPUT_SCHEMA, TAG_RESOURCE_INPUT_SCHEMA, UNTAG_RESOURCE_INPUT_SCHEMA,
};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::service::types_local::boundary_judged_shapes::{
    Entity, Sort, ENTITY_SCHEMA, SORT_SCHEMA,
};

/// The tree whose `skip_validation` entries ARE the census — the whole of `src/`, not only
/// the type modules, so an entry written anywhere in this crate is read.
const SOURCE_TREE: &str = "src";

/// The module whose doc states the census.
const CENSUS_MODULE: &str = "src/ops/types/boundary_judged_shapes.rs";

/// The crate's other statement about the division: the module that DECLARES the
/// hand-written shapes. It names those and defers the census itself to `CENSUS_MODULE`.
const DECLARING_MODULE: &str = "src/ops/types_local/mod.rs";

/// How `DECLARING_MODULE` spells the census module, both sitting under `src/ops/`.
const CENSUS_MODULE_REFERENCE: &str = "types/boundary_judged_shapes.rs";

/// The marker a module rendered from the model snapshot carries, which a refresh rewrites
/// — and which the hand-written module does not carry, so a refresh leaves it alone.
const GENERATED_MARKER: &str = "@generated by the emulator core scaffold op-stub generator.";

/// The attribute a `skip_validation` entry is written on.
const SMITHY_ATTRIBUTE: &str = "#[smithy_macros::smithy(";

/// The one `<Shape>$<Member>` the census names WITHOUT claiming it is off the boundary
/// walk: `Sort$SortOrder` is named to say the opposite, that it keeps its modelled enum.
const NAMED_AS_NOT_HANDLER_JUDGED: &[&str] = &["Sort$SortOrder"];

/// What a `<Shape>$<Member>` the census names looks like, so the backticked spans of its doc
/// that are patterns (`^[\w\-@]+$`) or change references (`$<ChangeName>.Entity.Identifier`)
/// are not read as entries.
const CENSUS_ENTRY: &str = r"^[A-Za-z][A-Za-z0-9]*\$[A-Za-z][A-Za-z0-9]*$";

// Every modelled constraint a row below leaves, written out from the MODEL rather than
// taken from the crate — deliberately, even where the crate exports the same string
// (`crate::state`): a test that asked the crate what the crate requires would compare the
// implementation with itself and pass whatever it said. Do not deduplicate these against
// `crate::state`.
//
/// `Catalog` `@length`'s maximum.
const CATALOG_MAX_LENGTH: usize = 64;
/// `ResourceId` `@pattern` — what `EntityId` targets on a single entity read, on the
/// assessment a start names, and what a change set id targets.
const RESOURCE_ID_PATTERN: &str = r"^[\w\-]+$";
/// `EntityId` `@pattern` — what the batch read's own `EntityRequest$EntityId` targets.
const ENTITY_ID_PATTERN: &str = r"^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$";
/// `EntityType` `@pattern`, which `Entity$Type` targets too.
const ENTITY_TYPE_PATTERN: &str = r"^[a-zA-Z]+$";
/// `NextToken` `@pattern`.
const NEXT_TOKEN_PATTERN: &str = r"^[\w+=.:@\-\/]+$";
/// `ClientRequestToken` `@pattern`, which `StartAssessmentRequest$ClientToken` targets too.
const CLIENT_REQUEST_TOKEN_PATTERN: &str = "^[!-~]+$";
/// `ChangeSetName` `@pattern`.
const CHANGE_SET_NAME_PATTERN: &str = r"^[\w\s+=.:@-]+$";
/// `ChangeName` `@pattern`, which admits a SINGLE letter where the service admits 72.
const CHANGE_NAME_PATTERN: &str = "^[a-zA-Z]$";
/// `ChangeType` `@pattern`.
const CHANGE_TYPE_PATTERN: &str = r"^[A-Z][\w]*$";
/// `Identifier` `@pattern`, which `Entity$Identifier` targets.
const IDENTIFIER_PATTERN: &str = r"^[\w\-@]+$";
/// `SortBy` `@pattern`, which `Sort$SortBy` targets.
const SORT_BY_PATTERN: &str = r"^[a-zA-Z]+$";
/// `ResourceARN` `@pattern`.
const RESOURCE_ARN_PATTERN: &str =
    r"^arn:[\w+=/,.@-]+:aws-marketplace:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$";
/// `AssessmentIdentifier` `@pattern`.
const ASSESSMENT_IDENTIFIER_PATTERN: &str = concat!(
    r"^(assessment-[a-zA-Z0-9]+|arn:[a-zA-Z0-9-]+:[a-zA-Z0-9-]+:[a-zA-Z0-9-]*:[0-9]*:",
    r"[a-zA-Z0-9-]+/Assessment/assessment-[a-zA-Z0-9]+)$"
);
/// `FrameworkId` `@pattern` — a member no census entry names.
const FRAMEWORK_ID_PATTERN: &str = r"^[\w\-@]+$";
/// `Json` `@pattern` — what `Change$Details` targets, and no census entry names.
const JSON_PATTERN: &str = r"^[\s]*\{[\s\S]*\}[\s]*$";

/// The smallest `@range` minimum a `MaxResults` of this service declares: every one of
/// them declares 1, so a page size of 0 is below all four.
const PAGE_SIZE_MIN: i32 = 1;

/// `SortOrder`'s modelled value set — the constraint the census says the boundary still
/// enforces on the one member it names to say a handler does NOT judge it
/// (`smithy_query(query="shape", shape="SortOrder")` reports `ASCENDING`, `DESCENDING`).
const SORT_ORDER_VALUES: &[&str] = &["ASCENDING", "DESCENDING"];

/// What a row's value leaves — the member's own modelled constraint, as the kind of
/// constraint it is, so a row states the thing the boundary walk would have judged.
#[derive(Debug, Clone, Copy)]
enum Modelled {
    /// The member's `@pattern`: the value does not match it.
    Pattern(&'static str),
    /// The maximum of the member's `@length`: the value is longer.
    MaxLength(usize),
    /// The minimum of the member's `@range`: the value is below it.
    MinValue(i32),
    /// The member's enumerated value set: the value is not one of them.
    ValueSet(&'static [&'static str]),
}

impl Modelled {
    /// Whether `value` really is outside this constraint, which is what makes a row
    /// meaningful: a value inside the constraint says nothing about who judges the member.
    fn admits(&self, value: &str) -> bool {
        match self {
            Modelled::Pattern(pattern) => regex::Regex::new(pattern)
                .unwrap_or_else(|error| panic!("the modelled pattern {pattern:?} compiles: {error}"))
                .is_match(value),
            Modelled::MaxLength(max) => value.chars().count() <= *max,
            Modelled::MinValue(min) => {
                value.parse::<i32>().expect("a range row carries a number") >= *min
            }
            Modelled::ValueSet(values) => values.contains(&value),
        }
    }
}

/// One row: a member, the value it carries, the modelled constraint that value leaves, and
/// what the boundary's own walk made of the whole shape.
struct Row {
    /// The Smithy shape declaring the member, as `skip_validation` names it.
    shape: &'static str,
    /// The Smithy member name, as `skip_validation` names it.
    member: &'static str,
    /// The value the shape was built with.
    value: String,
    /// The modelled constraint `value` is outside.
    modelled: Modelled,
    /// Every violation the walk found over the built shape.
    violations: Vec<Violation>,
}

impl Row {
    /// The census entry this row is, spelled the way the census and `skip_validation`
    /// spell it.
    fn entry(&self) -> String {
        format!("{}${}", self.shape, self.member)
    }

    /// The validation path the walk addresses this member by: a member names itself in
    /// lowerCamel, which for every member here is its own name with the first character
    /// lowercased.
    fn path(&self) -> String {
        let mut characters = self.member.chars();
        match characters.next() {
            Some(first) => first.to_lowercase().chain(characters).collect(),
            None => String::new(),
        }
    }

    /// The violations the walk reported against THIS member.
    fn own_violations(&self) -> Vec<&Violation> {
        let path = self.path();
        self.violations
            .iter()
            .filter(|violation| violation.path == path)
            .collect()
    }
}

/// Build one row, running the boundary's own constraint walk over `value`.
fn row(
    shape: &'static str,
    member: &'static str,
    carried: &str,
    modelled: Modelled,
    violations: Vec<Violation>,
) -> Row {
    Row {
        shape,
        member,
        value: carried.to_string(),
        modelled,
        violations,
    }
}

/// Run the boundary's constraint walk over a built input, exactly as the dispatch boundary
/// runs it before a handler.
fn walk(
    value: &dyn aws_smithy_schema::serde::SerializableStruct,
    schema: &Schema,
) -> Vec<Violation> {
    aws_smithy_schema_server::validate(value, schema)
}

/// The whole census as rows: one per member the crate takes off the boundary walk, each
/// carrying a value outside that member's modelled constraint.
fn census_rows() -> Vec<Row> {
    // A catalog name one character past `Catalog`'s modelled `@length` maximum. The
    // length, not the pattern, is what a catalog row leaves: `Catalog`'s `@pattern` is
    // written with lookarounds, which the walk's regex engine does not compile, so a
    // pattern row would prove nothing about who judges the member.
    let long_catalog = "c".repeat(CATALOG_MAX_LENGTH + 1);
    // An entity id carrying the `.` that the service's published form admits and the
    // wider `ResourceId` the member targets does not.
    let dotted_entity_id = "ent.0000111122";
    // A token, a name and a page token outside the characters their members admit.
    let spaced_token = "token with a space";
    let slashed_change_set_name = "change/set/name";
    let spaced_page_token = "page token with spaces";
    let malformed_arn = "not-an-arn";

    let mut rows = vec![
        // The catalog of every operation that takes one.
        row(
            "CancelChangeSetRequest",
            "Catalog",
            &long_catalog,
            Modelled::MaxLength(CATALOG_MAX_LENGTH),
            walk(
                &CancelChangeSetInput {
                    catalog: long_catalog.clone(),
                    ..Default::default()
                },
                CANCEL_CHANGE_SET_INPUT_SCHEMA,
            ),
        ),
        row(
            "DescribeChangeSetRequest",
            "Catalog",
            &long_catalog,
            Modelled::MaxLength(CATALOG_MAX_LENGTH),
            walk(
                &DescribeChangeSetInput {
                    catalog: long_catalog.clone(),
                    ..Default::default()
                },
                DESCRIBE_CHANGE_SET_INPUT_SCHEMA,
            ),
        ),
        row(
            "DescribeEntityRequest",
            "Catalog",
            &long_catalog,
            Modelled::MaxLength(CATALOG_MAX_LENGTH),
            walk(
                &DescribeEntityInput {
                    catalog: long_catalog.clone(),
                    ..Default::default()
                },
                DESCRIBE_ENTITY_INPUT_SCHEMA,
            ),
        ),
        row(
            "EntityRequest",
            "Catalog",
            &long_catalog,
            Modelled::MaxLength(CATALOG_MAX_LENGTH),
            walk(
                &EntityRequest {
                    catalog: long_catalog.clone(),
                    ..Default::default()
                },
                ENTITY_REQUEST_SCHEMA,
            ),
        ),
        row(
            "StartChangeSetRequest",
            "Catalog",
            &long_catalog,
            Modelled::MaxLength(CATALOG_MAX_LENGTH),
            walk(
                &StartChangeSetInput {
                    catalog: long_catalog.clone(),
                    ..Default::default()
                },
                START_CHANGE_SET_INPUT_SCHEMA,
            ),
        ),
        row(
            "StartAssessmentRequest",
            "Catalog",
            &long_catalog,
            Modelled::MaxLength(CATALOG_MAX_LENGTH),
            walk(
                &StartAssessmentInput {
                    catalog: long_catalog.clone(),
                    ..Default::default()
                },
                START_ASSESSMENT_INPUT_SCHEMA,
            ),
        ),
        row(
            "ListChangeSetsRequest",
            "Catalog",
            &long_catalog,
            Modelled::MaxLength(CATALOG_MAX_LENGTH),
            walk(
                &ListChangeSetsInput {
                    catalog: long_catalog.clone(),
                    ..Default::default()
                },
                LIST_CHANGE_SETS_INPUT_SCHEMA,
            ),
        ),
        row(
            "ListEntitiesRequest",
            "Catalog",
            &long_catalog,
            Modelled::MaxLength(CATALOG_MAX_LENGTH),
            walk(
                &ListEntitiesInput {
                    catalog: long_catalog.clone(),
                    ..Default::default()
                },
                LIST_ENTITIES_INPUT_SCHEMA,
            ),
        ),
        row(
            "ListAssessmentsRequest",
            "Catalog",
            &long_catalog,
            Modelled::MaxLength(CATALOG_MAX_LENGTH),
            walk(
                &ListAssessmentsInput {
                    catalog: long_catalog.clone(),
                    ..Default::default()
                },
                LIST_ASSESSMENTS_INPUT_SCHEMA,
            ),
        ),
        row(
            "DescribeAssessmentRequest",
            "Catalog",
            &long_catalog,
            Modelled::MaxLength(CATALOG_MAX_LENGTH),
            walk(
                &DescribeAssessmentInput {
                    catalog: long_catalog.clone(),
                    ..Default::default()
                },
                DESCRIBE_ASSESSMENT_INPUT_SCHEMA,
            ),
        ),
        // The page size of every paginated operation: zero is below every one of their
        // declared ranges.
        row(
            "ListChangeSetsRequest",
            "MaxResults",
            "0",
            Modelled::MinValue(PAGE_SIZE_MIN),
            walk(
                &ListChangeSetsInput {
                    max_results: Some(0),
                    ..Default::default()
                },
                LIST_CHANGE_SETS_INPUT_SCHEMA,
            ),
        ),
        row(
            "ListEntitiesRequest",
            "MaxResults",
            "0",
            Modelled::MinValue(PAGE_SIZE_MIN),
            walk(
                &ListEntitiesInput {
                    max_results: Some(0),
                    ..Default::default()
                },
                LIST_ENTITIES_INPUT_SCHEMA,
            ),
        ),
        row(
            "ListAssessmentsRequest",
            "MaxResults",
            "0",
            Modelled::MinValue(PAGE_SIZE_MIN),
            walk(
                &ListAssessmentsInput {
                    max_results: 0,
                    ..Default::default()
                },
                LIST_ASSESSMENTS_INPUT_SCHEMA,
            ),
        ),
        row(
            "DescribeAssessmentRequest",
            "MaxResults",
            "0",
            Modelled::MinValue(PAGE_SIZE_MIN),
            walk(
                &DescribeAssessmentInput {
                    max_results: 0,
                    ..Default::default()
                },
                DESCRIBE_ASSESSMENT_INPUT_SCHEMA,
            ),
        ),
        // The page token of every paginated operation.
        row(
            "ListChangeSetsRequest",
            "NextToken",
            spaced_page_token,
            Modelled::Pattern(NEXT_TOKEN_PATTERN),
            walk(
                &ListChangeSetsInput {
                    next_token: Some(spaced_page_token.to_string()),
                    ..Default::default()
                },
                LIST_CHANGE_SETS_INPUT_SCHEMA,
            ),
        ),
        row(
            "ListEntitiesRequest",
            "NextToken",
            spaced_page_token,
            Modelled::Pattern(NEXT_TOKEN_PATTERN),
            walk(
                &ListEntitiesInput {
                    next_token: Some(spaced_page_token.to_string()),
                    ..Default::default()
                },
                LIST_ENTITIES_INPUT_SCHEMA,
            ),
        ),
        row(
            "ListAssessmentsRequest",
            "NextToken",
            spaced_page_token,
            Modelled::Pattern(NEXT_TOKEN_PATTERN),
            walk(
                &ListAssessmentsInput {
                    next_token: Some(spaced_page_token.to_string()),
                    ..Default::default()
                },
                LIST_ASSESSMENTS_INPUT_SCHEMA,
            ),
        ),
        row(
            "DescribeAssessmentRequest",
            "NextToken",
            spaced_page_token,
            Modelled::Pattern(NEXT_TOKEN_PATTERN),
            walk(
                &DescribeAssessmentInput {
                    next_token: Some(spaced_page_token.to_string()),
                    ..Default::default()
                },
                DESCRIBE_ASSESSMENT_INPUT_SCHEMA,
            ),
        ),
        // The resource ARN of every operation addressed by one.
        row(
            "GetResourcePolicyRequest",
            "ResourceArn",
            malformed_arn,
            Modelled::Pattern(RESOURCE_ARN_PATTERN),
            walk(
                &GetResourcePolicyInput {
                    resource_arn: malformed_arn.to_string(),
                },
                GET_RESOURCE_POLICY_INPUT_SCHEMA,
            ),
        ),
        row(
            "PutResourcePolicyRequest",
            "ResourceArn",
            malformed_arn,
            Modelled::Pattern(RESOURCE_ARN_PATTERN),
            walk(
                &PutResourcePolicyInput {
                    resource_arn: malformed_arn.to_string(),
                    ..Default::default()
                },
                PUT_RESOURCE_POLICY_INPUT_SCHEMA,
            ),
        ),
        row(
            "DeleteResourcePolicyRequest",
            "ResourceArn",
            malformed_arn,
            Modelled::Pattern(RESOURCE_ARN_PATTERN),
            walk(
                &DeleteResourcePolicyInput {
                    resource_arn: malformed_arn.to_string(),
                },
                DELETE_RESOURCE_POLICY_INPUT_SCHEMA,
            ),
        ),
        row(
            "TagResourceRequest",
            "ResourceArn",
            malformed_arn,
            Modelled::Pattern(RESOURCE_ARN_PATTERN),
            walk(
                &TagResourceInput {
                    resource_arn: malformed_arn.to_string(),
                    ..Default::default()
                },
                TAG_RESOURCE_INPUT_SCHEMA,
            ),
        ),
        row(
            "UntagResourceRequest",
            "ResourceArn",
            malformed_arn,
            Modelled::Pattern(RESOURCE_ARN_PATTERN),
            walk(
                &UntagResourceInput {
                    resource_arn: malformed_arn.to_string(),
                    ..Default::default()
                },
                UNTAG_RESOURCE_INPUT_SCHEMA,
            ),
        ),
        row(
            "ListTagsForResourceRequest",
            "ResourceArn",
            malformed_arn,
            Modelled::Pattern(RESOURCE_ARN_PATTERN),
            walk(
                &ListTagsForResourceInput {
                    resource_arn: malformed_arn.to_string(),
                },
                LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
            ),
        ),
        // The entity a read, a batch entry and an assessment name.
        row(
            "DescribeEntityRequest",
            "EntityId",
            dotted_entity_id,
            Modelled::Pattern(RESOURCE_ID_PATTERN),
            walk(
                &DescribeEntityInput {
                    entity_id: dotted_entity_id.to_string(),
                    ..Default::default()
                },
                DESCRIBE_ENTITY_INPUT_SCHEMA,
            ),
        ),
        row(
            "StartAssessmentRequest",
            "EntityId",
            dotted_entity_id,
            Modelled::Pattern(RESOURCE_ID_PATTERN),
            walk(
                &StartAssessmentInput {
                    entity_id: dotted_entity_id.to_string(),
                    ..Default::default()
                },
                START_ASSESSMENT_INPUT_SCHEMA,
            ),
        ),
        row(
            "EntityRequest",
            "EntityId",
            "entity id",
            Modelled::Pattern(ENTITY_ID_PATTERN),
            walk(
                &EntityRequest {
                    entity_id: "entity id".to_string(),
                    ..Default::default()
                },
                ENTITY_REQUEST_SCHEMA,
            ),
        ),
        // The remaining sets and syntaxes this service states in words.
        row(
            "ListEntitiesRequest",
            "EntityType",
            "Ami-Product",
            Modelled::Pattern(ENTITY_TYPE_PATTERN),
            walk(
                &ListEntitiesInput {
                    entity_type: "Ami-Product".to_string(),
                    ..Default::default()
                },
                LIST_ENTITIES_INPUT_SCHEMA,
            ),
        ),
        row(
            "DescribeAssessmentRequest",
            "AssessmentIdentifier",
            "assessment-00_11",
            Modelled::Pattern(ASSESSMENT_IDENTIFIER_PATTERN),
            walk(
                &DescribeAssessmentInput {
                    assessment_identifier: "assessment-00_11".to_string(),
                    ..Default::default()
                },
                DESCRIBE_ASSESSMENT_INPUT_SCHEMA,
            ),
        ),
        row(
            "StartChangeSetRequest",
            "ChangeSetName",
            slashed_change_set_name,
            Modelled::Pattern(CHANGE_SET_NAME_PATTERN),
            walk(
                &StartChangeSetInput {
                    change_set_name: Some(slashed_change_set_name.to_string()),
                    ..Default::default()
                },
                START_CHANGE_SET_INPUT_SCHEMA,
            ),
        ),
        row(
            "StartChangeSetRequest",
            "ClientRequestToken",
            spaced_token,
            Modelled::Pattern(CLIENT_REQUEST_TOKEN_PATTERN),
            walk(
                &StartChangeSetInput {
                    client_request_token: Some(spaced_token.to_string()),
                    ..Default::default()
                },
                START_CHANGE_SET_INPUT_SCHEMA,
            ),
        ),
        row(
            "StartAssessmentRequest",
            "ClientToken",
            spaced_token,
            Modelled::Pattern(CLIENT_REQUEST_TOKEN_PATTERN),
            walk(
                &StartAssessmentInput {
                    client_token: Some(spaced_token.to_string()),
                    ..Default::default()
                },
                START_ASSESSMENT_INPUT_SCHEMA,
            ),
        ),
        row(
            "Change",
            "ChangeType",
            "create product",
            Modelled::Pattern(CHANGE_TYPE_PATTERN),
            walk(
                &Change {
                    change_type: "create product".to_string(),
                    ..Default::default()
                },
                CHANGE_SCHEMA,
            ),
        ),
        row(
            "Change",
            "ChangeName",
            "created",
            Modelled::Pattern(CHANGE_NAME_PATTERN),
            walk(
                &Change {
                    change_name: Some("created".to_string()),
                    ..Default::default()
                },
                CHANGE_SCHEMA,
            ),
        ),
        // The two shapes the census module declares itself.
        row(
            "Entity",
            "Type",
            "AmiProduct@1.0",
            Modelled::Pattern(ENTITY_TYPE_PATTERN),
            walk(
                &Entity {
                    r#type: "AmiProduct@1.0".to_string(),
                    ..Default::default()
                },
                ENTITY_SCHEMA,
            ),
        ),
        row(
            "Entity",
            "Identifier",
            "$created.Entity.Identifier",
            Modelled::Pattern(IDENTIFIER_PATTERN),
            walk(
                &Entity {
                    identifier: Some("$created.Entity.Identifier".to_string()),
                    ..Default::default()
                },
                ENTITY_SCHEMA,
            ),
        ),
        row(
            "Sort",
            "SortBy",
            "Not1Real",
            Modelled::Pattern(SORT_BY_PATTERN),
            walk(
                &Sort {
                    sort_by: Some("Not1Real".to_string()),
                    ..Default::default()
                },
                SORT_SCHEMA,
            ),
        ),
    ];
    rows.sort_by_key(Row::entry);
    rows
}

/// The member the census names in order to say a handler does NOT judge it, driven through
/// every member of its modelled value set and through each way a value leaves one: a word
/// the set does not hold, a member of the set in another case (the set is case-sensitive),
/// and no text at all.
fn the_member_the_census_disclaims() -> Vec<Row> {
    let mut values: Vec<&str> = SORT_ORDER_VALUES.to_vec();
    values.extend(["SIDEWAYS", "ascending", ""]);
    values
        .into_iter()
        .map(|value| {
            row(
                "Sort",
                "SortOrder",
                value,
                Modelled::ValueSet(SORT_ORDER_VALUES),
                walk(
                    &Sort {
                        sort_order: Some(value.to_string()),
                        ..Default::default()
                    },
                    SORT_SCHEMA,
                ),
            )
        })
        .collect()
}

/// Members of these SAME shapes that the census does not name, each carrying a value
/// outside its modelled constraint: the control for every row above.
fn members_the_census_does_not_name() -> Vec<Row> {
    let spaced_id = "change set id";
    vec![
        row(
            "CancelChangeSetRequest",
            "ChangeSetId",
            spaced_id,
            Modelled::Pattern(RESOURCE_ID_PATTERN),
            walk(
                &CancelChangeSetInput {
                    change_set_id: spaced_id.to_string(),
                    ..Default::default()
                },
                CANCEL_CHANGE_SET_INPUT_SCHEMA,
            ),
        ),
        row(
            "DescribeChangeSetRequest",
            "ChangeSetId",
            spaced_id,
            Modelled::Pattern(RESOURCE_ID_PATTERN),
            walk(
                &DescribeChangeSetInput {
                    change_set_id: spaced_id.to_string(),
                    ..Default::default()
                },
                DESCRIBE_CHANGE_SET_INPUT_SCHEMA,
            ),
        ),
        row(
            "StartAssessmentRequest",
            "FrameworkId",
            "framework id",
            Modelled::Pattern(FRAMEWORK_ID_PATTERN),
            walk(
                &StartAssessmentInput {
                    framework_id: "framework id".to_string(),
                    ..Default::default()
                },
                START_ASSESSMENT_INPUT_SCHEMA,
            ),
        ),
        row(
            "ListAssessmentsRequest",
            "FrameworkId",
            "framework id",
            Modelled::Pattern(FRAMEWORK_ID_PATTERN),
            walk(
                &ListAssessmentsInput {
                    framework_id: Some("framework id".to_string()),
                    ..Default::default()
                },
                LIST_ASSESSMENTS_INPUT_SCHEMA,
            ),
        ),
        row(
            "Change",
            "Details",
            "not a json object",
            Modelled::Pattern(JSON_PATTERN),
            walk(
                &Change {
                    details: Some("not a json object".to_string()),
                    ..Default::default()
                },
                CHANGE_SCHEMA,
            ),
        ),
    ]
}

/// A path inside this crate.
fn crate_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

/// One `skip_validation` entry as the source carries it.
struct Carried {
    /// The Smithy shape the entry is declared on.
    shape: String,
    /// The Smithy member the entry names.
    member: String,
    /// The crate-relative file the declaration lives in — which decides whether a model
    /// refresh rewrites it.
    file: String,
}

/// The `<Shape>$<Member>` entry of every `skip_validation` this crate carries.
fn skip_validation_entries() -> BTreeSet<String> {
    carried_entries()
        .iter()
        .map(|carried| format!("{}${}", carried.shape, carried.member))
        .collect()
}

/// Where each shape carrying an entry is DECLARED: its short name against the
/// crate-relative file whose `smithy` attribute carries the entry. Every shape is declared
/// exactly once across this crate's type modules, so two files for one shape is a failure
/// rather than a row.
fn declaring_files() -> BTreeMap<String, String> {
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    for carried in carried_entries() {
        let shape = carried.shape.clone();
        let known = files.entry(shape.clone()).or_insert_with(|| carried.file.clone());
        assert_eq!(
            *known, carried.file,
            "case {shape:?}: a shape is declared exactly once, so its entries cannot be \
             carried by two files"
        );
    }
    files
}

/// Every `skip_validation` entry this crate carries, read from the source itself — over the
/// whole of `src/`, so an entry written outside the type modules is read too rather than
/// quietly leaving the census short. The tree is read once for the whole target.
fn carried_entries() -> &'static [Carried] {
    static ENTRIES: OnceLock<Vec<Carried>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let mut entries = Vec::new();
        let files = source_files();
        assert!(
            files.len() > 1,
            "the source of this crate must be where {CENSUS_MODULE} says it is, found {} \
             file(s) under {}",
            files.len(),
            crate_path(SOURCE_TREE).display()
        );
        for path in files {
            let source = fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("{} is readable: {error}", path.display()));
            collect_entries(&source, &path, &mut entries);
        }
        entries
    })
}

/// Every `.rs` file under this crate's `src/`, at any depth.
fn source_files() -> Vec<PathBuf> {
    let mut pending = vec![crate_path(SOURCE_TREE)];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        let listing = fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("{} is readable: {error}", directory.display()));
        for item in listing {
            let path = item
                .unwrap_or_else(|error| panic!("{} lists its files: {error}", directory.display()))
                .path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// The path of a source file as this crate's docs spell it, relative to the crate root.
fn relative_path(path: &Path) -> String {
    path.strip_prefix(Path::new(env!("CARGO_MANIFEST_DIR")))
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Collect one source file's `skip_validation` entries, taken off the `smithy` attributes
/// themselves so that prose quoting one does not count as declaring it.
fn collect_entries(source: &str, path: &Path, into: &mut Vec<Carried>) {
    for (start, _) in source.match_indices(SMITHY_ATTRIBUTE) {
        let tail = &source[start..];
        let attribute = match tail.find(")]") {
            Some(end) => &tail[..end],
            None => tail,
        };
        let Some((_, listed)) = attribute.split_once("skip_validation = [") else {
            continue;
        };
        // An attribute that skips validation without naming a shape (a `union_for`, say)
        // would be an entry this reader cannot attribute to a shape, so it is a failure
        // here rather than an entry silently left out of the census.
        let shape = quoted_after(attribute, "shape = \"")
            .and_then(|shape| shape.rsplit('#').next())
            .unwrap_or_else(|| {
                panic!(
                    "{}: an attribute carrying skip_validation must name the shape it is \
                     declared on, got {attribute:?}",
                    path.display()
                )
            });
        let Some((listed, _)) = listed.split_once(']') else {
            continue;
        };
        for member in listed.split(',') {
            let member = member.trim().trim_matches('"');
            if !member.is_empty() {
                into.push(Carried {
                    shape: shape.to_string(),
                    member: member.to_string(),
                    file: relative_path(path),
                });
            }
        }
    }
}

/// The text between `key` and the next `"`, i.e. the quoted value `key` introduces.
fn quoted_after<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.split_once(key)?.1.split('"').next()
}

/// The module doc of the census module: the lines it states the census in.
fn census_doc() -> String {
    module_doc(CENSUS_MODULE)
}

/// The module doc of one file of this crate: the lines a module states its claims in.
fn module_doc(relative: &str) -> String {
    let path = crate_path(relative);
    let source = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is readable: {error}", path.display()));
    source
        .lines()
        .filter(|line| line.trim_start().starts_with("//!"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// RULE, first half: every member the census names is OFF the boundary's constraint walk,
/// so the handler is what judges it and the refusal is the modelled `ValidationException`
/// with its 422 rather than the pre-dispatch 400.
///
/// Each row carries a value outside the member's own modelled constraint — asserted first,
/// so a row cannot pass by being inside what it claims to leave — and the walk, run exactly
/// as the boundary runs it, must still find no fault for that member.
#[test]
fn every_member_the_census_names_is_off_the_boundary_walk() {
    for row in census_rows() {
        let entry = row.entry();
        assert!(
            !row.modelled.admits(&row.value),
            "case {entry:?}: the row's value {:?} must be OUTSIDE the modelled constraint \
             {:?} for the row to say anything",
            row.value,
            row.modelled
        );
        let own = row.own_violations();
        assert!(
            own.is_empty(),
            "case {entry:?}: a member the census names must reach its handler, so the \
             boundary walk must fault nothing at {:?} for value {:?}, got {own:?}",
            row.path(),
            row.value
        );
    }
}

/// RULE, second half: a member of those same shapes that the census does NOT name is still
/// refused by the walk — so being off it is a fact about the named members, not about a
/// walk that judges nothing.
#[test]
fn a_member_the_census_does_not_name_is_refused_by_the_boundary_walk() {
    let named = skip_validation_entries();
    for row in members_the_census_does_not_name() {
        let entry = row.entry();
        assert!(
            !named.contains(&entry),
            "case {entry:?}: this control row must be a member the crate does NOT take off \
             the walk"
        );
        assert!(
            !row.modelled.admits(&row.value),
            "case {entry:?}: the row's value {:?} must be OUTSIDE the modelled constraint \
             {:?} for the row to say anything",
            row.value,
            row.modelled
        );
        let own = row.own_violations();
        assert!(
            !own.is_empty(),
            "case {entry:?}: a member carrying its modelled constraints onto the walk must \
             be faulted there for value {:?}, got {:?}",
            row.value,
            row.violations
        );
    }
}

/// RULE, the census's own disclaimer: a member the census names WITHOUT claiming it is
/// handler-judged — named to say the opposite, that the boundary enforces its modelled
/// constraint — must really be none of them: no `skip_validation` of this crate carries it,
/// a value its modelled set does not admit is faulted by the walk before any handler runs,
/// and every value the set does admit passes. Without this, the one half of the census that
/// disclaims a member is the half nothing checks, and a member named on both sides at once
/// reads the census one entry longer than the crate carries.
#[test]
fn a_member_the_census_names_as_not_handler_judged_is_judged_by_the_boundary_walk() {
    let carried = skip_validation_entries();
    let named = entries_named_in(&census_doc());
    for entry in NAMED_AS_NOT_HANDLER_JUDGED {
        assert!(
            named.contains(*entry),
            "case {entry:?}: {CENSUS_MODULE} must still name it, to say it is NOT a member a \
             handler judges; it names {named:?}"
        );
        assert!(
            !carried.contains(*entry),
            "case {entry:?}: the census says the boundary judges this member, so no \
             skip_validation under {SOURCE_TREE} may carry it; the crate carries {carried:?}"
        );
    }

    for row in the_member_the_census_disclaims() {
        let entry = row.entry();
        let own = row.own_violations();
        if row.modelled.admits(&row.value) {
            assert!(
                own.is_empty(),
                "case {entry:?}: the modelled set {:?} admits {:?}, so the boundary walk must \
                 fault nothing at {:?}, got {own:?}",
                row.modelled,
                row.value,
                row.path()
            );
        } else {
            assert!(
                !own.is_empty(),
                "case {entry:?}: the census says the boundary enforces this member, so the \
                 walk must fault {:?} for {:?}, which the modelled set {:?} does not admit; \
                 it faulted {:?}",
                row.path(),
                row.value,
                row.modelled,
                row.violations
            );
        }
    }
}

/// RULE, the census itself: the module doc names exactly the `skip_validation` entries the
/// crate carries — every one of them, and the counts it states — so a reader who trusts it
/// learns the whole division, and an entry a model refresh drops out of a generated type
/// module fails this suite instead of silently moving its member back onto the walk.
#[test]
fn the_census_names_exactly_the_entries_the_crate_carries() {
    let carried = skip_validation_entries();
    let tested: BTreeSet<String> = census_rows().iter().map(Row::entry).collect();
    let untested: Vec<&String> = carried.difference(&tested).collect();
    let invented: Vec<&String> = tested.difference(&carried).collect();
    assert!(
        untested.is_empty() && invented.is_empty(),
        "the table above must cover every skip_validation entry of {SOURCE_TREE}: \
         untested {untested:?}, not carried by the crate {invented:?}"
    );

    let doc = census_doc();
    let stated = entries_named_in(&doc);
    let expected: BTreeSet<String> = carried
        .iter()
        .cloned()
        .chain(
            NAMED_AS_NOT_HANDLER_JUDGED
                .iter()
                .map(|entry| (*entry).to_string()),
        )
        .collect();
    let unnamed: Vec<&String> = expected.difference(&stated).collect();
    let stale: Vec<&String> = stated.difference(&expected).collect();
    assert!(
        unnamed.is_empty() && stale.is_empty(),
        "{CENSUS_MODULE} must name exactly the entries the crate carries (plus \
         {NAMED_AS_NOT_HANDLER_JUDGED:?}, named there to say it is NOT one): missing \
         {unnamed:?}, named but not carried {stale:?}"
    );

    let shapes: BTreeSet<&str> = carried
        .iter()
        .filter_map(|entry| entry.split('$').next())
        .collect();
    let counted = format!("{} shapes, {} members", shapes.len(), carried.len());
    assert!(
        doc.contains(&counted),
        "{CENSUS_MODULE} must state the size of its own census ({counted}), which states \
         instead:\n{doc}"
    );
}

/// Every `<Shape>$<Member>` the census doc names, read out of its backticked spans.
fn entries_named_in(doc: &str) -> BTreeSet<String> {
    let entry = regex::Regex::new(CENSUS_ENTRY).expect("the entry pattern compiles");
    backticked_spans(doc)
        .into_iter()
        .filter(|span| entry.is_match(span))
        .collect()
}

/// Every backticked span of a doc, which is how these modules name a shape, a member or a
/// file.
fn backticked_spans(doc: &str) -> BTreeSet<String> {
    doc.split('`')
        // A backticked span is every other piece of a text split on the backtick.
        .skip(1)
        .step_by(2)
        .map(ToString::to_string)
        .collect()
}

/// RULE, over every statement this crate makes about the division: which of its shapes take
/// members off the boundary walk is a fact about the WHOLE crate, so the one census names
/// every shape carrying an entry — whether that shape is an operation's input shape or a
/// structure nested inside one — and no other module states a census of its own, naming
/// only the carriers it declares itself and pointing at the census for the rest.
///
/// The rows are every shape with an entry, each against the file declaring it and whether
/// that file is rendered from the model snapshot: only the hand-written module is left
/// alone by a refresh, which is why the census must name the carriers of the rendered ones
/// too — they have no compiler tripwire and this suite is the only one they have.
#[test]
fn every_shape_carrying_an_entry_is_named_by_the_one_census() {
    let declarations = declaring_files();
    assert!(
        declarations.len() > 1,
        "every shape carrying a skip_validation entry is a row here, and {SOURCE_TREE} \
         carries more than one: found {declarations:?}"
    );

    let census = census_doc();
    let named: BTreeSet<String> = entries_named_in(&census)
        .iter()
        .filter_map(|entry| entry.split('$').next().map(ToString::to_string))
        .collect();

    for (shape, file) in &declarations {
        assert!(
            named.contains(shape),
            "case {shape:?}: {CENSUS_MODULE} must name the shape whose entries {file} \
             carries; it names {named:?}"
        );

        let source = fs::read_to_string(crate_path(file))
            .unwrap_or_else(|error| panic!("{file} is readable: {error}"));
        let rendered = source.contains(GENERATED_MARKER);
        if file == CENSUS_MODULE {
            assert!(
                !rendered,
                "case {shape:?}: {CENSUS_MODULE} is hand-written, so it must not carry \
                 {GENERATED_MARKER:?} — a refresh would render it afresh and drop the \
                 entries it declares; it carries the marker"
            );
        } else {
            assert!(
                rendered,
                "case {shape:?}: {file} is rendered from the model snapshot, so it must \
                 carry {GENERATED_MARKER:?} — the premise of the hazard {CENSUS_MODULE} \
                 states about every carrier declared outside it; it carries no marker"
            );
        }
    }

    // The crate's other statement about the division: a second, narrower census is exactly
    // the drift pinned here, so that module may name only what it declares.
    let declaring = module_doc(DECLARING_MODULE);
    let spans = backticked_spans(&declaring);
    let named_there: BTreeSet<&String> = declarations
        .keys()
        .filter(|shape| spans.contains(*shape))
        .collect();
    let declared_there: BTreeSet<&String> = declarations
        .iter()
        .filter(|(_, file)| file.as_str() == CENSUS_MODULE)
        .map(|(shape, _)| shape)
        .collect();
    assert!(
        named_there == declared_there,
        "case {DECLARING_MODULE:?}: of the shapes this crate takes members off the walk \
         for, it may name only the ones declared through it ({declared_there:?}), leaving \
         the census to {CENSUS_MODULE}; it names {named_there:?}"
    );
    assert!(
        declaring.contains(CENSUS_MODULE_REFERENCE),
        "case {DECLARING_MODULE:?}: it must send a reader to {CENSUS_MODULE} for the census \
         it does not state; its doc is:\n{declaring}"
    );
}
