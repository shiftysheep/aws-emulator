// SPDX-License-Identifier: CC0-1.0

//! How the business-metadata catalog refuses a request that breaks one of its members'
//! modelled input constraints.
//!
//! # The rule
//!
//! Every operation of this service's business-metadata catalog — its assets and their
//! attachments and iterable forms, its asset types, its metadata form types, its business
//! glossaries and their terms — refuses a value outside one of its members' modelled
//! constraints with HTTP 400 and the operation's own modelled `InvalidInputException`, whose
//! `Message` carries AWS's validation-error envelope over the clauses that fired: each clause
//! names the MEMBER PATH and the REQUIREMENT and quotes NOTHING of the rejected value. None of
//! these operations models the cross-service constraint validator's `ValidationException` at
//! all (`smithy_query(query="operation", operation="CreateGlossary,PutAsset,PutAttachment,
//! ListGlossaries")`), so a client's `except InvalidInputException` is what has to fire.
//!
//! Two members of this surface state their requirement in that surface's own words instead:
//! the `Identifier` the glossary WRITE and DELETE address a glossary by, which is refused with
//! the fixed sentence `identifier is required` — while every other member of those same
//! operations keeps the validation envelope.
//!
//! The rows below differ along what the rule generalises over: the operation, the member, the
//! class of constraint that fired (a length ceiling, a length floor, a numeric range, a
//! required member, an expression), and whether the value is a string, a number, a map or
//! absent.

use serde_json::{json, Value};

use crate::wire::{call, constraint_message, emulator, error_code, error_message, ok};

/// The envelope AWS states one refused constraint in, with the value WITHHELD: the clause
/// count, then the member path and the requirement.
fn one_clause(member_path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member_path}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// The requirement a value past a `@length` MAXIMUM breaks.
fn at_most(characters: usize) -> String {
    format!("Member must have length less than or equal to {characters}")
}

/// The requirement a value below a `@length` MINIMUM breaks.
fn at_least(characters: usize) -> String {
    format!("Member must have length greater than or equal to {characters}")
}

/// The requirement a value above a `@range` MAXIMUM breaks.
fn no_more_than(bound: usize) -> String {
    format!("Member must have value less than or equal to {bound}")
}

/// The requirement a value below a `@range` MINIMUM breaks.
fn no_less_than(bound: usize) -> String {
    format!("Member must have value greater than or equal to {bound}")
}

/// The requirement a member the request supplied no value for breaks.
const NOT_NULL: &str = "Member must not be null";

/// `IterableFormName`'s modelled expression, as the model writes it
/// (`smithy_query(query="shape",shape="IterableFormName")`): one of the business-metadata
/// catalog's own name expressions, which its refusals quote whole, anchoring pair included.
const ITERABLE_FORM_NAME_PATTERN: &str = r"^[a-zA-Z][a-zA-Z0-9_]*(::[a-zA-Z][a-zA-Z0-9_]*)?$";

/// One refused request of the surface: what it is, how it is sent, and the one clause it earns.
struct Refused {
    /// What the row is about.
    case: &'static str,
    /// The operation the request is sent to.
    operation: &'static str,
    /// The request body.
    request: Value,
    /// The member path the clause must name, as this service's own request model spells it.
    member_path: &'static str,
    /// The requirement the clause must state.
    requirement: String,
    /// The text of the rejected value, which the clause must quote no part of, and `None`
    /// where the request supplied no value at all for the member.
    rejected: Option<String>,
}

