// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE a page size outside its published range is refused with, end to end over
//! the wire.
//!
//! RULE under test: **a `maxResults` outside the range its own OPERATION accepts is refused
//! 400 with the page-size sentence that operation states — the listings of the account's
//! clusters and of the resources inside one accept the modelled one to a hundred and state
//! `maxResults needs to be between <min> and <max>`, the access-management and EKS Pod
//! Identity reads accept the same range and state `maxResults must be a number between <min>
//! and <max>.`, the published cluster-version calendar accepts zero as well — "no page
//! limit" — and states `MaxResults must be between 0 to 100`, and the account's EKS Anywhere
//! subscriptions state the ONE bound the value broke together with the page size the request
//! asked for — whichever end of the range the value lay outside.**
//!
//! Every sentence is recorded behaviour: the model declares the bounds
//! (`smithy_query(query="operation",operation="ListClusters,ListAddons,ListAccessEntries,
//! ListAccessPolicies,ListAssociatedAccessPolicies,ListPodIdentityAssociations,
//! DescribeClusterVersions,ListEksAnywhereSubscriptions")` reports every `maxResults` as
//! `@range {min: 1, max: 100}`) and the service words the refusal of a value outside them.
//! The numbers in each sentence are therefore read off the published bounds rather than
//! spelled here, and only the FIXED text is written out.
//!
//! The rows span what the rule generalises over: which listing took the page size — a
//! listing of the account's clusters, two listings of one cluster's children addressed by a
//! cluster name, the published cluster-version calendar with its own range and sentence, the
//! four reads of the access family, and the account's EKS Anywhere subscriptions with their
//! value-bearing sentence — and which end of the range the value lay outside, and how far
//! outside it lay (each bound of the accepted range is accepted, and one past each, and a
//! value far past each, is refused).

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    MAX_LIST_MAX_RESULTS, MIN_CLUSTER_VERSIONS_MAX_RESULTS, MIN_LIST_MAX_RESULTS,
};

use crate::cluster_lifecycle::REGION;
use crate::wire::{call, emulator, error_code};

/// The class this API refuses a page size outside the published range under.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The FIXED half of the page-size sentence the cluster-scope listings state; the two
/// numbers that follow are the published bounds themselves.
const PAGE_SIZE_SENTENCE_OPENING: &str = "maxResults needs to be between ";

/// The FIXED halves of the sentence the access-management and Pod Identity reads state: the
/// published bounds sit between them.
const NUMBER_RANGE_SENTENCE_OPENING: &str = "maxResults must be a number between ";
const NUMBER_RANGE_SENTENCE_CLOSING: &str = ".";

/// The FIXED text of the sentence the published cluster-version calendar states: it names the
/// member capitalised, spans the range with "to", prints the floor a page size has to be
/// above rather than the published minimum, and closes without a full stop.
const CLUSTER_VERSION_SENTENCE_OPENING: &str = "MaxResults must be between 0 to ";

/// The FIXED halves of the two sentences the EKS Anywhere subscription listing states: the
/// page size the request asked for sits after the first, and the bound the value broke after
/// the comparison.
const BROKEN_BOUND_SENTENCE_OPENING: &str = "value ";
const ABOVE_MAXIMUM_COMPARISON: &str = " for MaxResults is greater than required maximum ";
const BELOW_MINIMUM_COMPARISON: &str = " for MaxResults is less than required minimum ";

/// A cluster name no call in this suite creates: the page size is judged before the
/// cluster is resolved, so a listing of its children refuses the page rather than the
/// cluster.
const ABSENT_CLUSTER: &str = "page-size-wording-no-such-cluster";

/// The principal an access entry is addressed by, percent-encoded as one path label
/// (`ListAssociatedAccessPolicies` binds `principalArn` to `@httpLabel`).
const PRINCIPAL_LABEL: &str = "arn%3Aaws%3Aiam%3A%3A000000000000%3Arole%2Fpage-size";

/// Which of the sentences a listing states, and the range it accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wording {
    /// The listings of the account's clusters and of the resources inside one.
    ClusterScope,
    /// The access-management and EKS Pod Identity reads.
    NumberRange,
    /// The published cluster-version calendar, which accepts a page size of zero too.
    ClusterVersions,
    /// The account's EKS Anywhere subscriptions, whose sentence reports the page size the
    /// request asked for and the one bound that value broke.
    BrokenBound,
}

