// SPDX-License-Identifier: CC0-1.0

//! The `$.message` ECR Public states for a request the framework refused before any
//! handler ran, driven end to end over the wire.
//!
//! The rule under test: a request that falls outside a constraint the model declares is
//! refused with 400 `InvalidParameterException` — the one client-input error this model
//! declares — whose message is ECR Public's own template over the MEMBER and the RULE
//! alone: `Invalid parameter at '<member path>' failed to satisfy constraint:
//! '<requirement>'`, ONE clause for ONE parameter however many members of the request are
//! at fault, with the rejected value never interpolated and no "N validation error(s)
//! detected" preamble.
//!
//! Both halves of a clause are a deterministic function of the request and the model — the
//! member's dotted path, and the constraint the value fell outside of — so every row's
//! expectation is BUILT from the constraint the model declares (`smithy_query(query=
//! "shape", shape="RegistryDisplayName" | "RepositoryName" | "MaxResults" |
//! "ImageIdentifierList" | "ImageTag")`) rather than copied from a recording. The rows
//! span the class the template generalises over: each kind of constraint a member can
//! fail (a length floor and ceiling, a pattern, a numeric range, an absent required
//! member, a collection's entry count), at the top level and nested inside a list
//! element, over several operations.
//!
//! A position inside a COLLECTION is named the way the API names a parameter rather than
//! the way the validating walk steps into it, which the two tests over collections here
//! drive:
//!
//! * a constraint one ELEMENT of a list broke is stated at the LIST MEMBER, carrying the
//!   element shape's WHOLE declared constraint set inside `Member must satisfy constraint:
//!   [ … ]` ([`a_refused_list_element_is_stated_at_the_list_member_over_the_element_s_whole_set`])
//!   — never at `<list>.<position>.member`, which is no parameter of this API;
//! * a member of a STRUCTURE inside an element is stated by its own member name
//!   (`imageIds.1.member.imageTag` is the `imageTag` of an identifier the request listed).
//!
//! One member carries a rule the model does not: an image TAG the service's own validation is
//! handed — the tag a push applies, an entry of the identifier LIST — is admitted from the
//! character set an ECR tag is composed of, and a tag built from any other character is refused
//! as that expression, at the tag parameter
//! ([`an_image_tag_outside_the_tag_grammar_is_refused_as_that_expression`]), with the whole
//! admitted set still stored and read back
//! ([`every_form_the_tag_grammar_admits_is_stored_and_read_back`]). The MODELLED bounds of the
//! tag nested in the single `imageId` identifier are not that rule's to state: they keep the
//! modelled clause, at the whole path the validating walk built to the member
//! ([`an_empty_image_tag_is_stated_by_the_validation_that_reads_its_carrier`] and
//! [`a_single_identifier_s_tag_is_judged_by_the_modelled_constraints_alone`]), and so
//! does a long tag of admitted characters wherever it was carried.
//!
//! The `@pattern` half of that template carries a rule of its own, pinned over every
//! pattern-constrained value class this model declares
//! ([`the_expression_a_pattern_clause_states_is_the_model_s_without_its_anchors_or_a_slash_escape`]):
//! the expression a clause states is the member's modelled expression as the SERVICE writes
//! it — without the `^` / `$` the model anchors with, and with a `/` written bare, since a
//! slash is not a regular-expression metacharacter and `\/` matches the same character —
//! while every other escape stays, because dropping one would change what the expression
//! matches. WHICH validation refuses the value decides how that expression is delimited: the
//! name validation quotes it, the registry-addressing validation states it bare, and a class
//! neither of them reads keeps the framework's own clause for a modelled constraint
//! ([`the_registry_parameters_expression_is_stated_bare_wherever_it_is_carried`] drives the
//! registry's voice over the operations that take that member). Which values are ADMITTED is
//! untouched by how the expression is stated, which the last test here drives from both sides.

use serde_json::{json, Value};

use crate::harness::{given_manifest_blobs, image_manifest};
use crate::repository_image_lifecycle::{call, ok, service};

/// WHICH parameter a refusal of the tag an identifier LIST entry carried names, and when
/// that refusal is decided: the same template read over the one carrier whose attribution a
/// walk's own path would spell with a position and a `member` step. A child module of this
/// suite because it states that template's member half over that carrier and reuses the
/// clause builders below; the `#[path]` names its file because this suite's own module path
/// is set by one (see `tests/all.rs`).
#[path = "invalid_parameter_template/identifier_list_tag_refusal.rs"]
mod identifier_list_tag_refusal;

/// The clause ECR Public states for one refused member.
fn clause(path: &str, requirement: &str) -> String {
    format!("Invalid parameter at '{path}' failed to satisfy constraint: '{requirement}'")
}

/// The requirement a clause states at a COLLECTION member for a constraint its ELEMENTS
/// broke: the element shape's whole declared set, nested.
fn element_set(requirements: &[&str]) -> String {
    format!("Member must satisfy constraint: [{}]", requirements.join(", "))
}

/// The constraint sets this model declares on the ELEMENTS of a list member, each written as
/// the clauses AWS lists them in: the `@length` ceiling, then its floor, then the `@pattern`
/// — the expression as the model spells it, without the anchors that make its match total
/// and with every escape kept.
///
/// Source: `smithy_query(query="shape", shape="RepositoryName,BatchedOperationLayerDigest,\
/// LayerDigest,MarketplaceProductId")` — the element shapes of this model's four
/// constrained list members (`repositoryNames`, `layerDigests` on either of the two
/// operations that take one, and `marketplaceProducts`). Each set is a different SHAPE of
/// set: all three clause kinds, the two length bounds alone, and a pattern alone.
const REPOSITORY_NAME_ELEMENTS: &[&str] = &[
    "Member must have length less than or equal to 205",
    "Member must have length greater than or equal to 2",
    r"Member must satisfy regular expression pattern: [a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*",
];
const BATCHED_LAYER_DIGEST_ELEMENTS: &[&str] = &[
    "Member must have length less than or equal to 1000",
    "Member must have length greater than or equal to 0",
];
const LAYER_DIGEST_ELEMENTS: &[&str] =
    &["Member must satisfy regular expression pattern: [a-zA-Z0-9-_+.]+:[a-fA-F0-9]+"];
const MARKETPLACE_PRODUCT_ELEMENTS: &[&str] = &[
    "Member must have length less than or equal to 255",
    "Member must have length greater than or equal to 1",
    "Member must satisfy regular expression pattern: [A-Za-z0-9_-]+",
];

/// The expression an image TAG has to satisfy, and the requirement a refusal states for a tag
/// outside it.
///
/// The character set an ECR image tag is composed of — letters, digits and the three
/// separators — which the model does NOT carry (`smithy_query(query="shape",
/// shape="ImageTag")` declares `@length(1..300)` and no pattern), so the service's own
/// grammar is what a refusal names for the tags that validation is handed as values of their
/// own.
const IMAGE_TAG_EXPRESSION: &str = "[a-zA-Z0-9-_.]+";

/// The modelled ceiling on an image tag (`smithy_query(query="shape", shape="ImageTag")`),
/// which is the rule a tag the grammar ADMITS can still break.
const IMAGE_TAG_MAX: usize = 300;

/// The modelled FLOOR on an image tag, from the same `@length(1..300)`: the bound an empty tag
/// is under. Which rule a refusal STATES for a value under it follows the carrier the model
/// declares — the service's own expression (whose `+` matches no empty value) for the tags that
/// validation is handed as values of their own, the modelled requirement for a member of the
/// single `imageId` structure.
const IMAGE_TAG_MIN: usize = 1;

/// A well-formed upload id, which `CompleteLayerUpload` needs before its `layerDigests` are
/// read (`smithy_query(query="shape", shape="UploadId")`).
const AN_UPLOAD_ID: &str = "0123abcd-4567-89ef-0123-456789abcdef";

/// The `$.message` of a request refused with `InvalidParameterException`, asserting the
/// status and the wire code first.
async fn refusal_message(operation: &str, body: Value, case: &str) -> String {
    let router = service();
    refusal_message_on(&router, operation, body, case).await
}

