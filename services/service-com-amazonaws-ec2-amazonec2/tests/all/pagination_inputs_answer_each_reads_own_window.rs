// SPDX-License-Identifier: CC0-1.0

//! THE RULE: what a paginated EC2 read does with the PAGINATION INPUTS of a request — the page
//! size and the continuation token — is a fact of that read, not of the API. Each read serves the
//! window of page sizes the service behind it really pages with (which may be narrower or wider
//! than the `@range` its `MaxResults` member publishes), answers a page size outside that window
//! with THAT read's own error code and THAT read's own sentence, and refuses a token it cannot
//! resume from in the sentence recorded for it. A member that NARROWS such a report selects
//! nothing when it names nothing, rather than refusing the read.
//!
//! Driven over the wire the service speaks (`ec2Query`, an `application/x-www-form-urlencoded`
//! POST answered with XML — README.md / OPERATIONS.md "Wire protocol").
//!
//! EC2 models no error shapes at all (`smithy_query(query="operation", …)` reports `errors: []`
//! for every operation), so the `<Code>` and the `<Message>` of a refusal are the whole contract a
//! paging client branches on: a client that keys on the code to tell "fix the page size" from "fix
//! the request" takes the wrong branch when one canned body answers every read, and one that reads
//! the limit out of the sentence retries with a page size the real service still refuses.
//!
//! Every row is a distinct input along what the rule generalises over:
//!
//! * WHICH READ answers — four reads whose own window, code and sentence differ, beside a read
//!   whose refusal is NOT recorded, which keeps the code and the sentence every such read answers;
//! * WHICH END of the window the value missed, and HOW FAR outside it — one page past a bound and
//!   far past it, so the sentence states the bound rather than the distance;
//! * WHICH FORM the sentence takes — the whole window the read serves; the whole range it allows;
//!   AWS's own model-layer validation clause;
//! * WHETHER the window is NARROWER than the published range (a page size the model admits and the
//!   service refuses) or WIDER (a page size the model refuses and the service serves);
//! * and, for a token, which sentence the read states and which value it was given.
//!
//! The codes and the sentences are spelled out here as literals rather than read from
//! `ec2::state`: a suite that imported the service's own constant would pass by agreeing with
//! itself.

use std::sync::Arc;

use service_com_amazonaws_ec2_amazonec2::state::{
    AddressPtrRecord, ComAmazonawsEc2Amazonec2State as Ec2State, ADDRESS_ATTRIBUTE_DOMAIN_NAME,
};
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, member};

/// The Region every call here is signed for. None of these refusals is Region-scoped; the Region
/// only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// The status every refusal here carries: a fault of the request.
const REFUSAL: u16 = 400;

/// EC2's own code for a page size an operation will not page with.
const INVALID_MAX_RESULTS: &str = "InvalidMaxResults";

/// EC2's code for a request member whose value it cannot use.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's code for a parameter the service cannot use at all.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// EC2's code for a continuation token a read cannot resume from.
const INVALID_PAGINATION_TOKEN: &str = "InvalidPaginationToken";

/// One `(name, value)` form field.
fn p(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_string(), value.into())
}

fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn api(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One refused pagination input: the call that carries it, and the refusal it earns.
struct Refused {
    /// What makes this row a different input.
    case: &'static str,
    /// The ec2Query action.
    action: &'static str,
    /// The page size the request asks for.
    max_results: &'static str,
    /// The `<Code>` that read answers on the bound this value missed.
    code: &'static str,
    /// The `<Message>` it answers, as AWS words it for that read.
    message: String,
}

/// RULE: a page size outside the window a read serves carries THAT read's own code and sentence,
/// on each bound of that window — including the bounds its published `@range` would have admitted.
#[tokio::test]
async fn a_page_size_outside_a_reads_window_carries_that_reads_own_code_and_sentence() {
    let (router, _engine) = emulator();

    let rows: Vec<Refused> = vec![
        // The report of an address's ATTRIBUTES serves no page larger than 100, below the maximum
        // its `AddressMaxResults` publishes (1..1000), and states the whole window it serves —
        // the floor exclusively, the ceiling inclusively — under EC2's own page-size code. The
        // rows past 100 are page sizes the MODEL admits and this read refuses.
        Refused {
            case: "one page past the address-attribute ceiling",
            action: "DescribeAddressesAttribute",
            max_results: "101",
            code: INVALID_MAX_RESULTS,
            message: "The specified maximum results (101) must be greater than 0 and less than \
                      or equal to 100."
                .to_string(),
        },
        Refused {
            case: "the published maximum, which this read still will not page with",
            action: "DescribeAddressesAttribute",
            max_results: "1000",
            code: INVALID_MAX_RESULTS,
            message: "The specified maximum results (1000) must be greater than 0 and less than \
                      or equal to 100."
                .to_string(),
        },
        Refused {
            case: "one page past the published maximum, in that same sentence",
            action: "DescribeAddressesAttribute",
            max_results: "1001",
            code: INVALID_MAX_RESULTS,
            message: "The specified maximum results (1001) must be greater than 0 and less than \
                      or equal to 100."
                .to_string(),
        },
        Refused {
            case: "a page of none, below the address-attribute floor",
            action: "DescribeAddressesAttribute",
            max_results: "0",
            code: INVALID_MAX_RESULTS,
            message: "The specified maximum results (0) must be greater than 0 and less than or \
                      equal to 100."
                .to_string(),
        },
        // The LAUNCH TEMPLATE read states the whole range it allows and nothing of the request,
        // under the code EC2 answers for a parameter carrying a value it cannot use
        // (`DescribeLaunchTemplatesMaxResults`, 1..200). The sentence states both bounds, so it is
        // this read's answer whichever end the value fell outside.
        Refused {
            case: "one page past the launch template ceiling",
            action: "DescribeLaunchTemplates",
            max_results: "201",
            code: INVALID_PARAMETER_VALUE,
            message: "Maximum results allowed are between 1 and 200".to_string(),
        },
        Refused {
            case: "far past the launch template ceiling, in that same sentence",
            action: "DescribeLaunchTemplates",
            max_results: "100000",
            code: INVALID_PARAMETER_VALUE,
            message: "Maximum results allowed are between 1 and 200".to_string(),
        },
        Refused {
            case: "a page of none, below the launch template floor",
            action: "DescribeLaunchTemplates",
            max_results: "0",
            code: INVALID_PARAMETER_VALUE,
            message: "Maximum results allowed are between 1 and 200".to_string(),
        },
        // The NAT GATEWAY read is refused at AWS's MODEL layer: its answer is that layer's own
        // validation clause for the value, naming the page size as the wire spells it
        // (`DescribeNatGatewaysMaxResults`, 5..1000), under EC2's code for a parameter the service
        // cannot use.
        Refused {
            case: "one page past the NAT gateway ceiling",
            action: "DescribeNatGateways",
            max_results: "1001",
            code: INVALID_PARAMETER,
            message: "1 validation error detected: Value '1001' at 'maxResults' failed to \
                      satisfy constraint: Member must have value less than or equal to 1000"
                .to_string(),
        },
        Refused {
            case: "far past the NAT gateway ceiling, in that same clause",
            action: "DescribeNatGateways",
            max_results: "20000",
            code: INVALID_PARAMETER,
            message: "1 validation error detected: Value '20000' at 'maxResults' failed to \
                      satisfy constraint: Member must have value less than or equal to 1000"
                .to_string(),
        },
        Refused {
            case: "one page below the NAT gateway floor, in that clause against the other bound",
            action: "DescribeNatGateways",
            max_results: "4",
            code: INVALID_PARAMETER,
            message: "1 validation error detected: Value '4' at 'maxResults' failed to satisfy \
                      constraint: Member must have value greater than or equal to 5"
                .to_string(),
        },
        // The control: a paged read whose own refusal is NOT recorded keeps EC2's own page-size
        // code and the sentence every such read answers, so what the rows above show is each
        // read's own recorded answer rather than a new default.
        Refused {
            case: "past the transit gateway connect ceiling, whose refusal is not recorded",
            action: "DescribeTransitGatewayConnects",
            max_results: "1001",
            code: INVALID_MAX_RESULTS,
            message: "Value ( 1001 ) for parameter maxResults is invalid. Expecting a value \
                      smaller than or equal to 1000."
                .to_string(),
        },
    ];

    for row in rows {
        let case = row.case;
        let (status, body) = api(&router, row.action, &[p("MaxResults", row.max_results)]).await;
        assert_eq!(
            status, REFUSAL,
            "case {case:?}: expected HTTP {REFUSAL} from {}, got {status} with body {body}",
            row.action
        );
        let code = error_code(&body);
        assert_eq!(
            code, row.code,
            "case {case:?}: expected the code {:?} from {}, got {code:?} in {body}",
            row.code, row.action
        );
        let message = error_message(&body);
        assert_eq!(
            message, row.message,
            "case {case:?}: expected the message {:?} from {}, got {message:?}",
            row.message, row.action
        );
    }
}

/// One read and the page sizes inside the window it serves, with the element it carries its page
/// in.
struct Served {
    /// The ec2Query action.
    action: &'static str,
    /// The element the read carries its result set in, as the model's `@xmlName` spells it.
    element: &'static str,
    /// The page sizes it answers with a page.
    page_sizes: &'static [&'static str],
}