impl Wording {
    /// The whole sentence this wording states for a page size of `asked`, outside the range
    /// it accepts.
    fn sentence(self, asked: i64) -> String {
        match self {
            Self::ClusterScope => format!(
                "{PAGE_SIZE_SENTENCE_OPENING}{MIN_LIST_MAX_RESULTS} and {MAX_LIST_MAX_RESULTS}"
            ),
            Self::NumberRange => format!(
                "{NUMBER_RANGE_SENTENCE_OPENING}{MIN_LIST_MAX_RESULTS} and \
                 {MAX_LIST_MAX_RESULTS}{NUMBER_RANGE_SENTENCE_CLOSING}"
            ),
            Self::ClusterVersions => {
                format!("{CLUSTER_VERSION_SENTENCE_OPENING}{MAX_LIST_MAX_RESULTS}")
            }
            Self::BrokenBound if asked > MAX_LIST_MAX_RESULTS => format!(
                "{BROKEN_BOUND_SENTENCE_OPENING}{asked}{ABOVE_MAXIMUM_COMPARISON}\
                 {MAX_LIST_MAX_RESULTS}"
            ),
            Self::BrokenBound => format!(
                "{BROKEN_BOUND_SENTENCE_OPENING}{asked}{BELOW_MINIMUM_COMPARISON}\
                 {MIN_LIST_MAX_RESULTS}"
            ),
        }
    }

    /// The smallest page size the listing ACCEPTS, which is what makes one below it the
    /// value the sentence is asserted on.
    fn minimum(self) -> i64 {
        match self {
            Self::ClusterScope | Self::NumberRange | Self::BrokenBound => MIN_LIST_MAX_RESULTS,
            Self::ClusterVersions => MIN_CLUSTER_VERSIONS_MAX_RESULTS,
        }
    }
}

/// The listings this suite asks for a page of, each addressed as the model binds it, with
/// the sentence its operation states.
fn listings() -> Vec<(&'static str, String, Wording)> {
    vec![
        (
            "the account's clusters",
            "/clusters".to_string(),
            Wording::ClusterScope,
        ),
        (
            "the published cluster-version calendar",
            "/cluster-versions".to_string(),
            Wording::ClusterVersions,
        ),
        (
            "a cluster's add-ons",
            format!("/clusters/{ABSENT_CLUSTER}/addons"),
            Wording::ClusterScope,
        ),
        (
            "a cluster's node groups",
            format!("/clusters/{ABSENT_CLUSTER}/node-groups"),
            Wording::ClusterScope,
        ),
        (
            "the account's access policies",
            "/access-policies".to_string(),
            Wording::NumberRange,
        ),
        (
            "a cluster's access entries",
            format!("/clusters/{ABSENT_CLUSTER}/access-entries"),
            Wording::NumberRange,
        ),
        (
            "the access policies associated with one access entry",
            format!("/clusters/{ABSENT_CLUSTER}/access-entries/{PRINCIPAL_LABEL}/access-policies"),
            Wording::NumberRange,
        ),
        (
            "a cluster's pod identity associations",
            format!("/clusters/{ABSENT_CLUSTER}/pod-identity-associations"),
            Wording::NumberRange,
        ),
        (
            "the account's EKS Anywhere subscriptions",
            "/eks-anywhere-subscriptions".to_string(),
            Wording::BrokenBound,
        ),
    ]
}

/// RULE: a page size outside the published range earns the page-size sentence the operation
/// that took it states, with the published bounds in it.
#[tokio::test]
async fn a_page_size_outside_the_published_range_is_refused_in_its_operations_sentence() {
    let router = emulator();

    for (what, path, wording) in listings() {
        // One past each bound of the range this listing accepts, and a value far outside
        // each.
        for page_size in [
            wording.minimum() - 1,
            -MAX_LIST_MAX_RESULTS,
            MAX_LIST_MAX_RESULTS + 1,
            10 * MAX_LIST_MAX_RESULTS,
        ] {
            let expected = wording.sentence(page_size);
            let case = format!("{what} at maxResults={page_size}");
            let answer = call(
                &router,
                REGION,
                "GET",
                &format!("{path}?maxResults={page_size}"),
                "",
            )
            .await;
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {answer:?}"
            );
            let code = error_code(&answer);
            assert_eq!(
                code, INVALID_PARAMETER,
                "case {case:?}: expected {INVALID_PARAMETER}, got {code:?} in {answer:?}"
            );
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                answer.message()
            );
        }
    }
}

/// The CONTROL: each published bound itself is INSIDE the range, so the sentence above
/// reports a value outside the bounds rather than any page size at all.
#[tokio::test]
async fn each_published_bound_is_a_page_size_this_api_accepts() {
    let router = emulator();

    for page_size in [MIN_LIST_MAX_RESULTS, MAX_LIST_MAX_RESULTS] {
        for path in [
            "/clusters",
            "/access-policies",
            "/cluster-versions",
            "/eks-anywhere-subscriptions",
        ] {
            let case = format!("{path} at maxResults={page_size}");
            let answer = call(
                &router,
                REGION,
                "GET",
                &format!("{path}?maxResults={page_size}"),
                "",
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected HTTP 200 for a page size inside the published range, \
                 got {answer:?}"
            );
        }
    }
}
