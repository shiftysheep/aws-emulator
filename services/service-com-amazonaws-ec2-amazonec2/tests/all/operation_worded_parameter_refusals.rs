// SPDX-License-Identifier: CC0-1.0

//! The refusals a request parameter earns carry the code and the sentence the OPERATION the
//! request named defines for that fault class, driven over the wire the service actually speaks
//! (`ec2Query`, through the crate's shared [`super::ec2_query`] harness).
//!
//! The rules under test:
//!
//! 1. A `MaxResults` outside the range an operation's own member publishes is refused with THAT
//!    operation's recorded code and sentence, on either side of the range and whatever the value
//!    is — the variable parts coming from the request (the value as sent) and from the model (the
//!    bound the member's own `@range` publishes) — never with one canned pagination body shared
//!    across the API. Each published bound itself is SERVED, so every refusal below is about the
//!    bound rather than about naming a page size at all.
//! 2. A value outside the FORM an id type publishes is refused with that resource's own
//!    `Invalid<Kind>.Malformed` code and the sentence AWS words for it, keyed on the MEMBER the
//!    request carried it under rather than on the operation — so every operation of this model
//!    that names a flex cost allocation policy association by id refuses an unreadable one the
//!    same way — while a well-formed id the account holds no association for is the `.NotFound`
//!    half of that pair. The rows differ along what makes a value no id of this kind: another
//!    resource's prefix, hexadecimal in the wrong case, a digit too few or too many, a value that
//!    is no id at all, and the prefix on its own.
//! 3. The read of those associations answers them from the store: what the associate call wrote,
//!    narrowed by the ids and each documented filter, paged by `MaxResults` and resumed by the
//!    token it answers.
//!
//! The sentences are spelled out here as literals rather than read from `ec2::state`: a suite
//! that imported the service's own constant would pass by agreeing with itself.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message, indexed};
use super::wire::{Param, child_text, document, param, set_items};

/// The Region every call here is signed for. None of these refusals is Region-scoped; the Region
/// only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// EC2's code for a request member whose value the service cannot use.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's generic code for a request it will not serve, which two of the reads below answer for a
/// page size outside their own range.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The `.Malformed` / `.NotFound` pair EC2 answers for a flex cost allocation policy association
/// id: one for a value that is no id of this kind, the other for an id naming no association.
const INVALID_ASSOCIATION_ID_MALFORMED: &str = "InvalidAssociationID.Malformed";
const INVALID_ASSOCIATION_ID_NOT_FOUND: &str = "InvalidAssociationID.NotFound";

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn op(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// The refusal `action` answers for `params`, asserted to be HTTP 400 `code` carrying exactly
/// `message`.
async fn assert_refusal(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
    code: &str,
    message: &str,
) {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
    );
    let answered_code = error_code(&body);
    assert_eq!(
        answered_code, code,
        "case {case:?}: expected the code {code:?} from {action}, got {answered_code:?} in {body}"
    );
    let answered = error_message(&body);
    assert_eq!(
        answered, message,
        "case {case:?}: expected the message {message:?} from {action}, got {answered:?}"
    );
}

/// How one paged read words its own page-size refusal: the code it answers, and the sentence for
/// the value the request sent against the bound that read states.
struct PageSizeRefusal {
    /// The code EC2 answers for a page size on this side of the range.
    code: &'static str,
    /// The sentence, from `(the value the request sent, the bound this read states)`.
    sentence: fn(i64, i64) -> String,
}

/// One paged read's own window and its two refusals.
struct PagedRead {
    /// The ec2Query action.
    action: &'static str,
    /// The smallest page this read SERVES, and the bound its floor refusal states.
    floor: (i64, i64),
    /// The largest page it serves, which is also the bound its ceiling refusal states.
    ceiling: i64,
    /// What a page size below the floor earns.
    below: PageSizeRefusal,
    /// What a page size above the ceiling earns.
    above: PageSizeRefusal,
}

