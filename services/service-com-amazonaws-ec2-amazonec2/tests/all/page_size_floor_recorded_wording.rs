// SPDX-License-Identifier: CC0-1.0

//! The refusal a paged read answers for a `MaxResults` BELOW the smallest page it serves,
//! driven over the wire the service actually speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! The rule under test: a page size below the smallest page an operation serves is refused with
//! THAT operation's own EC2 error code and its own sentence — whatever the value is, a page of
//! none or a negative one — never with a generic parameter-range refusal, because EC2 models no
//! error shapes at all and the `<Code>` plus the sentence are the whole contract a client can
//! branch on. The variable parts of a sentence come from the request (the value as sent) and
//! from the model (the smallest page the member's own `@range` publishes); the rest is fixed
//! text.
//!
//! Each row is a distinct input along what the rule generalises over — which operation answers,
//! how far below its floor the value is, and whether the sentence states the value, the bound,
//! both or neither. Two further rows per surface hold the rest of the range in place: the floor
//! itself is SERVED, so each refusal is about the bound rather than about naming a page size at
//! all, and a page size above a published ceiling keeps the sentence every paged read answers —
//! these surfaces' recorded words are the FLOOR's and say nothing about a page too large.
//!
//! The sentences are spelled out here as literals rather than read from `ec2::state`: a suite
//! that imported the service's own constant would pass by agreeing with itself.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, elements, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for. None of these refusals is Region-scoped; the
/// Region only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// EC2's code for a request member whose value the service cannot use.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's code for a parameter the service cannot use at all.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// EC2's own code for a page size it will not page with.
const INVALID_MAX_RESULTS: &str = "InvalidMaxResults";

/// The smallest page every surface here publishes: the minimum on its `MaxResults` member's
/// `@range` (`smithy_query(query="operation",operation="DescribeDeclarativePoliciesReports")`
/// and the six others), which is 1 for all seven.
const PUBLISHED_FLOOR: i64 = 1;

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

/// An AMI id the account can really see, read off the catalogue the emulator holds rather than
/// written here — the AMI-usage surfaces that resolve one need a request that is wrong in its
/// page size alone.
async fn an_image_of_the_account(router: &MultiServiceRouter) -> String {
    let (status, body) = op(router, "DescribeImages", &[]).await;
    assert_eq!(
        status, 200,
        "the account's images: expected HTTP 200 from DescribeImages, got {status} with body \
         {body}"
    );
    let ids = elements(&body, "imageId");
    ids.first()
        .unwrap_or_else(|| panic!("the account has to hold an AMI to ask about, got {body}"))
        .clone()
}

/// One surface's recorded floor refusal.
struct Surface {
    /// The ec2Query action.
    action: &'static str,
    /// The members this request needs beside `MaxResults`.
    beside: Vec<Param>,
    /// The code EC2 answers a page size below this surface's floor with.
    code: &'static str,
    /// This surface's sentence for the `value` the request sent, against [`PUBLISHED_FLOOR`].
    sentence: fn(i64) -> String,
    /// The largest page this surface serves, where its `MaxResults` publishes a maximum it is
    /// held to. `None` where it publishes none, and where the surface SERVES a page above the
    /// one it publishes ([`super::served_page_sizes`] covers those).
    ceiling: Option<i64>,
    /// Whether this surface SERVES a page size below the published floor — a page of none —
    /// rather than refusing it ([`super::served_page_sizes`]).
    floor_served: bool,
}

