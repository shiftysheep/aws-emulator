// SPDX-License-Identifier: CC0-1.0

//! Where IAM states a constraint one of a LIST input's ELEMENTS broke, end to end over the
//! awsQuery wire.
//!
//! RULE under test: a constraint broken by a SCALAR ELEMENT of a list input member is stated
//! ONCE at the LIST member — `Value at '<the list member>' failed to satisfy constraint:
//! Member must satisfy constraint: [ … ]`, with no position, no `member` step and no value —
//! and what is nested there is the element shape's WHOLE declared constraint set, every
//! requirement an element has to satisfy rather than the one this element missed. Four
//! consequences the rows below read back:
//!
//! 1. which constraint the element broke does not change the clause: a value past the
//!    element's `@length` maximum, one under its minimum and one outside its `@pattern` or
//!    its enumerated set are all stated with the same set;
//! 2. neither does WHICH element broke it: the position is not in the clause, and two
//!    offending elements of one list are ONE validation error;
//! 3. the set carries the constraints the value SATISFIED as well, so it cannot be read off
//!    the failure — it is read off the model;
//! 4. a `@pattern` inside the set is quoted as AWS publishes one for a member, without the
//!    pair of anchors the model writes around a whole-value expression, and an enumerated set
//!    is stated in the order IAM publishes for that enum;
//! 5. the set ENDS with the requirement that an element be present — none of this model's lists
//!    is declared `@sparse` — except for the element shapes AWS is recorded publishing a set of
//!    its own for, whose set ends with the element shape's own constraints
//!    (`src/service/element_clauses.rs` carries which).
//!
//! What this rule does NOT cover, and the suites that own those: a constraint on the LIST
//! ITSELF (its own `@length`) keeps its own clause at that member, which the last suite here
//! reads back beside the grouped one; a value reached inside a STRUCTURE element keeps a
//! clause about itself at its own member path
//! (`tests/all/nested_member_clause_wording.rs`, `tests/all/nested_pattern_clause_wording.rs`);
//! and the members of an input ITSELF are `tests/all/validation_error_clauses.rs`'s.
//!
//! The rows differ along what the rule generalises over: which list member carries the
//! elements and which operation takes it (a tag-key list on three untagging writes, a
//! namespace list on a read, a thumbprint list on an update, an action-name list on a
//! simulation, a client-id list on a create, an entity filter on an authorization-details
//! read, and two lists reached INSIDE another collection — a policy parameter's values on a
//! delegation-request file and a level's service control policies on a simulation), which
//! constraint class the element broke, how many elements broke one, and which
//! position they arrived at. Every set a row states comes from the model
//! (`smithy_query(query="shape",
//! shape="tagKeyListType,serviceNamespaceListType,thumbprintListType,ActionNameListType,clientIDListType,entityListType,policyParameterValuesListType,policyDocumentType")`,
//! each of which reports its member's target and that member's constraints).
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, `Message`) rather than a handler called directly.
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and every suite in this
//! crate shares.

use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The ONE code this service answers every refusal of a request's input under, written out
/// rather than read from the implementation: what this suite pins is the code a client
/// branches on.
const VALUE_REFUSAL_CODE: &str = "ValidationError";

/// An identity policy with a single statement, for the rows that have to carry one.
const POLICY_DOCUMENT: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#;

/// The requirement an element of a list that is not `@sparse` carries: it has to be there.
/// None of this model's lists is declared `@sparse`, so every set below ends with it.
pub(crate) const PRESENT_ELEMENT: &str = "Member must not be null";

/// `tagKeyType`'s whole declared set, as a clause stated at a tag-key list nests it: length
/// 1..128 and the published character class, with the anchors the model writes around that
/// expression dropped.
pub(crate) const TAG_KEY_ELEMENT_SET: [&str; 4] = [
    "Member must have length less than or equal to 128",
    "Member must have length greater than or equal to 1",
    r"Member must satisfy regular expression pattern: [\p{L}\p{Z}\p{N}_.:/=+\-@]+",
    PRESENT_ELEMENT,
];