/// The reads under test, each with the window its own `MaxResults` member publishes
/// (`smithy_query(query="operation",operation="<Action>")`) and the words its caller recorded.
///
/// Three different operations, three different pairs of codes and three different sentences —
/// which is the rule: the refusal belongs to the operation, not to the fault class.
fn paged_reads() -> Vec<PagedRead> {
    vec![
        // `DescribeEgressOnlyInternetGatewaysMaxResults`, `@range` 5..255. The core parameter
        // validator names the member in the lowerCamel the wire spells it, writes the value in
        // unspaced parentheses and states the bound exclusively on either end.
        PagedRead {
            action: "DescribeEgressOnlyInternetGateways",
            floor: (5, 5),
            ceiling: 255,
            below: PageSizeRefusal {
                code: INVALID_PARAMETER_VALUE,
                sentence: |value, bound| {
                    format!(
                        "Value ({value}) for parameter maxResults is invalid. Expecting a value \
                         greater than {bound}."
                    )
                },
            },
            above: PageSizeRefusal {
                code: INVALID_PARAMETER_VALUE,
                sentence: |value, bound| {
                    format!(
                        "Value ({value}) for parameter maxResults is invalid. Expecting a value \
                         less than {bound}."
                    )
                },
            },
        },
        // `DescribeInstanceCreditSpecificationsMaxResults`, `@range` 5..1000. This read answers
        // EC2's generic invalid-request code and states the WHOLE window it serves, whichever end
        // the value fell outside, with what the caller is to do about it.
        PagedRead {
            action: "DescribeInstanceCreditSpecifications",
            floor: (5, 5),
            ceiling: 1000,
            below: PageSizeRefusal {
                code: INVALID_REQUEST,
                sentence: |value, _| {
                    format!(
                        "The value {value} for the maxResults parameter must be between 5 and \
                         1000. Change the value and try again."
                    )
                },
            },
            above: PageSizeRefusal {
                code: INVALID_REQUEST,
                sentence: |value, _| {
                    format!(
                        "The value {value} for the maxResults parameter must be between 5 and \
                         1000. Change the value and try again."
                    )
                },
            },
        },
        // `DescribeFastSnapshotRestoresMaxResults`, `@range` 0..200: a page of NONE passes the
        // model's own envelope, so the floor this read pages with is the operation's own and it
        // states the RULE such a value broke rather than a bound. Past its ceiling the same read
        // states that bound as a rule the parameter is held to.
        PagedRead {
            action: "DescribeFastSnapshotRestores",
            floor: (1, 1),
            ceiling: 200,
            below: PageSizeRefusal {
                code: "InvalidMaxResults",
                sentence: |value, _| {
                    format!(
                        "Value ({value}) for parameter MaxResults is invalid. Parameter must be a \
                         positive integer."
                    )
                },
            },
            above: PageSizeRefusal {
                code: "InvalidMaxResults",
                sentence: |value, bound| {
                    format!(
                        "Value ({value}) for parameter MaxResults is invalid. Parameter must be \
                         less than or equal to {bound}."
                    )
                },
            },
        },
    ]
}

/// RULE 1: each read refuses a page size outside its own window in its own code and its own
/// words, and serves both bounds of that window.
#[tokio::test]
async fn a_page_size_outside_a_reads_window_is_refused_in_that_reads_own_words() {
    let (router, _engine) = super::ec2_query::emulator();

    for read in paged_reads() {
        let (smallest_served, floor_stated) = read.floor;
        // Every value below the floor is that read's floor refusal, whatever it is: the page just
        // below, a page of none and negative page sizes near and far.
        let below: Vec<i64> = [smallest_served - 1, 0, -1, -1_000_000]
            .into_iter()
            .filter(|value| *value < smallest_served)
            .collect();
        for value in below {
            let case = format!("{} asked for a page of {value}", read.action);
            assert_refusal(
                &case,
                &router,
                read.action,
                &[param("MaxResults", &value.to_string())],
                read.below.code,
                &(read.below.sentence)(value, floor_stated),
            )
            .await;
        }

        // And every value above the ceiling is its ceiling refusal, near and far.
        for value in [read.ceiling + 1, read.ceiling + 1_000_000] {
            let case = format!("{} asked for a page of {value}", read.action);
            assert_refusal(
                &case,
                &router,
                read.action,
                &[param("MaxResults", &value.to_string())],
                read.above.code,
                &(read.above.sentence)(value, read.ceiling),
            )
            .await;
        }

        // Both bounds of the window are SERVED, so each refusal above is about the bound rather
        // than about asking for a page size at all.
        for value in [smallest_served, read.ceiling] {
            let (status, body) = op(
                &router,
                read.action,
                &[param("MaxResults", &value.to_string())],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: a page of {value} is one this read serves, got {status} with body \
                 {body}",
                read.action
            );
        }
    }
}