/// THE COUNTER-RULE: every page size inside the window a read serves is answered with a page —
/// each bound of that window, and, for the read whose service holds a request to NEITHER end of
/// its published range, the page sizes outside both ends.
#[tokio::test]
async fn every_page_size_the_window_admits_is_answered_with_a_page() {
    let (router, _engine) = emulator();

    let served: Vec<Served> = vec![
        // The ends of the window this report serves, which is narrower than its published range.
        Served {
            action: "DescribeAddressesAttribute",
            element: "addressSet",
            page_sizes: &["1", "100"],
        },
        Served {
            action: "DescribeLaunchTemplates",
            element: "launchTemplates",
            page_sizes: &["1", "200"],
        },
        Served {
            action: "DescribeNatGateways",
            element: "natGatewaySet",
            page_sizes: &["5", "1000"],
        },
        // The IAM instance profile ASSOCIATION read is held to neither end of the 5..1000 its
        // member publishes: a page below the floor and a page above the ceiling are both answered
        // with a page, paged at the nearest size the read pages with.
        Served {
            action: "DescribeIamInstanceProfileAssociations",
            element: "iamInstanceProfileAssociationSet",
            page_sizes: &["0", "4", "5", "1000", "1001", "20000"],
        },
    ];

    for row in served {
        let action = row.action;
        for page_size in row.page_sizes {
            let case = format!("{action} asked for a page of {page_size}");
            let (status, body) = api(&router, action, &[p("MaxResults", *page_size)]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body}"
            );
            assert_eq!(
                member(&body, row.element).as_deref(),
                Some(""),
                "case {case:?}: expected <{}> present and empty, got body {body}",
                row.element
            );
        }
    }

    // A value that is no page size at all is still refused by the read whose window is open at
    // both ends, so the record widens a window rather than removing it.
    let (status, body) = api(
        &router,
        "DescribeIamInstanceProfileAssociations",
        &[p("MaxResults", "-1")],
    )
    .await;
    assert_eq!(
        status, REFUSAL,
        "case \"a negative page size\": expected HTTP {REFUSAL}, got {status} with body {body}"
    );
    assert!(
        !error_code(&body).is_empty(),
        "case \"a negative page size\": the refusal must carry an error code, got {body}"
    );
}