/// `serviceNamespaceType`'s whole declared set: length 1..64 and its own character class.
pub(crate) const SERVICE_NAMESPACE_ELEMENT_SET: [&str; 4] = [
    "Member must have length less than or equal to 64",
    "Member must have length greater than or equal to 1",
    r"Member must satisfy regular expression pattern: [\w-]*",
    PRESENT_ELEMENT,
];

/// `thumbprintType`'s whole declared set: one fixed width, stated as both bounds, and no
/// `@pattern` at all — so the set is what that shape declares and nothing invented beside it.
pub(crate) const THUMBPRINT_ELEMENT_SET: [&str; 3] = [
    "Member must have length less than or equal to 40",
    "Member must have length greater than or equal to 40",
    PRESENT_ELEMENT,
];

/// `ActionNameType`'s whole declared set: length 3..128, and no `@pattern`.
pub(crate) const ACTION_NAME_ELEMENT_SET: [&str; 3] = [
    "Member must have length less than or equal to 128",
    "Member must have length greater than or equal to 3",
    PRESENT_ELEMENT,
];

/// `clientIDType`'s whole declared set: length 1..255, and no `@pattern`.
const CLIENT_ID_ELEMENT_SET: [&str; 3] = [
    "Member must have length less than or equal to 255",
    "Member must have length greater than or equal to 1",
    PRESENT_ELEMENT,
];

/// The `EntityType` enum's whole declared set, as a clause stated at an entity filter nests it:
/// the admissible values, and nothing else — that shape declares no length and no
/// pattern. The order is the one IAM publishes for that enum, which is not the model's
/// declaration order (`src/service/refusal_clauses.rs` carries the published orders, and this
/// is one of them); the order belongs to the ENUM, so it is the same wherever the set is stated
/// (`tests/all/enum_refusal_wording.rs` reads it back at a member of an input itself).
const ENTITY_FILTER_ELEMENT_SET: [&str; 2] = [
    "Member must satisfy enum value set: [LocalManagedPolicy, User, AWSManagedPolicy, Role, \
     Group]",
    PRESENT_ELEMENT,
];

/// `policyParameterValueType`'s whole declared set, as a clause stated at the `Values` of a
/// delegation permission's policy parameter nests it: one character class, quoted without the
/// pair of anchors the model writes around it, and nothing else — that shape declares no length
/// (`smithy_query(query="shape", shape="policyParameterValuesListType")`).
///
/// The set ENDS there: AWS's recorded refusal of such a list states the element shape's own
/// constraints and nothing after them, so the presence requirement the sets above end with is
/// absent. Which element shapes are published that way is `src/service/element_clauses.rs`'s
/// table.
const POLICY_PARAMETER_VALUE_ELEMENT_SET: [&str; 1] =
    ["Member must satisfy regular expression pattern: [ -~]+"];

/// `policyDocumentType`'s whole declared set, as a clause stated at a list of policy documents
/// nests it: the two published length bounds and the class AWS publishes for a document — the
/// printable ASCII range and the printable half of Latin-1, the control band between them left
/// out (`smithy_query(query="shape", shape="policyDocumentType")` declares one collapsed
/// range). The presence requirement is absent here for the same recorded reason.
const POLICY_DOCUMENT_ELEMENT_SET: [&str; 3] = [
    "Member must have length less than or equal to 131072",
    "Member must have length greater than or equal to 1",
    r"Member must satisfy regular expression pattern: [\u0009\u000A\u000D\u0020-\u007E\u00A1-\u00FF]+",
];

/// The whole message a refusal of one of a collection's elements carries: AWS's envelope over
/// the one clause, stated at `member`, nesting `requirements`.
///
/// Written out here rather than read from the implementation — what this suite pins is the
/// message AWS answers, so a reworded implementation has to fail here rather than agree with
/// itself. Shared with the two nested-clause suites, so the set of one member is spelled once
/// across this crate.
pub(crate) fn element_set_message(member: &str, requirements: &[&str]) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must satisfy constraint: [{}]",
        requirements.join(", ")
    )
}

/// One row: the call to make, the whole message its refusal must carry, and the values the
/// request carried that the refusal must not echo.
struct ElementCase {
    case: &'static str,
    action: &'static str,
    params: Vec<(String, String)>,
    expected: String,
    unechoed: Vec<String>,
}