/// [`refusal_message`] against a registry a case has already put something in — a repository
/// a layer-upload request addresses an upload inside, say.
async fn refusal_message_on(
    router: &smithy_server_runtime::MultiServiceRouter,
    operation: &str,
    body: Value,
    case: &str,
) -> String {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {parsed}"
    );
    let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
    assert!(
        wire_type.contains("InvalidParameterException"),
        "case {case:?}: expected InvalidParameterException, got {wire_type:?} in {parsed}"
    );
    parsed["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string $.message, got {parsed}"))
        .to_string()
}

#[tokio::test]
async fn a_refused_member_is_stated_as_the_member_and_the_rule_it_failed() {
    // The expression a `RepositoryName` pattern failure states: the modelled naming
    // grammar (`smithy_query(query="shape", shape="RepositoryName")`) with its anchors
    // dropped and its slash written bare, which is how this service states an expression
    // (pinned over every pattern-constrained class below).
    let repository_pattern =
        r"[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*";

    // (case, operation, request, the ONE clause the message must be)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            // `RegistryDisplayName` is `@length(0..100)`.
            "a display name one character past the ceiling",
            "PutRegistryCatalogData",
            json!({"displayName": "x".repeat(101)}),
            clause(
                "displayName",
                "Member must have length less than or equal to 100",
            ),
        ),
        (
            "a display name far past the ceiling",
            "PutRegistryCatalogData",
            json!({"displayName": "d".repeat(4096)}),
            clause(
                "displayName",
                "Member must have length less than or equal to 100",
            ),
        ),
        (
            "a display name past the ceiling in multi-byte characters",
            "PutRegistryCatalogData",
            json!({"displayName": "名".repeat(101)}),
            clause(
                "displayName",
                "Member must have length less than or equal to 100",
            ),
        ),
        (
            // `RepositoryName` is `@length(2..205)`. The FLOOR is the service's own naming
            // rule, stated in that validation's words; the ceiling is the modelled
            // constraint's.
            "a repository name below the length floor",
            "CreateRepository",
            json!({"repositoryName": "a"}),
            clause("repositoryName", "must have length greater than or equal to 2"),
        ),
        (
            "a repository name past the length ceiling",
            "CreateRepository",
            json!({"repositoryName": "z".repeat(206)}),
            clause(
                "repositoryName",
                "Member must have length less than or equal to 205",
            ),
        ),
        (
            "a repository name outside the modelled pattern",
            "CreateRepository",
            json!({"repositoryName": "Not_A/Valid Name"}),
            clause(
                "repositoryName",
                &format!("must satisfy regular expression '{repository_pattern}'"),
            ),
        ),
        (
            "a repository name outside the pattern on a read",
            "DescribeImages",
            json!({"repositoryName": "UPPER"}),
            clause(
                "repositoryName",
                &format!("must satisfy regular expression '{repository_pattern}'"),
            ),
        ),
        (
            // An ELEMENT of a list is stated at the list member, over the element shape's
            // whole set, for the constraints the MODEL enforces — the table below drives
            // that rule across every constrained list. The naming rules the service checks
            // itself are stated at `repositoryName` instead, whichever member carried the
            // name (see the own-validation table).
            "a name list entry past the element ceiling",
            "DescribeRepositories",
            json!({"repositoryNames": ["a".repeat(206)]}),
            clause("repositoryNames", &element_set(REPOSITORY_NAME_ELEMENTS)),
        ),
        (
            // `MaxResults` is `@range(1..1000)`.
            "a page size below the range floor",
            "DescribeRepositories",
            json!({"maxResults": 0}),
            clause(
                "maxResults",
                "Member must have value greater than or equal to 1",
            ),
        ),
        (
            "a page size past the range ceiling",
            "DescribeRepositories",
            json!({"maxResults": 1001}),
            clause(
                "maxResults",
                "Member must have value less than or equal to 1000",
            ),
        ),
        (
            // `ImageIdentifierList` is `@length(1..100)` — a constraint the list MEMBER
            // carries, so the clause names that member and states it as a member rule.
            "more image identifiers than the list admits",
            "BatchDeleteImage",
            json!({
                "repositoryName": "probe",
                "imageIds": (0..101).map(|i| json!({"imageTag": format!("v{i}")})).collect::<Vec<Value>>(),
            }),
            clause(
                "imageIds",
                "Member must have length less than or equal to 100",
            ),
        ),
        (
            "an empty image identifier list",
            "BatchDeleteImage",
            json!({"repositoryName": "probe", "imageIds": []}),
            clause(
                "imageIds",
                "Member must have length greater than or equal to 1",
            ),
        ),
        (
            // `ImageIdentifier$imageTag` is a member of a STRUCTURE inside a list. An empty
            // tag is outside the service's own tag EXPRESSION (its `+` matches no empty
            // value), so that expression states it — at the tag parameter, whatever position
            // the request carried it at (`an_empty_image_tag_is_stated_as_the_tag_expression`
            // drives every carrier).
            "an empty image tag inside a list element",
            "BatchDeleteImage",
            json!({"repositoryName": "probe", "imageIds": [{"imageTag": ""}]}),
            clause(
                "imageTag",
                &format!("must satisfy regular expression '{IMAGE_TAG_EXPRESSION}'"),
            ),
        ),
        (
            // A tag the grammar ADMITS broke the modelled ceiling and nothing else, so that
            // constraint states it — at the path the validating walk built for the member
            // of the element it was carried in.
            "an over-long image tag in the second list element",
            "BatchDeleteImage",
            json!({
                "repositoryName": "probe",
                "imageIds": [{"imageTag": "ok"}, {"imageTag": "t".repeat(IMAGE_TAG_MAX + 1)}],
            }),
            clause(
                "imageIds.2.member.imageTag",
                &format!("Member must have length less than or equal to {IMAGE_TAG_MAX}"),
            ),
        ),
        (
            // `RepositoryCatalogDataInput$description` is `@length(0..1024)`.
            "an over-long catalog description",
            "PutRepositoryCatalogData",
            json!({
                "repositoryName": "probe",
                "catalogData": {"description": "c".repeat(1025)},
            }),
            clause(
                "catalogData.description",
                "Member must have length less than or equal to 1024",
            ),
        ),
    ];

    for (case, operation, body, expected) in rows {
        let actual = refusal_message(operation, body, case).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

#[tokio::test]
async fn a_refusal_names_the_member_and_never_the_value_it_rejected() {
    // Rows whose rejected value is a string a message could echo: each one is long or
    // distinctive enough that its presence in the message is unmistakable.
    let rows: Vec<(&str, &str, Value, String, &str)> = vec![
        (
            "a display name past the ceiling",
            "PutRegistryCatalogData",
            json!({"displayName": "secret-display-name-".repeat(10)}),
            "secret-display-name-".repeat(10),
            "displayName",
        ),
        (
            "a repository name outside the pattern",
            "CreateRepository",
            json!({"repositoryName": "Secret/Repository Name"}),
            "Secret/Repository Name".to_string(),
            "repositoryName",
        ),
        (
            "an over-long image tag",
            "BatchDeleteImage",
            json!({"repositoryName": "probe", "imageIds": [{"imageTag": "tag-secret".repeat(40)}]}),
            "tag-secret".repeat(40),
            "imageIds.1.member.imageTag",
        ),
        (
            "an over-long catalog description",
            "PutRepositoryCatalogData",
            json!({
                "repositoryName": "probe",
                "catalogData": {"description": "description-secret".repeat(100)},
            }),
            "description-secret".repeat(100),
            "catalogData.description",
        ),
    ];

    for (case, operation, body, rejected, path) in rows {
        let actual = refusal_message(operation, body, case).await;
        assert!(
            !actual.contains(&rejected),
            "case {case:?}: the message must not echo the rejected value, got {actual:?}"
        );
        assert!(
            actual.starts_with(&format!("Invalid parameter at '{path}' ")),
            "case {case:?}: the message must open with the member at fault, got {actual:?}"
        );
        // The framework's own envelope is what this template replaces: neither its
        // preamble nor its `Value '<v>' at` clause may survive.
        assert!(
            !actual.contains("validation error"),
            "case {case:?}: the message must carry no validation-error preamble, got {actual:?}"
        );
        assert!(
            !actual.contains("Value "),
            "case {case:?}: the message must not state the value at all, got {actual:?}"
        );
        // The message is bounded by the member path and the rule, never by the request.
        assert!(
            actual.len() < 200,
            "case {case:?}: the message must not grow with the request, got {} characters \
             in {actual:?}",
            actual.len()
        );
    }
}

#[tokio::test]
async fn an_absent_required_member_is_stated_as_a_member_that_must_not_be_null() {
    // (case, operation, request, the member the refusal must name)
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        ("no repositoryName at all", "CreateRepository", json!({}), "repositoryName"),
        (
            "no imageIds beside a repositoryName",
            "BatchDeleteImage",
            json!({"repositoryName": "probe"}),
            "imageIds",
        ),
        (
            "no layerDigests beside the upload it names",
            "CompleteLayerUpload",
            json!({
                "repositoryName": "probe",
                "uploadId": "0123abcd-4567-89ef-0123-456789abcdef",
            }),
            "layerDigests",
        ),
        (
            "no catalogData on a repository catalog write",
            "PutRepositoryCatalogData",
            json!({"repositoryName": "probe"}),
            "catalogData",
        ),
    ];

    for (case, operation, body, member) in rows {
        let actual = refusal_message(operation, body, case).await;
        let expected = clause(member, "Member must not be null");
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

#[tokio::test]
async fn a_request_the_service_s_own_validation_refuses_is_stated_as_that_one_clause() {
    // The service's own parameter validation reads one parameter, finds it unusable and
    // answers about that one, so a request it refuses is stated as a single clause whatever
    // modelled constraint another member of the same request also broke. The rows differ
    // along WHICH parameter that validation refused and what else of the request is at
    // fault; the clause itself is the one the own-validation table above pins.
    let repository_pattern =
        r"[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*";
    // (case, operation, request, the ONE clause it must be)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a name under the floor beside a bad page size and a bad tag",
            "DescribeImages",
            json!({"repositoryName": "", "maxResults": 0, "imageIds": [{"imageTag": ""}]}),
            clause("repositoryName", "must have length greater than or equal to 2"),
        ),
        (
            "a name outside the grammar beside an over-long description",
            "CreateRepository",
            json!({
                "repositoryName": "Invalid_Name!!probe",
                "catalogData": {"description": "d".repeat(1025)},
            }),
            clause(
                "repositoryName",
                &format!("must satisfy regular expression '{repository_pattern}'"),
            ),
        ),
        (
            "a name outside the grammar beside an empty product list",
            "CreatePremiumRepository",
            json!({"repositoryName": "team//app", "marketplaceProducts": []}),
            clause(
                "repositoryName",
                &format!("must satisfy regular expression '{repository_pattern}'"),
            ),
        ),
        (
            "a registry under the floor beside an over-long digest",
            "BatchCheckLayerAvailability",
            json!({
                "registryId": "x",
                "repositoryName": "team/app",
                "layerDigests": ["d".repeat(1001)],
            }),
            clause("registryId", "must have a length greater than or equal to 2"),
        ),
    ];

    for (case, operation, body, expected) in rows {
        let actual = refusal_message(operation, body, case).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the one clause {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains("; Invalid parameter at "),
            "case {case:?}: the service's own validation states one parameter, got {actual:?}"
        );
    }
}

