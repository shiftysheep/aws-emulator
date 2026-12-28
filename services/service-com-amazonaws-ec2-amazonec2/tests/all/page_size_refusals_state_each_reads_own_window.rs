// SPDX-License-Identifier: CC0-1.0

//! THE RULE: a `MaxResults` outside the window a paged EC2 read serves is refused with THAT
//! READ's own error code — per BOUND of its window — and in THAT read's own sentence, with the
//! value the request sent and the bounds that read publishes in it; the page sizes inside the
//! window are served. Driven over the wire the service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML — README.md / OPERATIONS.md "Wire
//! protocol").
//!
//! EC2 models no error shapes at all (`smithy_query(query="operation", …)` reports `errors: []`
//! for every operation), so the `<Code>` and the `<Message>` of a refusal are the whole contract
//! a paging client branches on: a client that keys on the code to tell "fix the page size" from
//! "fix the request" takes the wrong branch when one canned body answers every read, and one that
//! reads the limit out of the sentence reads a limit that is not the one the read publishes.
//!
//! Every row is a distinct input along what the rule generalises over:
//!
//! * WHICH READ answers — six reads, each with the code and the sentence recorded for it, beside a
//!   read whose own refusal is NOT recorded, which keeps the code and the sentence every such read
//!   answers;
//! * WHICH BOUND the value missed, and HOW FAR outside it — one page past a bound and far past it,
//!   so the sentence states the bound rather than the distance;
//! * WHICH FORM the sentence takes — the value and the window; the value and the limit the service
//!   behind the read holds a page size to; the window alone; the core validator's clause; AWS's own
//!   model-layer validation clause, which names the page size by the name that layer gives it;
//! * and the CODE, which differs per read and per bound: EC2's own page-size code, its generic
//!   invalid-request code, or the code for a parameter carrying a value it cannot use.
//!
//! The counter-rows hold the rest of the behaviour: each published bound is itself a page size the
//! read SERVES, and the read whose service pages up to a limit ABOVE its published maximum serves
//! every page size up to that limit and refuses one past it — so the refusals are about each
//! read's own window and not about naming a page size at all.
//!
//! The codes and the sentences are spelled out here as literals rather than read from
//! `ec2::state`: a suite that imported the service's own constant would pass by agreeing with
//! itself.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message};

/// The Region every call here is signed for. None of these refusals is Region-scoped; the Region
/// only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// The status every refusal here carries: a fault of the request.
const REFUSAL: u16 = 400;

/// EC2's own code for a page size an operation will not page with.
const INVALID_MAX_RESULTS: &str = "InvalidMaxResults";

/// EC2's generic code for a request it will not carry out.
const INVALID_REQUEST: &str = "InvalidRequest";

/// One `(name, value)` form field.
fn p(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_string(), value.into())
}

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One refused page size: the call that carries it, and the refusal it earns.
struct Row {
    /// What makes this row a different input.
    case: &'static str,
    /// The ec2Query action.
    action: &'static str,
    /// The fields the read needs beside `MaxResults` to get as far as its page size.
    extra: Vec<(String, String)>,
    /// The page size the request asks for.
    max_results: &'static str,
    /// The `<Code>` that read answers on the bound this value missed.
    code: &'static str,
    /// The `<Message>` it answers, as AWS words it for that read.
    message: String,
}