/// RULE: every operation of the business-metadata catalog refuses a value outside one of its
/// members' modelled constraints with HTTP 400 `InvalidInputException`, whose `Message` is the
/// validation envelope naming the member and the requirement and quoting NO part of the value.
#[tokio::test]
async fn a_modelled_constraint_is_refused_as_invalid_input_quoting_no_value() {
    let router = emulator();

    let token = "t".repeat(256);
    let glossary_name = "N".repeat(257);
    let description = "d".repeat(2049);
    let term_name = "T".repeat(257);
    let short_description = "s".repeat(1025);
    let long_description = "l".repeat(4097);
    let asset_type = "A".repeat(257);
    let attachment_name = format!("A{}", "n".repeat(256));
    let form_type_identifier = format!("F{}", "o".repeat(256));
    let schema = "s".repeat(100_001);
    let iterable_form = "1_not_a_form_name";

    let rows: Vec<Refused> = vec![
        Refused {
            case: "a glossary create whose idempotency token is one past its maximum",
            operation: "CreateGlossary",
            request: json!({ "Name": "TokenBound", "ClientToken": &token }),
            member_path: "clientToken",
            requirement: at_most(255),
            rejected: Some(token.clone()),
        },
        Refused {
            case: "a glossary create whose name is one past its maximum",
            operation: "CreateGlossary",
            request: json!({ "Name": &glossary_name }),
            member_path: "name",
            requirement: at_most(256),
            rejected: Some(glossary_name.clone()),
        },
        Refused {
            case: "a glossary create whose description is one past its maximum",
            operation: "CreateGlossary",
            request: json!({ "Name": "DescriptionBound", "Description": &description }),
            member_path: "description",
            requirement: at_most(2048),
            rejected: Some(description.clone()),
        },
        Refused {
            case: "a glossary update whose idempotency token is supplied empty",
            operation: "UpdateGlossary",
            request: json!({ "Identifier": "abc", "Name": "Renamed", "ClientToken": "" }),
            member_path: "clientToken",
            requirement: at_least(1),
            rejected: None,
        },
        Refused {
            case: "a term create that names no glossary at all",
            operation: "CreateGlossaryTerm",
            request: json!({ "Name": "Orphan" }),
            member_path: "glossaryIdentifier",
            requirement: NOT_NULL.to_string(),
            rejected: None,
        },
        Refused {
            case: "a term create whose name is one past its maximum",
            operation: "CreateGlossaryTerm",
            request: json!({ "GlossaryIdentifier": "abc", "Name": &term_name }),
            member_path: "name",
            requirement: at_most(256),
            rejected: Some(term_name.clone()),
        },
        Refused {
            case: "a term update whose short description is one past its maximum",
            operation: "UpdateGlossaryTerm",
            request: json!({ "Identifier": "abc", "ShortDescription": &short_description }),
            member_path: "shortDescription",
            requirement: at_most(1024),
            rejected: Some(short_description.clone()),
        },
        Refused {
            case: "a term update whose long description is one past its maximum",
            operation: "UpdateGlossaryTerm",
            request: json!({ "Identifier": "abc", "LongDescription": &long_description }),
            member_path: "longDescription",
            requirement: at_most(4096),
            rejected: Some(long_description.clone()),
        },
        Refused {
            case: "a glossary listing asking for a page above the range",
            operation: "ListGlossaries",
            request: json!({ "MaxResults": 101 }),
            member_path: "maxResults",
            requirement: no_more_than(100),
            rejected: Some("101".to_string()),
        },
        Refused {
            case: "a glossary listing asking for a page below the range",
            operation: "ListGlossaries",
            request: json!({ "MaxResults": 0 }),
            member_path: "maxResults",
            requirement: no_less_than(1),
            rejected: None,
        },
        Refused {
            case: "a form type listing asking for a page above the range",
            operation: "ListFormTypes",
            request: json!({ "MaxResults": 101 }),
            member_path: "maxResults",
            requirement: no_more_than(100),
            rejected: Some("101".to_string()),
        },
        Refused {
            case: "a term listing asking for a page above the range",
            operation: "ListGlossaryTerms",
            request: json!({ "GlossaryIdentifier": "abc", "MaxResults": 101 }),
            member_path: "maxResults",
            requirement: no_more_than(100),
            rejected: Some("101".to_string()),
        },
        Refused {
            case: "an asset type listing asking for a page above the range",
            operation: "ListAssetTypes",
            request: json!({ "MaxResults": 101 }),
            member_path: "maxResults",
            requirement: no_more_than(100),
            rejected: Some("101".to_string()),
        },
        Refused {
            case: "an asset put that carries no forms map",
            operation: "PutAsset",
            request: json!({
                "Identifier": "no-forms",
                "Name": "NoForms",
                "AssetTypeIdentifier": "OrderAssetType",
            }),
            member_path: "forms",
            requirement: NOT_NULL.to_string(),
            rejected: None,
        },
        Refused {
            case: "an asset put that carries no name",
            operation: "PutAsset",
            request: json!({
                "Identifier": "no-name",
                "AssetTypeIdentifier": "OrderAssetType",
                "Forms": {},
            }),
            member_path: "name",
            requirement: NOT_NULL.to_string(),
            rejected: None,
        },
        Refused {
            case: "an asset put whose asset type identifier is one past its maximum",
            operation: "PutAsset",
            request: json!({
                "Identifier": "long-type",
                "Name": "LongType",
                "AssetTypeIdentifier": &asset_type,
                "Forms": {},
            }),
            member_path: "assetTypeIdentifier",
            requirement: at_most(256),
            rejected: Some(asset_type.clone()),
        },
        Refused {
            case: "an attachment put that carries no content",
            operation: "PutAttachment",
            request: json!({ "AssetIdentifier": "an-asset", "AttachmentName": "report" }),
            member_path: "content",
            requirement: NOT_NULL.to_string(),
            rejected: None,
        },
        Refused {
            case: "an attachment put whose name is one past its maximum",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": "an-asset",
                "AttachmentName": &attachment_name,
                "Content": "{}",
            }),
            member_path: "attachmentName",
            requirement: at_most(256),
            rejected: Some(attachment_name.clone()),
        },
        Refused {
            case: "an attachment put whose iterable form name is outside the expression",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": "an-asset",
                "AttachmentName": "report",
                "IterableFormName": iterable_form,
                "Content": "{}",
            }),
            member_path: "iterableFormName",
            requirement: format!(
                "Member must satisfy regular expression pattern: {ITERABLE_FORM_NAME_PATTERN}"
            ),
            rejected: Some(iterable_form.to_string()),
        },
        Refused {
            case: "an attachment delete whose name is one past its maximum",
            operation: "DeleteAttachment",
            request: json!({
                "AssetIdentifier": "an-asset",
                "AttachmentName": &attachment_name,
            }),
            member_path: "attachmentName",
            requirement: at_most(256),
            rejected: Some(attachment_name.clone()),
        },
        Refused {
            case: "a form type delete whose identifier is one past its maximum",
            operation: "DeleteFormType",
            request: json!({ "Identifier": &form_type_identifier }),
            member_path: "identifier",
            requirement: at_most(256),
            rejected: Some(form_type_identifier.clone()),
        },
        Refused {
            case: "a form type put whose idempotency token is one past its maximum",
            operation: "PutFormType",
            request: json!({
                "Name": "TokenBound",
                "Schema": "structure TokenBound { a: String }",
                "ClientToken": &token,
            }),
            member_path: "clientToken",
            requirement: at_most(255),
            rejected: Some(token.clone()),
        },
        Refused {
            case: "a form type put whose schema is one past its maximum",
            operation: "PutFormType",
            request: json!({ "Name": "SchemaBound", "Schema": &schema }),
            member_path: "schema",
            requirement: at_most(100_000),
            rejected: Some(schema.clone()),
        },
    ];

    for row in &rows {
        let (status, body) = call(&router, row.operation, &row.request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected 400 from {}, got {status} with {body}",
            row.case, row.operation
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {:?}: expected this surface's own error class, got {} in {body}",
            row.case,
            error_code(&body)
        );
        let stated = error_message(&body);
        assert_eq!(
            stated,
            one_clause(row.member_path, &row.requirement),
            "case {:?}: unexpected refusal wording, got {stated:?}",
            row.case
        );
        if let Some(rejected) = &row.rejected {
            assert!(
                !stated.contains(rejected.as_str()),
                "case {:?}: the clause must quote no part of the rejected value, got {stated:?}",
                row.case
            );
        }
        assert_eq!(
            constraint_message(&body),
            "<no message>",
            "case {:?}: a refusal stated in the modelled error carries no lowercase message, \
             got {body}",
            row.case
        );
    }
}