#[tokio::test]
async fn modelled_constraints_are_stated_together_with_a_member_s_expression_first() {
    // The modelled constraints are collected by ONE validating walk, so a request breaking
    // several of them is told about each, as its own clause, joined with `; ` — including two
    // requirements of the SAME member, whose expression is stated before its bounds. The
    // rows differ along whether the clauses are two requirements of one member or one each of
    // two members.
    let alias_pattern = r"[a-z][a-z0-9]+(?:[._-][a-z0-9]+)*";
    // (case, operation, request, the clauses in the order the message joins them)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            // A one-character alias is under the modelled floor AND outside the modelled
            // expression, which that expression's own `+` makes unmatchable.
            "both requirements of one member",
            "DescribeEntitledImages",
            json!({"registryAlias": "x", "repositoryName": "team/app"}),
            vec![
                clause(
                    "registryAlias",
                    &format!("Member must satisfy regular expression pattern: {alias_pattern}"),
                ),
                clause(
                    "registryAlias",
                    "Member must have length greater than or equal to 2",
                ),
            ],
        ),
        (
            "one requirement each of two members",
            "DescribeEntitledImages",
            json!({
                "registryAlias": "x".repeat(51),
                "repositoryName": "team/app",
                "maxResults": 0,
            }),
            vec![
                clause(
                    "registryAlias",
                    "Member must have length less than or equal to 50",
                ),
                clause(
                    "maxResults",
                    "Member must have value greater than or equal to 1",
                ),
            ],
        ),
    ];

    for (case, operation, body, clauses) in rows {
        let actual = refusal_message(operation, body, case).await;
        let expected = clauses.join("; ");
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

#[tokio::test]
async fn a_refused_list_element_is_stated_at_the_list_member_over_the_element_s_whole_set() {
    // (case, operation, request, the list member the clause names, the element set it states)
    // One row per constrained list member of this model — `repositoryNames`, `layerDigests`
    // on each of the two operations that take one (whose element shapes declare DIFFERENT
    // sets, so these rows also pin that one member name is never answered with the other's
    // set), and `marketplaceProducts` — plus rows differing along which constraint of the
    // element shape the value broke (a ceiling, a floor, a pattern) and which POSITION in the
    // list offended: all of which state the one set, because the set is the element shape's
    // and not the offending value's. A name list is here only for the constraints the MODEL
    // enforces: the naming rules the service checks itself are stated by that validation
    // instead
    // ([`a_parameter_the_service_validates_itself_is_stated_in_that_validation_s_words`]).
    let rows: Vec<(&str, &str, Value, &str, &[&str])> = vec![
        (
            "a name list entry past the element ceiling",
            "DescribeRepositories",
            json!({"repositoryNames": ["a".repeat(206)]}),
            "repositoryNames",
            REPOSITORY_NAME_ELEMENTS,
        ),
        (
            "a second name list entry past the element ceiling",
            "DescribeRepositories",
            json!({"repositoryNames": ["well-formed", "a".repeat(206)]}),
            "repositoryNames",
            REPOSITORY_NAME_ELEMENTS,
        ),
        (
            "a name list entry on the premium reader",
            "DescribePremiumRepositories",
            json!({"repositoryNames": ["a".repeat(206)]}),
            "repositoryNames",
            REPOSITORY_NAME_ELEMENTS,
        ),
        (
            "a layer digest past the batched element ceiling",
            "BatchCheckLayerAvailability",
            json!({"repositoryName": "team/app", "layerDigests": ["d".repeat(1001)]}),
            "layerDigests",
            BATCHED_LAYER_DIGEST_ELEMENTS,
        ),
        (
            "a layer digest outside the digest grammar",
            "CompleteLayerUpload",
            json!({
                "repositoryName": "team/app",
                "uploadId": AN_UPLOAD_ID,
                "layerDigests": ["not-a-digest"],
            }),
            "layerDigests",
            LAYER_DIGEST_ELEMENTS,
        ),
        (
            "a product id outside the product grammar",
            "PutPremiumRepositoryProducts",
            json!({"repositoryName": "team/app", "marketplaceProducts": ["bad product!"]}),
            "marketplaceProducts",
            MARKETPLACE_PRODUCT_ELEMENTS,
        ),
        (
            "a second product id past the element ceiling",
            "PutPremiumRepositoryProducts",
            json!({
                "repositoryName": "team/app",
                "marketplaceProducts": ["prod-1", "p".repeat(256)],
            }),
            "marketplaceProducts",
            MARKETPLACE_PRODUCT_ELEMENTS,
        ),
        (
            "an empty product id on the premium writer",
            "CreatePremiumRepository",
            json!({"repositoryName": "team/app", "marketplaceProducts": [""]}),
            "marketplaceProducts",
            MARKETPLACE_PRODUCT_ELEMENTS,
        ),
    ];

    for (case, operation, body, member, set) in rows {
        let actual = refusal_message(operation, body, case).await;
        let expected = clause(member, &element_set(set));
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        // The walk's own step into an element is what must NOT reach the wire.
        assert!(
            !actual.contains(".member"),
            "case {case:?}: the clause must name no element position, got {actual:?}"
        );
    }
}

#[tokio::test]
async fn a_parameter_the_service_validates_itself_is_stated_in_that_validation_s_words() {
    // The parameters this service checks with code of its own rather than leaving to the
    // modelled constraint: the repository NAME (its length floor and the naming grammar), the
    // registry id-or-alias (its length floor) and the image TAG (the character set it is
    // composed of, which the tag test below drives on its own). Each states the PARAMETER it
    // validates — the singular name of the VALUE it reads, whether the request carried that
    // value as a parameter of its own, as an entry of a list, or at the far end of an
    // association — and its own sentence, in which `must …` carries no leading `Member`.
    //
    // (case, operation, request, the parameter named, the requirement stated)
    let repository_pattern =
        r"[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*";
    let name_floor = "must have length greater than or equal to 2";
    let name_grammar = format!("must satisfy regular expression '{repository_pattern}'");
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "a name under the floor on a writer",
            "CreateRepository",
            json!({"repositoryName": "a"}),
            "repositoryName",
            name_floor.to_string(),
        ),
        (
            "a name under the floor on a reader",
            "DescribeImages",
            json!({"repositoryName": "a"}),
            "repositoryName",
            name_floor.to_string(),
        ),
        (
            "a name under the floor inside a reader's name list",
            "DescribeRepositories",
            json!({"repositoryNames": ["a"]}),
            "repositoryName",
            name_floor.to_string(),
        ),
        (
            "a second name under the floor inside a reader's name list",
            "DescribeRepositories",
            json!({"repositoryNames": ["well-formed", "a"]}),
            "repositoryName",
            name_floor.to_string(),
        ),
        (
            "a name outside the grammar on a writer",
            "CreateRepository",
            json!({"repositoryName": "Bad!Name"}),
            "repositoryName",
            name_grammar.clone(),
        ),
        (
            "a name outside the grammar inside a reader's name list",
            "DescribeRepositories",
            json!({"repositoryNames": ["Bad!Name"]}),
            "repositoryName",
            name_grammar.clone(),
        ),
        (
            // The other end of an association carries a repository NAME, so the validation
            // that reads it is the name validation and the parameter it states is that
            // value's own — not the wire member the name arrived on.
            "the other end of an association",
            "AssociateRepositories",
            json!({
                "repositoryName": "team/app",
                "repositoryType": "FREE",
                "associatedRepositoryName": "Bad!Name",
                "associatedRepositoryType": "PREMIUM",
            }),
            "repositoryName",
            name_grammar.clone(),
        ),
        (
            // `RegistryIdOrAlias` is `@length(2..50)`: the registry a batch addressed may be
            // named by id or by alias, and its floor is the service's own.
            "a registry id or alias under the floor",
            "BatchCheckLayerAvailability",
            json!({
                "registryId": "x",
                "repositoryName": "team/app",
                "layerDigests": ["sha256:0123456789abcdef"],
            }),
            "registryId",
            "must have a length greater than or equal to 2".to_string(),
        ),
        (
            "a registry id or alias under the floor on an upload",
            "CompleteLayerUpload",
            json!({
                "registryId": "x",
                "repositoryName": "team/app",
                "uploadId": AN_UPLOAD_ID,
                "layerDigests": ["sha256:0123456789abcdef"],
            }),
            "registryId",
            "must have a length greater than or equal to 2".to_string(),
        ),
        (
            // The same parameter on a delete batch, and its other bound: one past the
            // ceiling `RegistryIdOrAlias` declares.
            "a registry id or alias under the floor on a delete batch",
            "BatchDeleteImage",
            json!({
                "registryId": "x",
                "repositoryName": "team/app",
                "imageIds": [{"imageTag": "live"}],
            }),
            "registryId",
            "must have a length greater than or equal to 2".to_string(),
        ),
        (
            "a registry id or alias past the ceiling on a delete batch",
            "BatchDeleteImage",
            json!({
                "registryId": "r".repeat(51),
                "repositoryName": "team/app",
                "imageIds": [{"imageTag": "live"}],
            }),
            "registryId",
            "must have a length less than or equal to 50".to_string(),
        ),
    ];

    for (case, operation, body, parameter, requirement) in rows {
        let actual = refusal_message(operation, body, case).await;
        let expected = clause(parameter, &requirement);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        // The modelled constraint's own vocabulary is what this validation does NOT speak.
        assert!(
            !actual.contains("'Member must"),
            "case {case:?}: the service's own validation states no `Member must …` clause, \
             got {actual:?}"
        );
    }
}