/// The ids under test, each a value that is no flex cost allocation policy association id: the
/// form is `^fcapassoc-[a-f0-9]{17}$`
/// (`smithy_query(query="shape",shape="FlexCostAllocationPolicyAssociationId")`), so the rows
/// differ along each way a value can fall outside it.
const MALFORMED_ASSOCIATION_IDS: &[(&str, &str)] = &[
    ("another resource's prefix", "fcap-0123456789abcdef0"),
    ("hexadecimal in upper case", "fcapassoc-0123456789ABCDEF0"),
    ("one digit short", "fcapassoc-0123456789abcdef"),
    ("one digit too many", "fcapassoc-0123456789abcdef01"),
    ("no id form at all", "not-an-association-id-at-all"),
    ("the prefix on its own", "fcapassoc-"),
    ("a digit outside hexadecimal", "fcapassoc-0123456789abcdefg"),
];

/// An id of the form EC2 issues, which the account holds no association under.
const UNKNOWN_ASSOCIATION_ID: &str = "fcapassoc-0123456789abcdef0";

/// RULE 2: a value that is no association id is refused as malformed, in the same code and the
/// same sentence whichever operation named it, and an id of the right form naming no association
/// is the `.NotFound` half of that pair.
#[tokio::test]
async fn an_association_id_outside_its_form_is_refused_as_malformed() {
    let (router, _engine) = super::ec2_query::emulator();

    // Both operations that name an association by id, so the refusal is keyed on the member and
    // not on the call that carried it.
    for action in [
        "DescribeNetworkingFlexCostAllocationPolicyAssociations",
        "DisassociateNetworkingFlexCostAllocationPolicy",
    ] {
        for (case, id) in MALFORMED_ASSOCIATION_IDS {
            let case = format!("{action} given {case}");
            assert_refusal(
                &case,
                &router,
                action,
                &indexed("FcaPolicyAssociationIds", &[id]),
                INVALID_ASSOCIATION_ID_MALFORMED,
                &format!("Invalid flex-cost-allocation-policy-association id: {id}"),
            )
            .await;
        }
    }

    // An id EC2 could have issued, under which this account holds nothing: the other half of the
    // pair, which is what lets a caller tell a bad id from a missing association.
    assert_refusal(
        "a well-formed id naming no association",
        &router,
        "DescribeNetworkingFlexCostAllocationPolicyAssociations",
        &indexed("FcaPolicyAssociationIds", &[UNKNOWN_ASSOCIATION_ID]),
        INVALID_ASSOCIATION_ID_NOT_FOUND,
        &format!(
            "The flex-cost-allocation-policy-association '{UNKNOWN_ASSOCIATION_ID}' does not exist"
        ),
    )
    .await;
}

/// RULE 2, the list's own rule: more association ids than ONE request may name is a refusal about
/// the size of the request, under EC2's parameter-value code and the sentence this feature states
/// a list bound in — not an id-form refusal and not a framework constraint report.
#[tokio::test]
async fn more_association_ids_than_one_request_may_name_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();

    // `FlexCostAllocationPolicyAssociationIdList` publishes `@length` 1..1000 on this read, so one
    // id past that is the smallest request the bound refuses.
    const PUBLISHED_MAX_IDS: usize = 1000;
    let ids: Vec<String> = (0..=PUBLISHED_MAX_IDS)
        .map(|index| format!("fcapassoc-{index:017x}"))
        .collect();
    let named: Vec<&str> = ids.iter().map(String::as_str).collect();
    let case = format!("{} association ids", named.len());

    let (status, body) = op(
        &router,
        "DescribeNetworkingFlexCostAllocationPolicyAssociations",
        &indexed("FcaPolicyAssociationIds", &named),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    let answered_code = error_code(&body);
    assert_eq!(
        answered_code, INVALID_PARAMETER_VALUE,
        "case {case:?}: expected the code {INVALID_PARAMETER_VALUE:?}, got {answered_code:?} in \
         {body}"
    );
    let answered = error_message(&body);
    assert!(
        answered.contains(&PUBLISHED_MAX_IDS.to_string())
            && answered.contains("FcaPolicyAssociationIds"),
        "case {case:?}: expected the sentence to state the limit {PUBLISHED_MAX_IDS} this read's \
         own list publishes and to name the parameter FcaPolicyAssociationIds, got {answered:?}"
    );

    // The bound itself is a request this read takes: it resolves the ids rather than refusing the
    // count, which is what makes the refusal above about the count.
    let (status, body) = op(
        &router,
        "DescribeNetworkingFlexCostAllocationPolicyAssociations",
        &indexed("FcaPolicyAssociationIds", &named[..PUBLISHED_MAX_IDS]),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the id count the bound admits to be read, got {status} with body \
         {body}"
    );
    let answered_code = error_code(&body);
    assert_eq!(
        answered_code, INVALID_ASSOCIATION_ID_NOT_FOUND,
        "case {case:?}: a list the bound admits is resolved id by id, so the first id the account \
         holds nothing under is what refuses it; got {answered_code:?} in {body}"
    );
}