/// The `TagKeys.member.N` parameters for a key list given as literals, after `leading`.
fn key_params(leading: Vec<(String, String)>, keys: &[&str]) -> Vec<(String, String)> {
    let mut params = leading;
    for (index, key) in keys.iter().enumerate() {
        params.push(param(&format!("TagKeys.member.{}", index + 1), key));
    }
    params
}

/// The rows: one list member per family, broken in each way its element shape can be broken.
fn element_cases() -> Vec<ElementCase> {
    let role_arn = format!("arn:aws:iam::{}:role/a-role-not-held", account_id());
    let provider_arn = format!(
        "arn:aws:iam::{}:oidc-provider/example.com/not-held",
        account_id()
    );
    let over_long_key = "k".repeat(129);
    let over_long_namespace = "n".repeat(65);
    let over_long_client_id = "c".repeat(256);

    vec![
        // A tag-key list, broken each of the three ways `tagKeyType` can be broken, on three
        // operations and at three positions: one clause, the same one, every time.
        ElementCase {
            case: "a key past the published length, alone in the list",
            action: "UntagUser",
            params: key_params(vec![param("UserName", "a-user")], &[&over_long_key]),
            expected: element_set_message("tagKeys", &TAG_KEY_ELEMENT_SET),
            unechoed: vec![over_long_key.clone()],
        },
        ElementCase {
            case: "an empty key, under the published minimum, second in the list",
            action: "UntagRole",
            params: key_params(vec![param("RoleName", "a-role")], &["team", ""]),
            expected: element_set_message("tagKeys", &TAG_KEY_ELEMENT_SET),
            unechoed: Vec::new(),
        },
        ElementCase {
            case: "a key outside the published alphabet, third in the list",
            action: "UntagInstanceProfile",
            params: key_params(
                vec![param("InstanceProfileName", "a-profile")],
                &["team", "env", "no*stars"],
            ),
            expected: element_set_message("tagKeys", &TAG_KEY_ELEMENT_SET),
            unechoed: vec!["no*stars".to_string()],
        },
        // TWO offending keys, each breaking a DIFFERENT requirement of the same element
        // shape: still one validation error about one member.
        ElementCase {
            case: "two keys breaking two requirements of the same element shape",
            action: "UntagPolicy",
            params: key_params(
                vec![param(
                    "PolicyArn",
                    &format!("arn:aws:iam::{}:policy/a-policy-not-held", account_id()),
                )],
                &[&over_long_key, "no%percent"],
            ),
            expected: element_set_message("tagKeys", &TAG_KEY_ELEMENT_SET),
            unechoed: vec![over_long_key, "no%percent".to_string()],
        },
        // A namespace list on a READ, so the rule is not about tagging: both the bound and
        // the alphabet.
        ElementCase {
            case: "a namespace past the published length",
            action: "ListPoliciesGrantingServiceAccess",
            params: vec![
                param("Arn", &role_arn),
                param("ServiceNamespaces.member.1", &over_long_namespace),
            ],
            expected: element_set_message("serviceNamespaces", &SERVICE_NAMESPACE_ELEMENT_SET),
            unechoed: vec![over_long_namespace],
        },
        ElementCase {
            case: "a namespace outside the published alphabet, second in the list",
            action: "ListPoliciesGrantingServiceAccess",
            params: vec![
                param("Arn", &role_arn),
                param("ServiceNamespaces.member.1", "s3"),
                param("ServiceNamespaces.member.2", "not a namespace"),
            ],
            expected: element_set_message("serviceNamespaces", &SERVICE_NAMESPACE_ELEMENT_SET),
            unechoed: vec!["not a namespace".to_string()],
        },
        // A fixed-width element shape, broken at each end of the one bound it declares.
        ElementCase {
            case: "a thumbprint under the published width",
            action: "UpdateOpenIDConnectProviderThumbprint",
            params: vec![
                param("OpenIDConnectProviderArn", &provider_arn),
                param("ThumbprintList.member.1", &"a".repeat(39)),
            ],
            expected: element_set_message("thumbprintList", &THUMBPRINT_ELEMENT_SET),
            unechoed: vec!["a".repeat(39)],
        },
        ElementCase {
            case: "a thumbprint past the published width",
            action: "UpdateOpenIDConnectProviderThumbprint",
            params: vec![
                param("OpenIDConnectProviderArn", &provider_arn),
                param("ThumbprintList.member.1", &"a".repeat(41)),
            ],
            expected: element_set_message("thumbprintList", &THUMBPRINT_ELEMENT_SET),
            unechoed: vec!["a".repeat(41)],
        },
        // A list on a simulation, under its element's published minimum.
        ElementCase {
            case: "a simulated action name under the published length",
            action: "SimulateCustomPolicy",
            params: vec![
                param("PolicyInputList.member.1", POLICY_DOCUMENT),
                param("ActionNames.member.1", "qz"),
            ],
            expected: element_set_message("actionNames", &ACTION_NAME_ELEMENT_SET),
            unechoed: vec!["qz".to_string()],
        },
        // A list on a CREATE, past its element's published length.
        ElementCase {
            case: "a client id past the published length",
            action: "CreateOpenIDConnectProvider",
            params: vec![
                param("Url", "https://example.com"),
                param("ClientIDList.member.1", &over_long_client_id),
                param("ThumbprintList.member.1", &"a".repeat(40)),
            ],
            expected: element_set_message("clientIDList", &CLIENT_ID_ELEMENT_SET),
            unechoed: vec![over_long_client_id],
        },
        // An element shape whose only constraint is an enumerated SET, which the clause
        // nests exactly as it nests a bound or an expression.
        ElementCase {
            case: "an entity filter outside the admissible set",
            action: "GetAccountAuthorizationDetails",
            params: vec![param("Filter.member.1", "NotAnEntityType")],
            expected: element_set_message("filter", &ENTITY_FILTER_ELEMENT_SET),
            unechoed: vec!["NotAnEntityType".to_string()],
        },
        // A list reached INSIDE another collection, whose published set ends with the element
        // shape's own constraints: the clause is stated at the nested list member, naming the
        // position its CARRIER arrived at and no position of its own.
        ElementCase {
            case: "a policy parameter value outside the published alphabet",
            action: "CreateDelegationRequest",
            params: vec![
                param("Description", "a delegation"),
                param(
                    "Permissions.PolicyTemplateArn",
                    "arn:aws:iam::aws:policy/ReadOnlyAccess",
                ),
                param("Permissions.Parameters.member.1.Name", "scope"),
                param(
                    "Permissions.Parameters.member.1.Values.member.1",
                    "off\u{00FF}alphabet",
                ),
                param("RequestorWorkflowId", "workflow-1"),
                param("NotificationChannel", "a.channel"),
                param("SessionDuration", "3600"),
            ],
            expected: element_set_message(
                "permissions.parameters.1.member.values",
                &POLICY_PARAMETER_VALUE_ELEMENT_SET,
            ),
            unechoed: vec!["off\u{00FF}alphabet".to_string()],
        },
        // The other list whose published set ends that way, nested in a simulation's ordered
        // organization policies: the class AWS publishes for a document rather than the
        // collapsed range the model declares.
        ElementCase {
            case: "a service control policy document outside the published class",
            action: "SimulateCustomPolicy",
            params: vec![
                param("PolicyInputList.member.1", POLICY_DOCUMENT),
                param("ActionNames.member.1", "s3:GetObject"),
                param(
                    "OrderedOrganizationPolicyInputList.member.1.ServiceControlPolicyInputList.member.1",
                    "{\"Statement\":[]}\u{0001}",
                ),
            ],
            expected: element_set_message(
                "orderedOrganizationPolicyInputList.1.member.serviceControlPolicyInputList",
                &POLICY_DOCUMENT_ELEMENT_SET,
            ),
            unechoed: Vec::new(),
        },
    ]
}