/// RULE: the `Identifier` the glossary write and delete address a glossary by states its own
/// requirement — the fixed sentence, with no member echoed and no validation envelope — in the
/// same modelled `InvalidInputException`, while the rest of those operations' members keep the
/// envelope (asserted beside the other members above).
#[tokio::test]
async fn a_glossary_write_without_its_identifier_states_the_requirement() {
    let router = emulator();

    for (case, operation, request) in [
        (
            "a delete addressing no glossary",
            "DeleteGlossary",
            json!({}),
        ),
        (
            "an update addressing no glossary",
            "UpdateGlossary",
            json!({ "Name": "Renamed" }),
        ),
        (
            "an update addressing none and naming nothing either",
            "UpdateGlossary",
            json!({}),
        ),
    ] {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from {operation}, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            "identifier is required",
            "case {case:?}: unexpected refusal wording, got {body}"
        );
    }

    // The control: a glossary this account holds is still updated and deleted through the same
    // two operations, so the refusals above are about the member and not about the call.
    let created = ok(&router, "CreateGlossary", &json!({ "Name": "Addressed" })).await;
    let identifier = created["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateGlossary must mint an Id, got {created}"))
        .to_string();
    ok(
        &router,
        "UpdateGlossary",
        &json!({ "Identifier": &identifier, "Name": "Renamed" }),
    )
    .await;
    ok(
        &router,
        "DeleteGlossary",
        &json!({ "Identifier": &identifier }),
    )
    .await;
}