/// The policy document a NAT gateway policy takes: one reporting granularity and one cost
/// dimension that resource type publishes
/// (`CreateNetworkingFlexCostAllocationPolicyRequest$NetworkResourceType`).
fn nat_policy_document() -> Vec<Param> {
    vec![
        param("NatFcaPolicyDocument.ReportingGranularity.1", "vpc"),
        param("NatFcaPolicyDocument.Dimensions.1", "data-transfer"),
    ]
}

/// One flex cost allocation policy of the account, as its `FcaPolicyId` — created through the
/// operation that mints one rather than written into the store.
async fn create_nat_policy(router: &MultiServiceRouter) -> String {
    let params: Vec<Param> = [param("NetworkResourceType", "natgw")]
        .into_iter()
        .chain(nat_policy_document())
        .collect();
    let (status, body) = op(
        router,
        "CreateNetworkingFlexCostAllocationPolicy",
        &params,
    )
    .await;
    assert_eq!(
        status, 200,
        "the policy to associate must be created, got {status} with body {body}"
    );
    element(&body, "fcaPolicyId")
        .unwrap_or_else(|| panic!("the create must answer the policy id, got {body}"))
}

/// The `(associationId, policyId, networkResourceId)` of one association, as a response reports
/// it.
type Association = (String, String, String);

/// The `(associationId, policyId, networkResourceId)` of every association a response reports, in
/// the order it reported them.
fn reported(case: &str, body: &str) -> Vec<Association> {
    let parsed = document(case, body);
    set_items(parsed.root_element(), "fcaPolicyAssociations")
        .into_iter()
        .map(|item| {
            (
                child_text(item, "fcaPolicyAssociationId").unwrap_or_default(),
                child_text(item, "fcaPolicyId").unwrap_or_default(),
                child_text(item, "networkResourceId").unwrap_or_default(),
            )
        })
        .collect()
}