/// RULE: a constraint broken by a scalar element of a list input is refused 400 under the one
/// input code, with ONE clause stated at the list member over the element shape's whole
/// declared set and nothing of the value.
#[tokio::test]
async fn a_broken_element_constraint_is_stated_at_the_list_member_over_the_whole_set() {
    let router = router();
    for ElementCase {
        case,
        action,
        params,
        expected,
        unechoed,
    } in element_cases()
    {
        let (status, body) = call(&router, action, &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, VALUE_REFUSAL_CODE,
            "case {case:?}: expected the code {VALUE_REFUSAL_CODE:?}, got {code:?}: {body}"
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        for value in unechoed {
            assert!(
                !body.contains(&value),
                "case {case:?}: the clause states no value, so the refusal must not echo \
                 {value:?}, got {body}"
            );
        }
        assert!(
            !stated_member(case, &message).ends_with(".member"),
            "case {case:?}: the clause names the list member and no element position, got \
             {message:?}"
        );
    }
}

/// The member path `message` states, which a clause writes between `at '` and the quote that
/// closes it.
fn stated_member<'a>(case: &str, message: &'a str) -> &'a str {
    message
        .split_once(" at '")
        .and_then(|(_, rest)| rest.split_once('\''))
        .map(|(member, _)| member)
        .unwrap_or_else(|| panic!("case {case:?}: expected a clause naming a member, got {message:?}"))
}