#[tokio::test]
async fn an_image_tag_outside_the_tag_grammar_is_refused_as_that_expression() {
    // The ways a tag falls outside the character set an ECR tag is composed of: a character no
    // run admits (punctuation, a path separator, a reference separator), whitespace, a
    // non-ASCII letter — each one carried by every position this validation is HANDED a tag at,
    // since the rule is the tag's and not the operation's. Two values are not among the rows:
    // the EMPTY tag, which is under the member's modelled floor as well, so which of the two
    // rules states it depends on the carrier
    // ([`an_empty_image_tag_is_stated_by_the_validation_that_reads_its_carrier`]); and the tag
    // of a single `imageId`, which this validation is not handed at all
    // ([`a_single_identifier_s_tag_is_judged_by_the_modelled_constraints_alone`]).
    let outside = [
        ("a space between words", "two words".to_string()),
        ("a reference separator", "repo:tag".to_string()),
        ("a path separator", "team/app".to_string()),
        ("a plus", "1.0+build".to_string()),
        ("a non-ASCII letter", "versión".to_string()),
        ("a tag of one character outside the set", "!".to_string()),
    ];
    let expected = clause(
        "imageTag",
        &format!("must satisfy regular expression '{IMAGE_TAG_EXPRESSION}'"),
    );

    for (case, tag) in outside {
        // (how the tag is carried, the operation that takes it, the request)
        // Every implemented operation that is handed a tag and can only REFUSE a request it
        // cannot serve. `BatchDeleteImage` is handed one too, and holds it to the same
        // grammar, but reports one failure per entry instead of refusing the batch (the
        // `InvalidImageTag` its model declares, driven in
        // `batch_delete_image_failure_order.rs`); `DescribeEntitledImages` is scaffolded, so
        // only the refusal its model-constrained members earn is observable there.
        let carriers: Vec<(&str, &str, Value)> = vec![
            (
                "an identifier list entry",
                "DescribeImages",
                json!({"repositoryName": "team/app", "imageIds": [{"imageTag": tag}]}),
            ),
            (
                "the second identifier of a list",
                "DescribeImages",
                json!({
                    "repositoryName": "team/app",
                    "imageIds": [{"imageTag": "well-formed"}, {"imageTag": tag}],
                }),
            ),
            (
                "the tag a push applies",
                "PutImage",
                json!({
                    "repositoryName": "team/app",
                    "imageManifest": image_manifest("tag-grammar", 1, &[]),
                    "imageTag": tag,
                }),
            ),
        ];
        for (carried, operation, body) in carriers {
            let label = format!("{case} as {carried}");
            let actual = refusal_message(operation, body, &label).await;
            assert_eq!(
                actual, expected,
                "case {label:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// The member path the validating walk builds to the tag of the SINGLE identifier a request
/// names one image by, which is the path a modelled bound on that member is stated at.
const SINGLE_IDENTIFIER_TAG: &str = "imageId.imageTag";

/// RULE: an empty tag is under the member's modelled `@length` floor AND outside the
/// expression this service holds the tags it is handed to, and WHICH of the two states it is
/// decided by the carrier the model declares for the value:
///
/// * a tag the service's own validation is handed as a value — the tag a push applies, an
///   entry of an identifier LIST it walks entry by entry — is stated by that validation, in
///   its own words at the bare tag parameter, whatever position the request carried it at;
/// * a tag nested in the single `imageId` STRUCTURE a request names one image by is taken
///   apart by nothing ahead of the modelled walk, so the MODELLED requirement states it, at
///   the whole dotted path that walk built to the member.
///
/// The rows differ along that carrier — a single identifier on each operation that takes one,
/// an entry of a list at the first and at a later position, the push's own parameter — and the
/// bound stated for the modelled half is read off the model
/// (`smithy_query(query="shape", shape="ImageTag")`: `@length(1..300)`), not off a recording.
#[tokio::test]
async fn an_empty_image_tag_is_stated_by_the_validation_that_reads_its_carrier() {
    let as_the_expression = clause(
        "imageTag",
        &format!("must satisfy regular expression '{IMAGE_TAG_EXPRESSION}'"),
    );
    let as_the_modelled_floor = clause(
        SINGLE_IDENTIFIER_TAG,
        &format!("Member must have length greater than or equal to {IMAGE_TAG_MIN}"),
    );
    // (case, the operation, the request, the clause the message must be)
    let carriers: Vec<(&str, &str, Value, &String)> = vec![
        (
            "the identifier of a single-image write",
            "SetImageStatus",
            json!({
                "repositoryName": "team/app",
                "repositoryType": "PREMIUM",
                "imageId": {"imageTag": ""},
                "status": "ACTIVE",
            }),
            &as_the_modelled_floor,
        ),
        (
            "the identifier of a single-image read",
            "DescribeImageScanFindings",
            json!({
                "repositoryName": "team/app",
                "repositoryType": "PREMIUM",
                "imageId": {"imageTag": ""},
            }),
            &as_the_modelled_floor,
        ),
        (
            "an identifier list entry",
            "DescribeImages",
            json!({"repositoryName": "team/app", "imageIds": [{"imageTag": ""}]}),
            &as_the_expression,
        ),
        (
            "the second identifier of a list",
            "BatchDeleteImage",
            json!({
                "repositoryName": "team/app",
                "imageIds": [{"imageTag": "well-formed"}, {"imageTag": ""}],
            }),
            &as_the_expression,
        ),
        (
            "the tag a push applies",
            "PutImage",
            json!({
                "repositoryName": "team/app",
                "imageManifest": image_manifest("empty-tag", 1, &[]),
                "imageTag": "",
            }),
            &as_the_expression,
        ),
    ];

    for (case, operation, body, expected) in carriers {
        let actual = refusal_message(operation, body, case).await;
        assert_eq!(
            &actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        // Neither clause states the walk's step INTO a collection: a position and the
        // `member` segment after it are no parameter of this API.
        assert!(
            !actual.contains(".member."),
            "case {case:?}: expected no collection step in the member path, got {actual:?}"
        );
    }
}

/// RULE: the tag of the SINGLE `imageId` identifier a request names one image by is judged by
/// the MODELLED constraints alone — a value outside `ImageTag`'s `@length` is refused as that
/// constraint's own requirement at the dotted member path, and a value inside it is carried
/// into the operation's own work whatever characters it is built from, since the model declares
/// no expression for the member.
///
/// The rows differ along what the rule generalises over: each bound the model declares
/// (`smithy_query(query="shape", shape="ImageTag")`: `@length(1..300)`), the value just past
/// each, and a value INSIDE the bounds built from characters the service's own tag expression
/// does not admit — the one the model is silent about, which no clause may refuse.
#[tokio::test]
async fn a_single_identifier_s_tag_is_judged_by_the_modelled_constraints_alone() {
    let at_the_floor = "v".repeat(IMAGE_TAG_MIN);
    let at_the_ceiling = "t".repeat(IMAGE_TAG_MAX);
    let past_the_ceiling = "t".repeat(IMAGE_TAG_MAX + 1);
    // (case, the tag, the clause a refusal must be, or `None` where the model admits the tag)
    let rows: Vec<(&str, &str, Option<String>)> = vec![
        (
            "a tag under the floor",
            "",
            Some(clause(
                SINGLE_IDENTIFIER_TAG,
                &format!("Member must have length greater than or equal to {IMAGE_TAG_MIN}"),
            )),
        ),
        ("a tag at the floor", at_the_floor.as_str(), None),
        ("a tag at the ceiling", at_the_ceiling.as_str(), None),
        (
            "a tag one character past the ceiling",
            past_the_ceiling.as_str(),
            Some(clause(
                SINGLE_IDENTIFIER_TAG,
                &format!("Member must have length less than or equal to {IMAGE_TAG_MAX}"),
            )),
        ),
        ("a tag carrying a space", "two words", None),
        ("a tag carrying a reference separator", "repo:tag", None),
        ("a tag carrying a non-ASCII letter", "versión", None),
    ];

    for (case, tag, refused_as) in rows {
        let router = service();
        let request = json!({
            "repositoryName": "team/app",
            "repositoryType": "PREMIUM",
            "imageId": {"imageTag": tag},
            "status": "ACTIVE",
        });
        match refused_as {
            Some(expected) => {
                let actual = refusal_message_on(&router, "SetImageStatus", request, case).await;
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {expected:?}, got {actual:?}"
                );
            }
            None => {
                // The premium repository such a tag would be resolved inside cannot be created
                // through this API yet (`CreatePremiumRepository` is a scaffold stub), so what
                // the answer must show is that validation let the value THROUGH: the operation's
                // own work answers about the repository it could not find, naming no parameter.
                let (status, parsed) = call(&router, "SetImageStatus", request).await;
                let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
                assert!(
                    !wire_type.contains("InvalidParameterException"),
                    "case {case:?}: expected a tag the model admits to pass validation, \
                     got {status} with {parsed}"
                );
                // What such a tag reaches is the operation's own work, which answers about
                // the repository or the image it could not find, not about a parameter.
                assert!(
                    !parsed["message"]
                        .as_str()
                        .unwrap_or_default()
                        .contains("Invalid parameter at"),
                    "case {case:?}: expected no constraint clause, got {status} with {parsed}"
                );
            }
        }
    }
}

#[tokio::test]
async fn every_form_the_tag_grammar_admits_is_stored_and_read_back() {
    let router = service();
    let repository = "tags/admitted";
    ok(
        &router,
        "CreateRepository",
        json!({"repositoryName": repository}),
        "the repository the admitted tags are pushed into",
    )
    .await;

    // The forms the tag grammar admits, differing along WHICH run of the character set the
    // tag is built from and which separators it carries — the other side of the refusals
    // above: how the expression is stated changed the message, not which tags are taken.
    let admitted = [
        ("lower-case letters", "latest"),
        ("upper-case letters", "RELEASE"),
        ("digits alone", "20260101"),
        ("a hyphen separator", "v1-0"),
        ("an underscore separator", "v1_0"),
        ("dot separators", "1.2.3"),
        ("every separator at once", "Release-2.0_rc1"),
        ("one character", "v"),
        ("the modelled ceiling", &"t".repeat(IMAGE_TAG_MAX)),
    ];
    for (case, tag) in admitted {
        let manifest = image_manifest(&format!("admitted-{case}"), 1, &[]);
        given_manifest_blobs(&router, repository, &manifest, case).await;
        ok(
            &router,
            "PutImage",
            json!({
                "repositoryName": repository,
                "imageManifest": manifest,
                "imageTag": tag,
            }),
            case,
        )
        .await;
        let described = ok(
            &router,
            "DescribeImages",
            json!({"repositoryName": repository, "imageIds": [{"imageTag": tag}]}),
            case,
        )
        .await;
        let tags: Vec<&str> = described["imageDetails"][0]["imageTags"]
            .as_array()
            .map(|tags| tags.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        assert!(
            tags.contains(&tag),
            "case {case:?}: expected the pushed tag to read back, got {described}"
        );
    }
}

/// The `@pattern` each value class this model constrains declares, as the MODEL spells it.
/// Source: `smithy_query(query="shape", shape="RepositoryName,UploadId,LayerDigest,\
/// RegistryAliasName,PublisherReportId,RegistryId")` — the six constrained classes this
/// model carries, and the only ones a `@pattern` clause can be stated for.
const REPOSITORY_NAME_PATTERN: &str =
    r"^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$";
const UPLOAD_ID_PATTERN: &str =
    "^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$";
const LAYER_DIGEST_PATTERN: &str = "^[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+$";
const REGISTRY_ALIAS_PATTERN: &str = r"^[a-z][a-z0-9]+(?:[._-][a-z0-9]+)*$";
const PUBLISHER_REPORT_ID_PATTERN: &str = "^[a-z0-9]+$";
const REGISTRY_ID_PATTERN: &str = "^[0-9]{12}$";

/// Each of those classes paired with the expression a refusal states for it: the model's
/// own expression with the `^` / `$` dropped and `\/` written as the bare `/` it matches,
/// every other escape kept (`\.` stays in the naming grammar, and the registry alias keeps
/// its non-capturing group).
const PATTERN_CLASSES: [(&str, &str); 6] = [
    (
        REPOSITORY_NAME_PATTERN,
        r"[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*",
    ),
    (
        UPLOAD_ID_PATTERN,
        "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}",
    ),
    (LAYER_DIGEST_PATTERN, "[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+"),
    (
        REGISTRY_ALIAS_PATTERN,
        r"[a-z][a-z0-9]+(?:[._-][a-z0-9]+)*",
    ),
    (PUBLISHER_REPORT_ID_PATTERN, "[a-z0-9]+"),
    (REGISTRY_ID_PATTERN, "[0-9]{12}"),
];

/// The expression a clause states for the class the model spells `modelled`.
fn stated_expression(modelled: &str) -> &'static str {
    PATTERN_CLASSES
        .iter()
        .find(|(source, _)| *source == modelled)
        .map(|(_, stated)| *stated)
        .unwrap_or_else(|| panic!("{modelled:?} is one of the classes the model constrains"))
}

/// Which validator refuses a value of a pattern-constrained class, and so whose VOICE the
/// clause is in.
#[derive(Clone, Copy)]
enum PatternVoice {
    /// The repository-NAME validation this service runs itself: it quotes the expression it
    /// states.
    Name,
    /// The validation of the registry a request addresses, which this service runs itself
    /// too: it states the expression bare, as it states that parameter's length bounds with
    /// the article of its own.
    Registry,
    /// No validation of this service's own: the modelled `@pattern` alone, stated the way the
    /// framework states a declared constraint.
    Modelled,
}

/// The requirement a clause states for one class, in the voice of the validation that refuses
/// it: the names a caller chooses are read by this service's own name validation, the registry
/// it addresses by this service's own registry validation, and the opaque identifiers this
/// service MINTS (an upload session, a publisher report) and the registry ALIAS by the modelled
/// constraint alone — which the recordings of this surface state that way.
fn pattern_requirement(modelled: &str, voice: PatternVoice) -> String {
    let stated = stated_expression(modelled);
    match voice {
        PatternVoice::Name => format!("must satisfy regular expression '{stated}'"),
        PatternVoice::Registry => format!("must satisfy regular expression {stated}"),
        PatternVoice::Modelled => modelled_pattern_requirement(modelled),
    }
}

/// The framework's own requirement for a modelled `@pattern`: the expression without the
/// anchoring that makes its match total, and with every escape the model writes kept.
fn modelled_pattern_requirement(modelled: &str) -> String {
    format!(
        "Member must satisfy regular expression pattern: {}",
        modelled
            .trim_start_matches('^')
            .trim_end_matches('$')
    )
}

#[tokio::test]
async fn the_expression_a_pattern_clause_states_is_the_model_s_without_its_anchors_or_a_slash_escape(
) {
    // (case, operation, request, the member the clause names, the class it fails, the voice
    // the clause is in — which is the validation that refuses that class)
    // One row per pattern-constrained class, and for the one class several members target,
    // one row per KIND of member carrying it: a writer's and a reader's. Every other member
    // of each request is well formed, so each message is the one clause. An ENTRY of a list
    // is not here: an element's constraints are stated at the list member, over the element
    // shape's whole set, which
    // [`a_refused_list_element_is_stated_at_the_list_member_over_the_element_s_whole_set`]
    // drives over every constrained list of this model, the expression included.
    let rows: Vec<(&str, &str, Value, &str, &str, PatternVoice)> = vec![
        (
            "a repository name on a writer",
            "CreateRepository",
            json!({"repositoryName": "Invalid_Name!!probe"}),
            "repositoryName",
            REPOSITORY_NAME_PATTERN,
            PatternVoice::Name,
        ),
        (
            "a repository name on a reader",
            "DescribeImages",
            json!({"repositoryName": "UPPER/name"}),
            "repositoryName",
            REPOSITORY_NAME_PATTERN,
            PatternVoice::Name,
        ),
        (
            // An upload id is MINTED by this service and constrained by the model alone, so
            // the clause is the one the framework states for a modelled constraint — never
            // the service's own quoted expression.
            "an upload id",
            "CompleteLayerUpload",
            json!({
                "repositoryName": "team/app",
                "uploadId": "not-an-upload-id",
                "layerDigests": ["sha256:0123456789abcdef"],
            }),
            "uploadId",
            UPLOAD_ID_PATTERN,
            PatternVoice::Modelled,
        ),
        (
            // The same id on the part upload: which clause a refusal states is a property of
            // the MEMBER and of the rule that refused it, not of the operation carrying it.
            "an upload id on the part upload",
            "UploadLayerPart",
            json!({
                "repositoryName": "team/app",
                "uploadId": "not-an-upload-id",
                "partFirstByte": 0,
                "partLastByte": 0,
                // awsJson1_1 carries a blob as base64 of its bytes.
                "layerPartBlob": aws_smithy_types::base64::encode([7u8]),
            }),
            "uploadId",
            UPLOAD_ID_PATTERN,
            PatternVoice::Modelled,
        ),
        (
            // The registry ALIAS is model-constrained and nothing else, so its expression is
            // stated the way the framework states a modelled constraint.
            "a registry alias",
            "DescribeEntitledImages",
            json!({"registryAlias": "Bad_Alias", "repositoryName": "team/app"}),
            "registryAlias",
            REGISTRY_ALIAS_PATTERN,
            PatternVoice::Modelled,
        ),
        (
            // A publisher report id is minted the same way, and stated the same way.
            "a publisher report id",
            "GetDownloadUrlForPublisherReport",
            json!({"reportId": "NOT-A-REPORT"}),
            "reportId",
            PUBLISHER_REPORT_ID_PATTERN,
            PatternVoice::Modelled,
        ),
        (
            "a registry id",
            "DescribeRepositories",
            json!({"registryId": "not-an-account"}),
            "registryId",
            REGISTRY_ID_PATTERN,
            PatternVoice::Registry,
        ),
    ];

    for (case, operation, body, member, modelled, voice) in rows {
        let router = service();
        // A layer-upload request addresses an upload INSIDE the repository it names, and
        // that repository is resolved before the upload id's own form is stated
        // (`src/service/upload_addressing.rs`), so the repository those rows name is
        // created first — the clause under test is about the id, not about the repository.
        if matches!(operation, "UploadLayerPart" | "CompleteLayerUpload") {
            ok(
                &router,
                "CreateRepository",
                json!({"repositoryName": "team/app"}),
                case,
            )
            .await;
        }
        let actual = refusal_message_on(&router, operation, body, case).await;
        let requirement = pattern_requirement(modelled, voice);
        let expected = clause(member, &requirement);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        // The model's own spelling of the expression — its anchors, and the backslash it
        // writes before the slash — is what must NOT reach the wire.
        assert!(
            !actual.contains(modelled),
            "case {case:?}: the clause must not quote the model's own spelling \
             {modelled:?}, got {actual:?}"
        );
        assert!(
            !actual.contains(r"\/"),
            "case {case:?}: a slash in the stated expression carries no backslash, got \
             {actual:?}"
        );
    }
}

/// The values the account-id shape of `registryId` refuses, each a different way of not being
/// twelve digits (`smithy_query(query="shape", shape="RegistryId")` — `@pattern
/// "^[0-9]{12}$"`, no `@length`): one digit short, one digit long, a digit replaced by a
/// letter, no digit at all, the digits broken up by separators, and nothing at all.
const MALFORMED_ACCOUNT_IDS: [(&str, &str); 6] = [
    ("one digit short", "12345678901"),
    ("one digit long", "1234567890123"),
    ("a letter among the digits", "00000000000a"),
    ("no digit at all", "abcdefghijkl"),
    ("the digits broken up", "1234-5678-9012"),
    ("nothing at all", ""),
];

/// RULE: the registry a request addresses is read by validation of this service's own, which
/// states the expression that parameter has to satisfy BARE — the clause ends in the
/// expression itself, with nothing delimiting it — wherever the member is carried and whatever
/// way the value fails it.
///
/// The rows differ along what the rule generalises over: how the value misses the expression
/// (its length either way, its character set, its punctuation, an empty value) and which
/// operation carried the member — readers, writers and deletes alike, including an operation
/// whose handler is still scaffolded, since validation answers ahead of every handler. Every
/// other member of each request is well formed, so each message is the one clause.
#[tokio::test]
async fn the_registry_parameters_expression_is_stated_bare_wherever_it_is_carried() {
    // The expression the clause states: the modelled one without the anchors that make its
    // match total.
    let expected = clause(
        "registryId",
        &format!(
            "must satisfy regular expression {}",
            stated_expression(REGISTRY_ID_PATTERN)
        ),
    );

    // (operation, the members it needs beside `registryId`)
    let carriers: Vec<(&str, Value)> = vec![
        ("DescribeRepositories", json!({})),
        ("DescribePremiumRepositories", json!({})),
        ("DescribeImages", json!({"repositoryName": "team/app"})),
        ("GetRepositoryPolicy", json!({"repositoryName": "team/app"})),
        ("DeleteRepositoryPolicy", json!({"repositoryName": "team/app"})),
        ("DeletePremiumRepository", json!({"repositoryName": "team/app"})),
        ("DeleteRepository", json!({"repositoryName": "team/app"})),
        (
            "SetRepositoryPolicy",
            json!({"repositoryName": "team/app", "policyText": "{}"}),
        ),
        (
            "AssociateRepositories",
            json!({
                "repositoryName": "team/app",
                "repositoryType": "FREE",
                "associatedRepositoryName": "team/premium",
                "associatedRepositoryType": "PREMIUM",
            }),
        ),
    ];

    let router = service();
    for (operation, members) in &carriers {
        for (form, registry) in MALFORMED_ACCOUNT_IDS {
            let case = format!("{operation} addressed by a registry id that is {form}");
            let mut request = json!({"registryId": registry});
            for (member, value) in members.as_object().expect("the row's members are an object") {
                request[member] = value.clone();
            }
            let actual = refusal_message_on(&router, operation, request, &case).await;
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            // The delimiters the OTHER voices write around an expression are what this one
            // writes none of.
            assert!(
                !actual.contains("expression '"),
                "case {case:?}: this validation states the expression bare, got {actual:?}"
            );
            assert!(
                !actual.contains("pattern:"),
                "case {case:?}: this validation states no modelled-constraint clause, got \
                 {actual:?}"
            );
        }
    }
}

/// The repository-naming rules this service reads a name against itself, as the clause states
/// them: the modelled `@length` floor, and the naming grammar without the anchors that make
/// its match total (`smithy_query(query="shape", shape="RepositoryName")` — `@length(2..205)`
/// and the grammar below).
const REPOSITORY_NAME_FLOOR_RULE: &str = "must have length greater than or equal to 2";

/// RULE: a repository NAME is validated as a repository name whatever member of whatever
/// operation carried it, so the clause names the one parameter that validation reads — the
/// singular `repositoryName` — and never the wire member the value arrived on.
///
/// The rows differ along what the rule generalises over: which member carried the name (a
/// parameter of the request's own, the far end of an association, an entry of a name list),
/// which operation took it, and which of the two rules that validation reads a name against
/// the value broke (the length floor, the naming grammar).
#[tokio::test]
async fn a_repository_name_is_stated_at_the_name_parameter_whatever_member_carried_it() {
    let grammar_rule = format!(
        "must satisfy regular expression '{}'",
        stated_expression(REPOSITORY_NAME_PATTERN)
    );
    // A name under the floor, and a name whose runs are separated by a pair of periods the
    // grammar does not admit.
    let under_the_floor = "a";
    let doubled_period = "team..app";

    // (case, operation, request, the rule the clause states)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "the far end of an association under the floor",
            "AssociateRepositories",
            json!({
                "repositoryName": "team/app",
                "repositoryType": "FREE",
                "associatedRepositoryName": under_the_floor,
                "associatedRepositoryType": "PREMIUM",
            }),
            REPOSITORY_NAME_FLOOR_RULE.to_string(),
        ),
        (
            "the far end of an association outside the grammar",
            "AssociateRepositories",
            json!({
                "repositoryName": "team/app",
                "repositoryType": "FREE",
                "associatedRepositoryName": doubled_period,
                "associatedRepositoryType": "PREMIUM",
            }),
            grammar_rule.clone(),
        ),
        (
            "the far end of a disassociation under the floor",
            "DisassociateRepositories",
            json!({
                "repositoryName": "team/app",
                "repositoryType": "FREE",
                "associatedRepositoryName": under_the_floor,
                "associatedRepositoryType": "PREMIUM",
            }),
            REPOSITORY_NAME_FLOOR_RULE.to_string(),
        ),
        (
            "the far end of a disassociation outside the grammar",
            "DisassociateRepositories",
            json!({
                "repositoryName": "team/app",
                "repositoryType": "FREE",
                "associatedRepositoryName": doubled_period,
                "associatedRepositoryType": "PREMIUM",
            }),
            grammar_rule.clone(),
        ),
        (
            "the near end of an association under the floor",
            "AssociateRepositories",
            json!({
                "repositoryName": under_the_floor,
                "repositoryType": "FREE",
                "associatedRepositoryName": "team/premium",
                "associatedRepositoryType": "PREMIUM",
            }),
            REPOSITORY_NAME_FLOOR_RULE.to_string(),
        ),
        (
            "a parameter of a writer's own under the floor",
            "CreateRepository",
            json!({"repositoryName": under_the_floor}),
            REPOSITORY_NAME_FLOOR_RULE.to_string(),
        ),
        (
            "an entry of a reader's name list outside the grammar",
            "DescribeRepositories",
            json!({"repositoryNames": [doubled_period]}),
            grammar_rule.clone(),
        ),
    ];

    for (case, operation, request, rule) in rows {
        let actual = refusal_message(operation, request, case).await;
        let expected = clause("repositoryName", &rule);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        // The wire member a name arrived on is no parameter of this validation's.
        assert!(
            !actual.contains("associatedRepositoryName"),
            "case {case:?}: the clause names the parameter the name is validated as, got \
             {actual:?}"
        );
    }
}

#[tokio::test]
async fn how_the_expression_is_stated_does_not_change_which_names_are_admitted() {
    let router = service();

    // The forms the modelled naming grammar admits, differing along the separator between
    // two runs and along how many namespacing slashes the name carries
    // (`smithy_query(query="shape", shape="RepositoryName")`).
    let admitted = [
        ("the shortest run", "ab"),
        ("a dot separator", "a.b"),
        ("an underscore separator", "a_b"),
        ("a double underscore separator", "a__b"),
        ("a run of hyphens", "a--b"),
        ("one namespacing slash", "team/app"),
        ("two namespacing slashes", "team/sub/app"),
        ("every separator form at once", "a1/b2.c3_d4__e5--f6"),
    ];
    for (case, name) in admitted {
        let created = call(&router, "CreateRepository", json!({"repositoryName": name})).await;
        assert_eq!(
            created.0, 200,
            "case {case:?}: expected the modelled pattern to admit {name:?}, got {} with {}",
            created.0, created.1
        );
        let (status, listed) = call(
            &router,
            "DescribeRepositories",
            json!({"repositoryNames": [name]}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the created repository to be readable, got {status} \
             with {listed}"
        );
        let read_back: Vec<&str> = listed["repositories"]
            .as_array()
            .map(|repositories| {
                repositories
                    .iter()
                    .filter_map(|repository| repository["repositoryName"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            read_back,
            vec![name],
            "case {case:?}: expected {name:?} to read back, got {listed}"
        );
    }

    // The ways a name falls outside that grammar: a character no run admits, a separator
    // with no run beside it, and a separator form the grammar does not carry. Each one
    // keeps being refused with the pattern clause, which is what says the rendering changed
    // the MESSAGE and not the check.
    let outside = [
        ("an upper-case letter", "UPPER"),
        ("a character outside the runs", "invalid_name!!probe"),
        ("a leading separator", "-lead"),
        ("a trailing separator", "trail-"),
        ("two dots between runs", "a..b"),
        ("an empty namespace segment", "team//app"),
    ];
    for (case, name) in outside {
        let actual = refusal_message("CreateRepository", json!({"repositoryName": name}), case).await;
        let expected = clause(
            "repositoryName",
            &pattern_requirement(REPOSITORY_NAME_PATTERN, PatternVoice::Name),
        );
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {name:?} to stay refused as {expected:?}, got {actual:?}"
        );
    }
}

/// The `@length` bounds this model declares on the collection MEMBERS the next test drives.
/// Written out rather than read from the service, so a later edit to a bound fails this suite
/// instead of passing it. Source: `smithy_query(query="shape", shape="ImageIdentifierList,\
/// TagList,MarketplaceProductIdList,RepositoryNameList")`.
const IMAGE_IDS_MAX: usize = 100;
const IMAGE_IDS_MIN: usize = 1;
const TAGS_MAX: usize = 200;
const MARKETPLACE_PRODUCTS_MIN: usize = 1;
const REPOSITORY_NAMES_MAX: usize = 100;
const REPOSITORY_NAMES_MIN: usize = 1;

/// The requirement a clause states for how many entries a collection may carry: a MEMBER rule,
/// the way every other modelled bound of a member is stated.
fn entry_count_rule(bound: &str, limit: usize) -> String {
    format!("Member must have length {bound} than or equal to {limit}")
}

/// RULE: the bound on how many entries a collection may carry is a requirement of the MEMBER
/// the request carried the collection at, so the clause names that member by the WIRE name the
/// request used and states the requirement as a member rule — except for the collections whose
/// entry COUNT this service polices in its own code, which it publishes under the name of the
/// list they carry and states in sentences of its own (`src/service.rs`,
/// `ENTRY_COUNTS_PUBLISHED_AS`;
/// [`the_repository_name_lists_entry_count_is_stated_at_the_published_list_name`] drives that
/// one over both of its bounds).
///
/// The rows span what the rule generalises over: which member carried the list, which of the
/// two bounds the request broke, which operation took it, and whether the member is a list of
/// structures, of tags, or of strings.
#[tokio::test]
async fn a_collections_entry_count_is_stated_at_the_member_that_carried_it() {
    let image_ids = |count: usize| -> Vec<Value> {
        (0..count)
            .map(|at| json!({"imageTag": format!("v{at}")}))
            .collect()
    };
    let tag_list = |count: usize| -> Vec<Value> {
        (0..count)
            .map(|at| json!({"Key": format!("k{at}"), "Value": "v"}))
            .collect()
    };

    // (case, operation, request, the member the clause names, the requirement it states).
    let cases: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "a list of structures past its ceiling",
            "BatchDeleteImage",
            json!({"repositoryName": "probe", "imageIds": image_ids(IMAGE_IDS_MAX + 1)}),
            "imageIds",
            entry_count_rule("less", IMAGE_IDS_MAX),
        ),
        (
            "the same list, empty, under its floor",
            "BatchDeleteImage",
            json!({"repositoryName": "probe", "imageIds": []}),
            "imageIds",
            entry_count_rule("greater", IMAGE_IDS_MIN),
        ),
        (
            "the same member on another operation",
            "DescribeImages",
            json!({"repositoryName": "probe", "imageIds": image_ids(IMAGE_IDS_MAX + 1)}),
            "imageIds",
            entry_count_rule("less", IMAGE_IDS_MAX),
        ),
        (
            "a list of tags past its ceiling on a create",
            "CreateRepository",
            json!({"repositoryName": "probe-tags", "tags": tag_list(TAGS_MAX + 1)}),
            "tags",
            entry_count_rule("less", TAGS_MAX),
        ),
        (
            "the same list of tags on the tagging write",
            "TagResource",
            json!({
                "resourceArn": "arn:aws:ecr-public::000000000000:repository/probe",
                "tags": tag_list(TAGS_MAX + 1),
            }),
            "tags",
            entry_count_rule("less", TAGS_MAX),
        ),
        (
            "a list of strings under its floor",
            "CreatePremiumRepository",
            json!({"repositoryName": "probe-premium", "marketplaceProducts": []}),
            "marketplaceProducts",
            entry_count_rule("greater", MARKETPLACE_PRODUCTS_MIN),
        ),
    ];

    for (case, operation, request, member, requirement) in cases {
        let actual = refusal_message(operation, request, case).await;
        let expected = clause(member, &requirement);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// The name this service publishes the repository-name list's ceiling at: the list shape
/// `DescribeRepositories$repositoryNames` targets (`smithy_query(query="operation",
/// operation="DescribeRepositories,DescribePremiumRepositories")` — `RepositoryNameList`,
/// `@length(1..100)`, on both readers that take the member).
const PUBLISHED_NAME_LIST: &str = "RepositoryNameList";

/// `count` well-formed, distinct repository names.
fn repository_names(count: usize) -> Vec<Value> {
    (0..count).map(|at| json!(format!("probe-{at}"))).collect()
}

/// RULE: how many entries the repository-name list carries is policed by this service's own
/// code, which states both of that member's bounds at the name the service publishes the list
/// under, in sentences of its own with no leading `Member` and with neither the names nor their
/// count echoed back: a list past the ceiling fails `Must have length less than or equal to
/// <max>`, and a list carrying nothing at all fails `Must not be empty`, which is what a floor
/// of one entry requires. Wherever the member is carried; a list AT the ceiling is inside it
/// and is read.
///
/// The rows differ along what the rule generalises over: which bound the list broke, by how
/// much it passes the ceiling, which operation carried it, and the boundary itself.
#[tokio::test]
async fn the_repository_name_lists_entry_count_is_stated_at_the_published_list_name() {
    let ceiling = clause(
        PUBLISHED_NAME_LIST,
        &format!("Must have length less than or equal to {REPOSITORY_NAMES_MAX}"),
    );

    // (case, operation, the request)
    let past_the_ceiling: Vec<(&str, &str, Value)> = vec![
        (
            "one name past the ceiling",
            "DescribeRepositories",
            json!({"repositoryNames": repository_names(REPOSITORY_NAMES_MAX + 1)}),
        ),
        (
            "far past the ceiling",
            "DescribeRepositories",
            json!({"repositoryNames": repository_names(REPOSITORY_NAMES_MAX * 3)}),
        ),
        (
            "the same member on the premium reader",
            "DescribePremiumRepositories",
            json!({"repositoryNames": repository_names(REPOSITORY_NAMES_MAX + 1)}),
        ),
    ];
    for (case, operation, request) in past_the_ceiling {
        let actual = refusal_message(operation, request, case).await;
        assert_eq!(
            actual, ceiling,
            "case {case:?}: expected {ceiling:?}, got {actual:?}"
        );
    }

    // The other bound of the same member: a list that carries nothing is under a floor of one
    // entry, and the same code states that as the emptiness it is — at the same published
    // name, and with the modelled floor nowhere in the sentence.
    let empty = clause(PUBLISHED_NAME_LIST, "Must not be empty");
    let carrying_nothing: Vec<(&str, &str, Value)> = vec![
        (
            "an empty name list on the free reader",
            "DescribeRepositories",
            json!({"repositoryNames": []}),
        ),
        (
            "an empty name list on the premium reader",
            "DescribePremiumRepositories",
            json!({"repositoryNames": []}),
        ),
        (
            "an empty name list beside a registry the request named",
            "DescribeRepositories",
            json!({"registryId": "123456789012", "repositoryNames": []}),
        ),
    ];
    for (case, operation, request) in carrying_nothing {
        let actual = refusal_message(operation, request, case).await;
        assert_eq!(
            actual, empty,
            "case {case:?}: expected {empty:?}, got {actual:?}"
        );
        assert!(
            !actual.contains(&REPOSITORY_NAMES_MIN.to_string()),
            "case {case:?}: the emptiness is stated as itself, not as the modelled floor, \
             got {actual:?}"
        );
    }

    // The boundary: a list of exactly the ceiling is inside the bound, so it is READ — the
    // names are resolved and the first one no repository answers to is reported, which is a
    // refusal about the repository and not about the list's length.
    let router = service();
    let (status, parsed) = call(
        &router,
        "DescribeRepositories",
        json!({"repositoryNames": repository_names(REPOSITORY_NAMES_MAX)}),
    )
    .await;
    let message = parsed["message"].as_str().unwrap_or_default().to_string();
    assert!(
        !message.contains("length less than or equal to"),
        "case \"a list of exactly the ceiling\": the list is inside the bound, so it must not \
         be refused for its length, got {status} with {parsed}"
    );
    assert!(
        parsed["__type"]
            .as_str()
            .unwrap_or_default()
            .contains("RepositoryNotFoundException"),
        "case \"a list of exactly the ceiling\": the names must be resolved, got {status} with \
         {parsed}"
    );
}