/// One read of the associations, asserted to succeed, as the associations it reported and the
/// token it answered.
async fn describe_associations(
    case: &str,
    router: &MultiServiceRouter,
    params: &[Param],
) -> (Vec<Association>, Option<String>) {
    let (status, body) = op(
        router,
        "DescribeNetworkingFlexCostAllocationPolicyAssociations",
        params,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    let token = element(&body, "nextToken").filter(|value| !value.is_empty());
    (reported(case, &body), token)
}

/// RULE 3: the read reports the associations the associate call stored, narrowed by the ids and
/// by each documented filter, and pages in association-id order.
#[tokio::test]
async fn the_associations_read_reports_what_the_associate_stored() {
    let case = "six associated NAT gateways";
    let (router, _engine) = super::ec2_query::emulator();
    let fca_policy_id = create_nat_policy(&router).await;

    // Six resources, so the smallest page this read serves (5) leaves one for a second page.
    let gateways: Vec<String> = (0..6)
        .map(|index| format!("nat-{index:017x}"))
        .collect();
    let named: Vec<&str> = gateways.iter().map(String::as_str).collect();
    let params: Vec<Param> = [param("FcaPolicyId", &fca_policy_id)]
        .into_iter()
        .chain(indexed("NetworkResourceIds", &named))
        .collect();
    let (status, body) = op(
        &router,
        "AssociateNetworkingFlexCostAllocationPolicy",
        &params,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the associate must succeed, got {status} with body {body}"
    );
    let associated = reported(case, &body);
    assert_eq!(
        associated.len(),
        gateways.len(),
        "case {case:?}: expected one association per resource, got {associated:?}"
    );

    // Every association, reported from the store in association-id order.
    let (whole, token) = describe_associations(case, &router, &[]).await;
    let mut expected: Vec<Association> = associated.clone();
    expected.sort();
    assert_eq!(
        whole, expected,
        "case {case:?}: expected every stored association in id order, got {whole:?}"
    );
    assert_eq!(
        token, None,
        "case {case:?}: nothing follows the last association, so no token is due, got {token:?}"
    );

    // Narrowed by ONE id: only that association.
    let one = &expected[2];
    let (narrowed, _) = describe_associations(
        case,
        &router,
        &indexed("FcaPolicyAssociationIds", &[one.0.as_str()]),
    )
    .await;
    assert_eq!(
        narrowed,
        vec![one.clone()],
        "case {case:?}: expected the one association named, got {narrowed:?}"
    );

    // Narrowed by each documented filter
    // (`DescribeNetworkingFlexCostAllocationPolicyAssociationsRequest$Filters`): the policy, the
    // associated resource and the entity that manages the association.
    // (the filter, its value, the associations it must select)
    let filters: Vec<(&str, String, Vec<Association>)> = vec![
        ("fca-policy-id", fca_policy_id.clone(), expected.clone()),
        ("resource-id", one.2.clone(), vec![one.clone()]),
        ("managed-by", "account".to_string(), expected.clone()),
        ("resource-id", "nat-00000000000000fff".to_string(), Vec::new()),
    ];
    for (name, value, selected) in filters {
        let case = format!("{case} filtered by {name}={value}");
        let (reported, _) = describe_associations(
            &case,
            &router,
            &[
                param("Filters.1.Name", name),
                param("Filters.1.Value.1", &value),
            ],
        )
        .await;
        assert_eq!(
            reported, selected,
            "case {case:?}: expected {selected:?}, got {reported:?}"
        );
    }

    // A filter this read does not answer is refused rather than read as "no results".
    let (status, body) = op(
        &router,
        "DescribeNetworkingFlexCostAllocationPolicyAssociations",
        &[
            param("Filters.1.Name", "association-mode"),
            param("Filters.1.Value.1", "direct"),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected an undocumented filter to be refused, got {status} with body \
         {body}"
    );
    let answered_code = error_code(&body);
    assert_eq!(
        answered_code, INVALID_PARAMETER_VALUE,
        "case {case:?}: expected {INVALID_PARAMETER_VALUE:?} for an undocumented filter, got \
         {answered_code:?} in {body}"
    );

    // Paged by the smallest page this read serves, resumed by the token it answered: the two
    // pages together are the whole report, with no overlap and no token on the last page.
    let (first, token) =
        describe_associations(case, &router, &[param("MaxResults", "5")]).await;
    assert_eq!(
        first.len(),
        5,
        "case {case:?}: expected a page of five, got {first:?}"
    );
    let token = token.unwrap_or_else(|| {
        panic!("case {case:?}: a page with more to come must carry a token, got {first:?}")
    });
    let (second, last_token) = describe_associations(
        case,
        &router,
        &[param("MaxResults", "5"), param("NextToken", &token)],
    )
    .await;
    assert_eq!(
        last_token, None,
        "case {case:?}: expected no token on the last page, got {last_token:?}"
    );
    let mut walked = first;
    walked.extend(second);
    assert_eq!(
        walked, expected,
        "case {case:?}: expected the walk to report every association once, in id order, got \
         {walked:?}"
    );

    // A dry run answers the permission probe and reports nothing at all.
    let (status, body) = op(
        &router,
        "DescribeNetworkingFlexCostAllocationPolicyAssociations",
        &[param("DryRun", "true")],
    )
    .await;
    assert_eq!(
        status, 412,
        "case {case:?}: expected a DryRun to answer the probe, got {status} with body {body}"
    );
    let answered_code = error_code(&body);
    assert_eq!(
        answered_code, "DryRunOperation",
        "case {case:?}: expected DryRunOperation, got {answered_code:?} in {body}"
    );
}