/// RULE: the grouping is about a constraint the ELEMENTS break, so a constraint the LIST
/// ITSELF breaks keeps its own clause at that same member — the requirement the list declares,
/// not the set its elements have to satisfy.
#[tokio::test]
async fn a_constraint_the_list_itself_breaks_keeps_its_own_clause() {
    let router = router();
    // `tagKeyListType` is length 0..50 (`smithy_query(query="shape",
    // shape="tagKeyListType")`), so 51 well-formed keys break the list's own bound and no
    // element's.
    let keys: Vec<String> = (0..51).map(|index| format!("key-{index:02}")).collect();
    let named: Vec<&str> = keys.iter().map(String::as_str).collect();
    let params = key_params(vec![param("UserName", "a-user")], &named);
    let (status, body) = call(&router, "UntagUser", &borrowed(&params)).await;
    assert_eq!(status, 400, "expected HTTP 400, got {status}: {body}");
    let message = element(&body, "Message");
    assert_eq!(
        message,
        "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member \
         must have length less than or equal to 50",
        "expected the list's own bound to be stated, got {message:?}"
    );
}

/// RULE (control): the clause is about the FORM of an element, so a list whose elements are
/// all inside their published form reaches the handler — the refusal is not a blanket refusal
/// of the member.
#[tokio::test]
async fn a_list_whose_elements_are_inside_their_published_form_reaches_the_handler() {
    let router = router();

    // Keys spanning the published class, at both published length bounds, on a user the
    // account does not hold: the request passed the input walk, so what answers is the
    // modelled absence.
    let params = key_params(
        vec![param("UserName", "a-user-not-held")],
        &["k", &"k".repeat(128), "Cost Center_1.2:3/4=5+6-7@8"],
    );
    let (status, body) = call(&router, "UntagUser", &borrowed(&params)).await;
    assert_eq!(
        status, 404,
        "expected the absent user to be reported, got {status}: {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, "NoSuchEntity",
        "expected the modelled absence code, got {code:?}: {body}"
    );

    // ...and the same for a namespace list whose elements are inside their own published
    // form, including one AT the published maximum length: what answers such a request is
    // the handler's own reading of the namespaces rather than a clause about the input.
    let role_arn = format!("arn:aws:iam::{}:role/a-role-not-held", account_id());
    let (status, body) = call(
        &router,
        "ListPoliciesGrantingServiceAccess",
        &[
            ("Arn", role_arn.as_str()),
            ("ServiceNamespaces.member.1", "s3"),
            ("ServiceNamespaces.member.2", &"s".repeat(64)),
        ],
    )
    .await;
    let code = error_code(&body);
    assert_ne!(
        code, VALUE_REFUSAL_CODE,
        "a namespace list inside its published form must reach the handler, got {status}: \
         {body}"
    );
    assert!(
        !element(&body, "Message").contains("failed to satisfy constraint"),
        "a namespace list inside its published form must carry no constraint clause, got \
         {status}: {body}"
    );
}