/// RULE: a continuation token a read cannot resume from is refused in THAT read's own sentence,
/// whatever the value was and whatever else the request carries.
#[tokio::test]
async fn a_token_a_read_cannot_resume_from_carries_that_reads_own_sentence() {
    let (router, _engine) = emulator();

    // Each row is wrong about the token in a different way: free text, punctuation, hexadecimal
    // this service never minted, a resource id a caller might guess the token is, and a token far
    // longer than any this service mints.
    let long_token = "a".repeat(600);
    let tokens: Vec<String> = vec![
        "not-a-token".to_string(),
        "###".to_string(),
        "6161".to_string(),
        "lt-0123456789abcdef0".to_string(),
        long_token,
    ];

    // (the read, the sentence it states) — the launch template read states where the token came
    // from, and the control read keeps the sentence every read whose own wording is not recorded
    // answers. Neither repeats any part of the token back.
    let rows: [(&str, &str); 2] = [
        (
            "DescribeLaunchTemplates",
            "Invalid pagination token specified in the request.",
        ),
        ("DescribeNatGateways", "The passed pagination token is invalid"),
    ];

    for (action, sentence) in rows {
        for token in &tokens {
            let case = format!("{action} continuing a token of {} characters", token.len());
            let (status, body) = api(&router, action, &[p("NextToken", token.clone())]).await;
            assert_eq!(
                status, REFUSAL,
                "case {case:?}: expected HTTP {REFUSAL}, got {status} with body {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, INVALID_PAGINATION_TOKEN,
                "case {case:?}: expected {INVALID_PAGINATION_TOKEN}, got {code:?} in {body}"
            );
            let message = error_message(&body);
            assert_eq!(
                message, sentence,
                "case {case:?}: expected the message {sentence:?}, got {message:?}"
            );
        }
    }
}

/// RULE: the `Attribute` of the address-attribute report NARROWS it — a value naming no attribute
/// an Elastic IP address has selects no row, so the read answers HTTP 200 with an empty
/// `addressSet` rather than refusing the request.
#[tokio::test]
async fn an_attribute_that_names_no_address_attribute_narrows_the_report_to_nothing() {
    let (router, engine) = emulator();

    // One address of the account, carrying the one attribute an address has: the reverse DNS
    // record in effect. No implemented writer leaves a record in effect, so the fixture seeds it
    // into the store the report reads, the way this crate's address-attribute suite seeds its own.
    let (status, body) = api(&router, "AllocateAddress", &[]).await;
    assert_eq!(
        status, 200,
        "the fixture address must be allocated, got {status} with body {body}"
    );
    let allocation_id = element(&body, "allocationId")
        .unwrap_or_else(|| panic!("the allocate must report an allocationId: {body}"));
    engine
        .state::<Ec2State>()
        .lock()
        .address_ptr_records
        .insert(
            allocation_id.clone(),
            AddressPtrRecord {
                // RFC 2606 sets this domain aside for documentation, so the fixture names no
                // domain that belongs to anybody.
                ptr_record: Some("fixture.example.com".to_string()),
                pending_update: None,
            },
        );

    // Rows differing along what the member names: the one value the catalog publishes, the member
    // left out altogether, that value in another case (EC2's attribute names are case-sensitive),
    // a near miss, a name of another resource's attribute family, and the empty value.
    //
    // `reports_the_row` is whether the value names the attribute the stored record IS.
    let rows: [(&str, Option<&str>, bool); 6] = [
        ("the attribute the catalog publishes", Some(ADDRESS_ATTRIBUTE_DOMAIN_NAME), true),
        ("no attribute named at all", None, true),
        ("the published value in another case", Some("Domain-Name"), false),
        ("a near miss of the published value", Some("domain-names"), false),
        ("another family's attribute name", Some("launchPermission"), false),
        ("an empty attribute", Some(""), false),
    ];

    for (case, attribute, reports_the_row) in rows {
        let params: Vec<(String, String)> = attribute
            .map(|attribute| vec![p("Attribute", attribute)])
            .unwrap_or_default();
        let (status, body) = api(&router, "DescribeAddressesAttribute", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a narrowing is answered rather than refused, got {status} with body \
             {body}"
        );
        let reported = elements(&body, "allocationId");
        let expected: Vec<String> = if reports_the_row {
            vec![allocation_id.clone()]
        } else {
            Vec::new()
        };
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the rows {expected:?}, got {reported:?} in {body}"
        );
        if !reports_the_row {
            assert_eq!(
                member(&body, "addressSet").as_deref(),
                Some(""),
                "case {case:?}: expected <addressSet> present and empty, got body {body}"
            );
        }
    }
}