/// THE RULE: every one of these surfaces refuses a page size below its floor with its own code
/// and its own words, whatever the value is; the floor itself is served, and a page size past a
/// published ceiling is answered in the sentence every paged read answers.
#[tokio::test]
async fn a_page_size_below_the_floor_is_refused_in_that_surfaces_own_words() {
    let (router, _engine) = super::ec2_query::emulator();
    let image_id = an_image_of_the_account(&router).await;

    let surfaces = vec![
        // The declarative-policies report read names the parameter, the value and the bound,
        // under EC2's own page-size code.
        Surface {
            action: "DescribeDeclarativePoliciesReports",
            beside: Vec::new(),
            code: INVALID_MAX_RESULTS,
            sentence: |value| {
                format!(
                    "Invalid value for parameter MaxResults, value: {value}, valid min value: \
                     {PUBLISHED_FLOOR}"
                )
            },
            // This read SERVES a page above the ceiling its member publishes
            // ([`super::served_page_sizes`]).
            ceiling: None,
            floor_served: false,
        },
        // The Capacity Manager data-export read names the member and nothing of the request.
        Surface {
            action: "DescribeCapacityManagerDataExports",
            beside: Vec::new(),
            code: INVALID_PARAMETER_VALUE,
            sentence: |_| "The MaxResults isn't valid.".to_string(),
            // This read SERVES a page above the ceiling its member publishes.
            ceiling: None,
            floor_served: false,
        },
        // The root-volume replacement read states the rule the page size broke.
        Surface {
            action: "DescribeReplaceRootVolumeTasks",
            beside: Vec::new(),
            code: INVALID_PARAMETER_VALUE,
            sentence: |_| "Expected to be provided a positive MaxResults parameter.".to_string(),
            ceiling: Some(50),
            // A page of NONE is one this read serves.
            floor_served: true,
        },
        // The VPC endpoint association read is refused by the core parameter validator, whose
        // sentence excludes the bound by naming the largest page size it refuses.
        Surface {
            action: "DescribeVpcEndpointAssociations",
            beside: Vec::new(),
            code: INVALID_PARAMETER_VALUE,
            sentence: |value| {
                format!(
                    "Value ( {value} ) for parameter maxResults is invalid. Expecting a value \
                     greater than {}",
                    PUBLISHED_FLOOR - 1
                )
            },
            // This read SERVES a page above the ceiling its member publishes.
            ceiling: None,
            floor_served: false,
        },
        // The three AMI-usage surfaces state the member as the wire spells it and the smallest
        // page they serve; the findings read is the one of them recorded carrying EC2's
        // `InvalidParameter`.
        Surface {
            action: "GetImageFindings",
            beside: vec![param("ImageId", &image_id)],
            code: INVALID_PARAMETER,
            sentence: |_| {
                format!(
                    "The specified maxResults value isn't valid. The value must be \
                     {PUBLISHED_FLOOR} or greater."
                )
            },
            // This read SERVES a page above the ceiling its member publishes
            // ([`super::served_page_sizes`]).
            ceiling: None,
            floor_served: false,
        },
        Surface {
            action: "DescribeImageUsageReportEntries",
            beside: Vec::new(),
            code: INVALID_PARAMETER_VALUE,
            sentence: |_| {
                format!(
                    "The specified maxResults value isn't valid. The value must be \
                     {PUBLISHED_FLOOR} or greater."
                )
            },
            // `DescribeImageUsageReportEntriesMaxResults` publishes a minimum and no maximum,
            // so this surface can only ever be refused on its floor.
            ceiling: None,
            floor_served: false,
        },
        Surface {
            action: "DescribeImageUsageReports",
            beside: Vec::new(),
            code: INVALID_PARAMETER_VALUE,
            sentence: |_| {
                format!(
                    "The specified maxResults value isn't valid. The value must be \
                     {PUBLISHED_FLOOR} or greater."
                )
            },
            ceiling: None,
            floor_served: false,
        },
    ];

    for surface in surfaces {
        // Every value below the published floor is the same refusal, whatever it is: a page of
        // none, one page below the floor, and negative page sizes near and far. A page of NONE
        // is left out for a surface that SERVES one, and asserted served below.
        let asked: &[i64] = if surface.floor_served {
            &[-1, -50, -1_000_000]
        } else {
            &[0, -1, -50, -1_000_000]
        };
        for value in asked.iter().copied() {
            let case = format!("{} asked for a page of {value}", surface.action);
            let mut params = surface.beside.clone();
            params.push(param("MaxResults", &value.to_string()));
            assert_refusal(
                &case,
                &router,
                surface.action,
                &params,
                surface.code,
                &(surface.sentence)(value),
            )
            .await;
        }

        // The floor itself is SERVED, so each refusal above is about the bound rather than
        // about asking for a page size at all — and so is a page of none, where the surface
        // serves one.
        let mut served: Vec<i64> = vec![PUBLISHED_FLOOR];
        if surface.floor_served {
            served.push(0);
        }
        for value in served {
            let mut params = surface.beside.clone();
            params.push(param("MaxResults", &value.to_string()));
            let (status, body) = op(&router, surface.action, &params).await;
            assert_eq!(
                status, 200,
                "case {:?}: a page of {value} is one this surface serves, got {status} \
                 with body {body}",
                surface.action
            );
        }

        // A page size PAST a published ceiling is a different refusal: these surfaces' recorded
        // words are the floor's, and the ceiling keeps the code and the sentence every paged
        // read whose own ceiling wording is not recorded answers.
        let Some(ceiling) = surface.ceiling else {
            continue;
        };
        let past = ceiling + 1;
        let case = format!("{} asked for a page of {past}", surface.action);
        let mut params = surface.beside.clone();
        params.push(param("MaxResults", &past.to_string()));
        assert_refusal(
            &case,
            &router,
            surface.action,
            &params,
            INVALID_MAX_RESULTS,
            &format!(
                "Value ( {past} ) for parameter maxResults is invalid. Expecting a value \
                 smaller than or equal to {ceiling}."
            ),
        )
        .await;

        // And the ceiling itself is served, so that refusal is about the bound too.
        let mut params = surface.beside.clone();
        params.push(param("MaxResults", &ceiling.to_string()));
        let (status, body) = op(&router, surface.action, &params).await;
        assert_eq!(
            status, 200,
            "case {:?}: the published ceiling itself is a page this surface serves, got \
             {status} with body {body}",
            surface.action
        );
    }
}