/// RULE: the batch reads of data quality results refuse a `ResultIds` they will not serve with
/// the error CLASS alone — no message at all — whichever of the member's requirements an
/// element missed: its bounds, the character set its type declares, or the grammar every result
/// id carries.
///
/// The rows differ along WHICH requirement the element missed and where the element sits, and
/// each is checked on both batch reads.
#[tokio::test]
async fn a_rejected_result_id_batch_states_the_error_class_alone() {
    let router = emulator();
    let well_formed = format!(
        "{}{}",
        service_com_amazonaws_glue_awsglue::state::DATA_QUALITY_RESULT_ID_PREFIX,
        "0".repeat(32)
    );

    let control_character = format!("{well_formed}\u{7}");
    let newline = format!("{well_formed}\nmore");
    let rows: Vec<(&str, Vec<String>)> = vec![
        (
            "an id carrying a control character",
            vec![control_character],
        ),
        ("an id carrying a newline", vec![newline]),
        (
            "an id outside the result id grammar",
            vec!["no-such-result-id".to_string()],
        ),
        ("an empty batch", Vec::new()),
        (
            "an id of the grammar one past the element's maximum",
            vec![format!(
                "{well_formed}{}",
                "r".repeat(256 - well_formed.chars().count())
            )],
        ),
        (
            "a well-formed id beside one carrying a control character",
            vec![well_formed.clone(), format!("{well_formed}\u{1}")],
        ),
    ];

    for operation in ["BatchGetDataQualityResult", "BatchGetDataQualityResultV2"] {
        for (case, result_ids) in &rows {
            let (status, body) = call(
                &router,
                operation,
                &json!({ "ResultIds": result_ids }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?} on {operation}: expected 400, got {status} with {body}"
            );
            assert!(
                error_code(&body).ends_with("InvalidInputException"),
                "case {case:?} on {operation}: expected InvalidInputException, got {} in {body}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                "<no Message>",
                "case {case:?} on {operation}: the class is the whole refusal, got {body}"
            );
            assert_eq!(
                constraint_message(&body),
                "<no message>",
                "case {case:?} on {operation}: the class is the whole refusal, got {body}"
            );
        }

        // The control: a well-formed id the account holds no result under is a MISS and not a
        // refusal, so the rows above are about what the batch will not serve.
        let served = ok(
            &router,
            operation,
            &json!({ "ResultIds": [&well_formed] }),
        )
        .await;
        assert_eq!(
            served["ResultsNotFound"].as_array().map(Vec::len),
            Some(1),
            "case a well-formed id nothing minted on {operation}: expected a miss, got {served}"
        );
    }
}