/// RULE: a page size outside the window a read serves carries THAT read's own code and its own
/// sentence, on each bound of that window.
#[tokio::test]
async fn a_page_size_outside_a_reads_window_carries_that_reads_own_code_and_sentence() {
    let (router, _engine) = super::ec2_query::emulator();
    // The entry read resolves a prefix list before it looks at a page size, so it is given one the
    // account holds; every other read here carries nothing but its page size.
    let prefix_list_id = a_prefix_list(&router).await;

    let rows: Vec<Row> = vec![
        // `InstanceConnectEndpointMaxResults` publishes 1..50
        // (`smithy_query(query="operation",operation="DescribeInstanceConnectEndpoints")`): this
        // read states the value the request asked for and then the whole window it serves,
        // whichever end the value fell outside.
        Row {
            case: "a page of none, below the Instance Connect endpoint floor",
            action: "DescribeInstanceConnectEndpoints",
            extra: Vec::new(),
            max_results: "0",
            code: INVALID_MAX_RESULTS,
            message: "The requested max results 0 must be between 1 and 50.".to_string(),
        },
        Row {
            case: "one page past the Instance Connect endpoint ceiling",
            action: "DescribeInstanceConnectEndpoints",
            extra: Vec::new(),
            max_results: "51",
            code: INVALID_MAX_RESULTS,
            message: "The requested max results 51 must be between 1 and 50.".to_string(),
        },
        Row {
            case: "far past the Instance Connect endpoint ceiling, in that same sentence",
            action: "DescribeInstanceConnectEndpoints",
            extra: Vec::new(),
            max_results: "5000",
            code: INVALID_MAX_RESULTS,
            message: "The requested max results 5000 must be between 1 and 50.".to_string(),
        },
        // The read of a managed prefix list's ENTRIES states the limit the service behind it
        // holds a page size to, which is not the maximum its `PrefixListMaxResults` publishes
        // (1..100) — so the sentence states 1000 and the relation is worded the one way on either
        // bound.
        Row {
            case: "a page of none, below the prefix list entry floor",
            action: "GetManagedPrefixListEntries",
            extra: vec![p("PrefixListId", prefix_list_id.clone())],
            max_results: "0",
            code: INVALID_MAX_RESULTS,
            message: "The requested max results (0) is larger than limit (1000).".to_string(),
        },
        Row {
            case: "one page past the limit the prefix list entry read pages to",
            action: "GetManagedPrefixListEntries",
            extra: vec![p("PrefixListId", prefix_list_id.clone())],
            max_results: "1001",
            code: INVALID_MAX_RESULTS,
            message: "The requested max results (1001) is larger than limit (1000).".to_string(),
        },
        // `DescribePrincipalIdFormatMaxResults` publishes 1..1000: this read names the member as
        // the model declares it and states the whole range it serves, with no stop at the end and
        // nothing of the request in it.
        Row {
            case: "a page of none, below the principal id format floor",
            action: "DescribePrincipalIdFormat",
            extra: Vec::new(),
            max_results: "0",
            code: INVALID_MAX_RESULTS,
            message: "MaxResults should be in the range of 1 to 1000".to_string(),
        },
        Row {
            case: "one page past the principal id format ceiling",
            action: "DescribePrincipalIdFormat",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_MAX_RESULTS,
            message: "MaxResults should be in the range of 1 to 1000".to_string(),
        },
        // `PoolMaxResults` publishes 1..10: the public IPv4 pool read is refused by the core
        // parameter validator with the comparison worded `less` rather than `smaller`, naming the
        // member in the lowerCamel the wire spells it.
        Row {
            case: "a page of none, below the public IPv4 pool floor",
            action: "DescribePublicIpv4Pools",
            extra: Vec::new(),
            max_results: "0",
            code: INVALID_MAX_RESULTS,
            message: "Value ( 0 ) for parameter maxResults is invalid. Expecting a value greater \
                      than or equal to 1."
                .to_string(),
        },
        Row {
            case: "one page past the public IPv4 pool ceiling, worded `less`",
            action: "DescribePublicIpv4Pools",
            extra: Vec::new(),
            max_results: "11",
            code: INVALID_MAX_RESULTS,
            message: "Value ( 11 ) for parameter maxResults is invalid. Expecting a value less \
                      than or equal to 10."
                .to_string(),
        },
        // `DescribeLockedSnapshotsMaxResults` publishes 5..1000: this read is refused at AWS's
        // MODEL layer, whose validation clause names the page size by the name that layer gives it
        // — `pageSize`, not the `MaxResults` the wire carries — under EC2's generic
        // invalid-request code.
        Row {
            case: "one page below the locked snapshot floor",
            action: "DescribeLockedSnapshots",
            extra: Vec::new(),
            max_results: "4",
            code: INVALID_REQUEST,
            message: "1 validation error detected: Value '4' at 'pageSize' failed to satisfy \
                      constraint: Member must have value greater than or equal to 5"
                .to_string(),
        },
        Row {
            case: "a page of none, far below the locked snapshot floor",
            action: "DescribeLockedSnapshots",
            extra: Vec::new(),
            max_results: "0",
            code: INVALID_REQUEST,
            message: "1 validation error detected: Value '0' at 'pageSize' failed to satisfy \
                      constraint: Member must have value greater than or equal to 5"
                .to_string(),
        },
        Row {
            case: "one page past the locked snapshot ceiling, in that same clause",
            action: "DescribeLockedSnapshots",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_REQUEST,
            message: "1 validation error detected: Value '1001' at 'pageSize' failed to satisfy \
                      constraint: Member must have value less than or equal to 1000"
                .to_string(),
        },
        // `DescribeStoreImageTasksRequestMaxResults` publishes 1..200: the AMI store task read
        // names the parameter in the form the CLI spells it, states the whole window it serves and
        // then the value the request asked for, under EC2's generic invalid-request code.
        Row {
            case: "one page past the AMI store task ceiling",
            action: "DescribeStoreImageTasks",
            extra: Vec::new(),
            max_results: "201",
            code: INVALID_REQUEST,
            message: "The value for 'max-results' is not valid. Specify a value between 1 and \
                      200.201"
                .to_string(),
        },
        Row {
            case: "far past the AMI store task ceiling, with that value in the sentence",
            action: "DescribeStoreImageTasks",
            extra: Vec::new(),
            max_results: "100000",
            code: INVALID_REQUEST,
            message: "The value for 'max-results' is not valid. Specify a value between 1 and \
                      200.100000"
                .to_string(),
        },
        // The control: a paged read whose own refusal is NOT recorded keeps EC2's own page-size
        // code and the sentence every such read answers, on either bound — so what the rows above
        // show is each read's own recorded answer rather than a new default.
        Row {
            case: "below the transit gateway connect floor, whose refusal is not recorded",
            action: "DescribeTransitGatewayConnects",
            extra: Vec::new(),
            max_results: "4",
            code: INVALID_MAX_RESULTS,
            message: "Value ( 4 ) for parameter maxResults is invalid. Expecting a value greater \
                      than or equal to 5."
                .to_string(),
        },
        Row {
            case: "past the transit gateway connect ceiling, whose refusal is not recorded",
            action: "DescribeTransitGatewayConnects",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_MAX_RESULTS,
            message: "Value ( 1001 ) for parameter maxResults is invalid. Expecting a value \
                      smaller than or equal to 1000."
                .to_string(),
        },
    ];

    for row in rows {
        let mut params = row.extra.clone();
        params.push(p("MaxResults", row.max_results));
        let (status, body) = call(&router, row.action, &params).await;
        let case = row.case;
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

/// The prefix list the entry read is asked for: one list of the account, under the id the create
/// minted for it.
async fn a_prefix_list(router: &MultiServiceRouter) -> String {
    let (status, body) = call(
        router,
        "CreateManagedPrefixList",
        &[
            p("PrefixListName", "page-size-window"),
            p("AddressFamily", "IPv4"),
            p("MaxEntries", "5"),
            p("Entry.1.Cidr", "10.0.0.0/24"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture prefix list must be created, got {status} with body {body}"
    );
    element(&body, "prefixListId")
        .unwrap_or_else(|| panic!("the create must report a prefixListId: {body}"))
}

/// One read and the page sizes inside the window it serves.
struct Served {
    /// The ec2Query action.
    action: &'static str,
    /// The fields the read needs beside `MaxResults`.
    extra: Vec<(String, String)>,
    /// The page sizes it answers with a page.
    page_sizes: &'static [&'static str],
}

/// THE COUNTER-RULE: every page size INSIDE the window a read serves is answered with a page —
/// each published bound itself, and, for the read whose service pages up to a limit above its
/// published maximum, every page size up to that limit.
#[tokio::test]
async fn every_page_size_inside_the_window_a_read_serves_is_answered_with_a_page() {
    let (router, _engine) = super::ec2_query::emulator();
    let prefix_list_id = a_prefix_list(&router).await;

    // Each read with the page sizes inside the window it serves: its published bounds, and for the
    // prefix list entry read the page sizes between its published maximum (100) and the limit its
    // own refusal states (1000).
    let served: Vec<Served> = vec![
        Served {
            action: "DescribeInstanceConnectEndpoints",
            extra: Vec::new(),
            page_sizes: &["1", "50"],
        },
        Served {
            action: "DescribePrincipalIdFormat",
            extra: Vec::new(),
            page_sizes: &["1", "1000"],
        },
        Served {
            action: "DescribePublicIpv4Pools",
            extra: Vec::new(),
            page_sizes: &["1", "10"],
        },
        Served {
            action: "DescribeLockedSnapshots",
            extra: Vec::new(),
            page_sizes: &["5", "1000"],
        },
        Served {
            action: "DescribeStoreImageTasks",
            extra: Vec::new(),
            page_sizes: &["1", "200"],
        },
        Served {
            action: "GetManagedPrefixListEntries",
            extra: vec![p("PrefixListId", prefix_list_id)],
            page_sizes: &["1", "100", "101", "1000"],
        },
    ];

    for row in served {
        let action = row.action;
        for page_size in row.page_sizes {
            let mut params = row.extra.clone();
            params.push(p("MaxResults", *page_size));
            let (status, body) = call(&router, action, &params).await;
            assert_eq!(
                status, 200,
                "case {action:?} asked for a page of {page_size}: expected HTTP 200, got {status} \
                 with body {body}"
            );
        }
    }
}
