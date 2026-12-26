// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a refusal of a request parameter the framework's
//! validating walk raised.
//!
//! RULE: a parameter Amazon EKS states its own refusal for is refused in THAT
//! sentence, whether the rule it broke is one the model declares or one only the
//! service enforces — the two cannot be told apart by a caller, and only one of them
//! is the contract this API publishes.
//!
//! WHERE it is worded cannot be a handler for the rules the model DOES declare: a
//! modelled `@required`, `@pattern`, `@range` or enum value set travels into the
//! operation's generated input schema, so the framework's walk refuses the value
//! before any handler runs and words it as one more constrained leaf — `Value
//! '<value>' at '<member>' failed to satisfy constraint: …`
//! (`vendor/smithy-schema-server/src/constraints.rs`). So the wording is decided in
//! the two seams a service has before a handler answers:
//!
//! * [`crate::service::EmulatedService::override_refusal`], which the walk calls with
//!   the violations it found, for the MESSAGE; and
//! * [`super::precedence`], for a request that NAMES its cluster in the body, whose
//!   refusal also carries that `clusterName` — a member of the refusal payload, which
//!   the per-service message seam cannot reach.
//!
//! The sentences themselves are not here: they belong to the parameters, so they live
//! beside the rules each one obeys, in [`crate::state`]. What lives here is the map
//! from a violation the walk describes structurally to the sentence this API publishes
//! for it, so one violated rule earns one sentence no matter which seam answers it.

use aws_smithy_schema_server::constraints::{Violation, ViolationKind};

use crate::ops::types::{
    InvalidParameterException, CLUSTER_VERSION_STATUS_VALUES, CONNECTOR_CONFIG_PROVIDER_VALUES,
    CONTROL_PLANE_EGRESS_MODE_TYPE_VALUES, LOG_TYPE_VALUES, VERSION_STATUS_VALUES,
};
use crate::state;

/// The member every listing of this service bounds its page size with
/// (`smithy_query(query="operation",operation="ListClusters")` reports `maxResults`
/// `@range {min: 1, max: 100}`).
const MAX_RESULTS_MEMBER: &str = "maxResults";

/// The members this service binds a CLUSTER NAME to, which is what makes a length
/// maximum broken on one a cluster name's own
/// ([`crate::state::MAX_CLUSTER_NAME_LEN`]): `name` on the cluster operations and
/// `clusterName` on the operations of a resource inside one.
const CLUSTER_NAME_MEMBERS: &[&str] = &["name", "clusterName"];

/// The member an add-on request names the Kubernetes namespace to install into in
/// (`AddonNamespaceConfigRequest$namespace`, reached at `namespaceConfig.namespace`).
const NAMESPACE_MEMBER: &str = "namespace";

/// The member a request carries a cluster's secret-encryption configuration in
/// (`CreateCluster$encryptionConfig`, `AssociateEncryptionConfig$encryptionConfig`,
/// both `EncryptionConfigList`).
const ENCRYPTION_CONFIG_MEMBER: &str = "encryptionConfig";

/// The number of entries `EncryptionConfigList` holds at most, as the model declares it
/// (`@length {min: 0, max: 1}`); a request carrying more asks for something this API
/// does not support ([`crate::state::MULTIPLE_ENCRYPTION_CONFIGS_UNSUPPORTED`]).
const MAX_ENCRYPTION_CONFIGS: i64 = 1;

/// The member a violation is about: the last segment of the dotted path the walk
/// spells its position with, or `None` when the position is INSIDE a collection.
///
/// A collection's element is spelled `<member>.<position>.member`
/// (`vendor/smithy-schema-server/src/constraints.rs`), so the sentences here — each of
/// which names one parameter — cannot state where in the collection the value sat. A
/// violation inside one keeps the framework's own report, which does.
fn member_of(path: &str) -> Option<&str> {
    let member = path.rsplit('.').next().unwrap_or(path);
    (member != COLLECTION_STEP && !member.bytes().all(|byte| byte.is_ascii_digit()))
        .then_some(member)
}

/// The path segment the walk marks a step from a collection into its element with.
const COLLECTION_STEP: &str = "member";

/// Whether `declared` is `value_set`, read through the generated constant for that
/// enum so this cannot disagree with the walk about what the model declares. Compared
/// as a SET: the walk states the values in the model's own order, which is not the
/// order the generated constant holds them in.
fn same_value_set(declared: &[String], value_set: &[&str]) -> bool {
    declared.len() == value_set.len()
        && value_set
            .iter()
            .all(|value| declared.iter().any(|declared| declared == value))
}

/// The sentence Amazon EKS states for the rule these violations broke, or `None` when
/// it states none — in which case the framework's own report stands, which is what
/// every other constrained leaf of this service still answers with.
///
/// Only the FIRST violation is worded: each of these sentences is about ONE parameter,
/// and the recorded service answers a request that breaks one of these rules with that
/// one sentence rather than with a list.
pub fn refusal_message(violations: &[Violation]) -> Option<String> {
    let violation = violations.first()?;
    // The sentences keyed on the ENUM a value was judged against come first: each
    // names the rejected VALUE rather than the member it arrived in, so it holds
    // wherever the model puts that member — including inside a collection, where the
    // member-named sentences below cannot reach.
    if let ViolationKind::EnumValue(declared) = &violation.kind {
        let value = violation.value.as_deref().unwrap_or_default();
        // The cluster-version catalog's support-status filter, in EITHER of the two
        // spellings the model gives it: the deprecated `status`, judged against
        // `ClusterVersionStatus`, and its replacement `versionStatus`, judged against
        // `VersionStatus`. Both name the same lifecycle state of a published Kubernetes
        // version, and this API states the one sentence for a value outside it whichever
        // member carried it — the sentence names the rejected status, not the member.
        if same_value_set(declared, CLUSTER_VERSION_STATUS_VALUES)
            || same_value_set(declared, VERSION_STATUS_VALUES)
        {
            return Some(state::cluster_version_status_message(value));
        }
        // One control-plane log type of a cluster's logging configuration.
        if same_value_set(declared, LOG_TYPE_VALUES) {
            return Some(state::unsupported_log_type_message(value));
        }
        // The provider of a connector configuration, whose refusal is worded with this
        // API's own preamble and names the member at the PATH the request spelled it at
        // ([`state::provider_must_be_one_of_message`]).
        if same_value_set(declared, CONNECTOR_CONFIG_PROVIDER_VALUES) {
            return Some(state::provider_must_be_one_of_message(
                &violation.path,
                declared,
            ));
        }
        // The control-plane egress routing mode of a cluster's network, whose refusal
        // ECHOES the rejected value and states the modes this API OFFERS rather than
        // the enum's whole value set — the member's documentation describes two of the
        // three values the enum declares, and the options a caller is told to pick from
        // are the ones Amazon EKS serves
        // ([`state::invalid_control_plane_egress_mode_message`]).
        if same_value_set(declared, CONTROL_PLANE_EGRESS_MODE_TYPE_VALUES) {
            return Some(state::invalid_control_plane_egress_mode_message(value));
        }
    }
    let member = member_of(&violation.path)?;
    match &violation.kind {
        // The sentence for a member this API requires and the request omitted,
        // whichever member it is: the general one ("The parameter <member> is
        // required.") or that member's own, where Amazon EKS publishes one
        // ([`state::parameter_required_message`]).
        ViolationKind::MissingRequiredMember => Some(state::parameter_required_message(member)),
        // A member bound to the cluster-name grammar: the violated pattern IS that
        // grammar, so this words every member of this service the model binds to it
        // and nothing else.
        ViolationKind::Pattern(pattern) if pattern == state::CLUSTER_NAME_PATTERN => {
            Some(state::parameter_invalid_characters_message(member))
        }
        // A cluster-name member past its published maximum. The maximum stated is the
        // one the model declares for that member, read off the violation.
        ViolationKind::MaxLength(maximum) if CLUSTER_NAME_MEMBERS.contains(&member) => {
            Some(state::parameter_too_long_message(member, *maximum))
        }
        // The add-on namespace, whose form is an RFC 1123 DNS LABEL: the modelled length
        // maximum is one half of that form, so a value broken on it is not a label and
        // earns the member's own sentence — the same one the handler refuses a value
        // broken on the label's character set or its first and last character with (see
        // [`crate::state::NAMESPACE_NOT_A_DNS_LABEL_MESSAGE`]). A value shorter than the
        // modelled minimum is the empty one, which is no label either.
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
            if member == NAMESPACE_MEMBER =>
        {
            Some(state::NAMESPACE_NOT_A_DNS_LABEL_MESSAGE.to_string())
        }
        // An `encryptionConfig` carrying more than one entry: what this API reports is
        // the feature limitation, not the list bound the model happens to express it
        // with ([`crate::state::MULTIPLE_ENCRYPTION_CONFIGS_UNSUPPORTED`]). Only the
        // modelled bound earns it, so a differently bounded list of some later model
        // revision keeps the framework's report.
        ViolationKind::MaxLength(maximum)
            if member == ENCRYPTION_CONFIG_MEMBER && *maximum == MAX_ENCRYPTION_CONFIGS =>
        {
            Some(state::MULTIPLE_ENCRYPTION_CONFIGS_UNSUPPORTED.to_string())
        }
        // A page size outside its bounds. The bound the value broke is compared
        // against the published one, so a differently bounded member of some later
        // model revision falls through to the framework's report rather than being
        // told a bound it does not have.
        ViolationKind::MinValue(min)
            if member == MAX_RESULTS_MEMBER
                && min.as_str() == state::MIN_LIST_MAX_RESULTS.to_string() =>
        {
            Some(state::max_results_range_message())
        }
        ViolationKind::MaxValue(max)
            if member == MAX_RESULTS_MEMBER
                && max.as_str() == state::MAX_LIST_MAX_RESULTS.to_string() =>
        {
            Some(state::max_results_range_message())
        }
        // Every member judged by an enum's value set that this API states no sentence
        // of its own for: the sentence names the member by its OWN name and the values it
        // accepts, both read off the violation, so they are the set the model declares, in
        // the order it declares them. A member nested in a structure is named by that
        // member alone — the recorded refusal of an `accessConfig.authenticationMode`
        // outside its set names `authenticationMode` and no parent.
        //
        // The two members whose sentence is their operation's own — a capability
        // `type` and an add-on `resolveConflicts` — never reach this seam: both are
        // answered before dispatch, in the sentence that operation states (see
        // [`super::off_enum_member_contract`]).
        ViolationKind::EnumValue(declared) => {
            Some(state::value_must_be_one_of_message(member, declared))
        }
        _ => None,
    }
}

/// The refusal a listing's `maxResults` outside its published bounds earns, in the
/// sentence the SERVED operation states for that parameter, or `None` when that is not
/// what the walk refused.
///
/// `maxResults` travels in the QUERY STRING (`@httpQuery`), so it is part of the
/// request's own addressing rather than of a body: Amazon EKS answers a page size
/// outside its bounds before it resolves the resource the request is addressed to, and
/// the refusal carries the sentence ALONE — no cluster is named, because the complaint
/// is about the page the caller asked for and not about any resource (see
/// [`super::precedence`] for where in the order this is answered).
///
/// WHICH sentence is a fact about the operation, not about the member: this API words the
/// page-size bound one way on the listings of a cluster and of the resources inside one
/// ([`state::max_results_range_message`]), another on the access-management and Pod
/// Identity reads ([`state::max_results_number_range_message`]), a third on the
/// published cluster-version calendar ([`state::cluster_versions_max_results_message`]) and
/// a fourth, value-bearing one on the EKS Anywhere subscription listing
/// ([`state::max_results_above_maximum_message`]), over the same modelled bound. That is why
/// it is worded HERE, where the served operation is known, rather than in the per-service
/// message seam, which is handed violations and no operation identity (see
/// [`crate::service::EmulatedService::override_refusal`]). The reads that state a contract of
/// their own never reach this seam at all: their page size is answered before dispatch
/// ([`page_size_contract`]).
pub fn page_size_refusal(
    operation: &str,
    violations: &[Violation],
) -> Option<InvalidParameterException> {
    let violation = violations.first()?;
    if member_of(&violation.path)? != MAX_RESULTS_MEMBER {
        return None;
    }
    // Only the published bounds earn the published sentence: the same comparison
    // `refusal_message` makes, so a differently bounded member of some later model
    // revision keeps the framework's report rather than being told a bound it does not
    // have.
    let message = match &violation.kind {
        ViolationKind::MinValue(min) if min.as_str() == state::MIN_LIST_MAX_RESULTS.to_string() => {
            page_size_message(operation)
        }
        ViolationKind::MaxValue(max) if max.as_str() == state::MAX_LIST_MAX_RESULTS.to_string() => {
            page_size_message(operation)
        }
        _ => return None,
    };
    Some(InvalidParameterException {
        message: Some(message),
        ..Default::default()
    })
}

/// The page-size contract one operation of this API states for itself: the page sizes it
/// ACCEPTS, and how it words a refusal of one outside them (see [`page_size_contract`]).
pub type PageSizeContract = (::std::ops::RangeInclusive<i64>, PageSizeWording);

/// How an operation that states a page-size contract of its own WORDS a refusal of a page
/// size outside the range it accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageSizeWording {
    /// The access-management and EKS Pod Identity reads'
    /// ([`state::max_results_number_range_message`]).
    NumberRange,
    /// The published cluster-version calendar's
    /// ([`state::cluster_versions_max_results_message`]).
    ClusterVersions,
    /// The EKS Anywhere subscription listing's, which states the ONE bound the value broke
    /// and the page size the request asked for
    /// ([`state::max_results_above_maximum_message`] and
    /// [`state::max_results_below_minimum_message`]).
    BrokenBound,
}

impl PageSizeWording {
    /// The sentence this wording states for a page size of `asked`, outside the range the
    /// operation accepts.
    pub fn sentence(self, asked: i64) -> String {
        match self {
            Self::NumberRange => state::max_results_number_range_message(),
            Self::ClusterVersions => state::cluster_versions_max_results_message(),
            // The bound the value broke, one end at a time: a page size past the maximum is
            // reported against the maximum, and one below the minimum against the minimum.
            Self::BrokenBound if asked > state::MAX_LIST_MAX_RESULTS => {
                state::max_results_above_maximum_message(asked)
            }
            Self::BrokenBound => state::max_results_below_minimum_message(asked),
        }
    }
}

/// The listings that state the page-size bound in the access-management family's own
/// sentence ([`state::max_results_number_range_message`]): the reads of this API's access
/// entries and access policies, and of its EKS Pod Identity associations. Every other
/// listing states [`state::max_results_range_message`].
const NUMBER_RANGE_PAGE_SIZE_READS: &[&str] = &[
    "ListAccessEntries",
    "ListAccessPolicies",
    "ListAssociatedAccessPolicies",
    "ListPodIdentityAssociations",
];

/// Whether `operation` is one of those reads.
pub fn states_the_number_range_page_size(operation: &str) -> bool {
    NUMBER_RANGE_PAGE_SIZE_READS.contains(&operation)
}

/// The page-size contract `operation` states for itself: the page sizes it ACCEPTS and
/// how it words a refusal of one outside them — and `None` for an operation whose
/// page size is judged by the modelled bound and worded by the seams above.
///
/// Three readings sit here, all facts about the OPERATION rather than about the member:
///
/// * the access-management and EKS Pod Identity reads accept the modelled range and word
///   the refusal their own way ([`state::max_results_number_range_message`]);
/// * the published cluster-version calendar accepts a WIDER range than its member
///   declares — a page size of [`state::MIN_CLUSTER_VERSIONS_MAX_RESULTS`] asks for no
///   page limit and is answered the whole calendar — and states its own sentence for one
///   outside it ([`state::cluster_versions_max_results_message`]). Its page size carries
///   no modelled `@range` at all (`smithy-model/LOCAL-ADDITIONS.md`), so this contract is
///   the only bound it is held to and no second check can refuse what it accepts;
/// * the EKS Anywhere subscription listing accepts the modelled range and words the refusal
///   with the page size the request asked for and the ONE bound that value broke
///   ([`PageSizeWording::BrokenBound`]), which is why a wording is rendered from the asked-for
///   page size rather than stated as fixed text.
///
/// Read by [`super::page_size_sentence`], which answers such a request before dispatch
/// from the page size on the REQUEST LINE.
pub fn page_size_contract(operation: &str) -> Option<PageSizeContract> {
    if states_the_number_range_page_size(operation) {
        return Some((
            state::MIN_LIST_MAX_RESULTS..=state::MAX_LIST_MAX_RESULTS,
            PageSizeWording::NumberRange,
        ));
    }
    if operation == CLUSTER_VERSIONS_LISTING {
        return Some((
            state::MIN_CLUSTER_VERSIONS_MAX_RESULTS..=state::MAX_LIST_MAX_RESULTS,
            PageSizeWording::ClusterVersions,
        ));
    }
    if operation == EKS_ANYWHERE_SUBSCRIPTIONS_LISTING {
        return Some((
            state::MIN_LIST_MAX_RESULTS..=state::MAX_LIST_MAX_RESULTS,
            PageSizeWording::BrokenBound,
        ));
    }
    None
}

/// The operation whose page size is held to a range of its own (see
/// [`page_size_contract`]).
const CLUSTER_VERSIONS_LISTING: &str = "DescribeClusterVersions";

/// The operation whose page-size refusal states the page size the request asked for (see
/// [`page_size_contract`]).
const EKS_ANYWHERE_SUBSCRIPTIONS_LISTING: &str = "ListEksAnywhereSubscriptions";

/// The page-size sentence `operation` states.
pub fn page_size_message(operation: &str) -> String {
    if states_the_number_range_page_size(operation) {
        state::max_results_number_range_message()
    } else {
        state::max_results_range_message()
    }
}

/// The refusal an operation that names the cluster it acts on in its BODY —
/// `CreateCluster` and `RegisterCluster`, the two that mint a cluster record under a
/// `name` member — answers a parameter the walk refused with: Amazon EKS's own sentence
/// for the rule it broke, and — for the rules whose refusal names it — the
/// `clusterName` the request asked for.
///
/// `None` when this API states no sentence for that rule, which leaves the request to
/// the modelled operation and the framework's own report — the answer it has always
/// given for one.
///
/// WHICH refusals name the cluster is recorded behaviour: the ones stated in the
/// parameter family of sentences ("The parameter … is required.", the grammar's and
/// the length maximum's) carry the `clusterName` the request supplied, while the
/// value-set sentence ([`state::value_must_be_one_of_message`]) names only the member
/// it is about. A request that supplied no name — the omitted `name` this same
/// function words the refusal of — names no cluster in its refusal either.
pub fn cluster_name_parameter_refusal(
    violations: &[Violation],
    requested_name: &str,
) -> Option<InvalidParameterException> {
    let message = refusal_message(violations)?;
    let names_cluster = !matches!(violations.first()?.kind, ViolationKind::EnumValue(_));
    Some(InvalidParameterException {
        cluster_name: (names_cluster && !requested_name.is_empty())
            .then(|| requested_name.to_string()),
        message: Some(message),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: a page size outside the published bounds earns the sentence the SERVED
    /// operation states for that parameter — the cluster-scope wording on the listings of
    /// the account's clusters and of the resources inside one, and the number-range wording
    /// on the access-management and Pod Identity reads — whichever end of the range the
    /// value lay outside; a bound that is not the published one earns neither.
    ///
    /// The operations that state a page-size CONTRACT of their own never reach this seam:
    /// their page size is answered before dispatch, which the table below this one covers.
    #[test]
    fn the_page_size_sentence_is_the_one_the_served_operation_states() {
        // (case, the operation, the sentence it states)
        let rows: Vec<(&str, &str, String)> = vec![
            (
                "a listing of the account's clusters",
                "ListClusters",
                state::max_results_range_message(),
            ),
            (
                "a listing of one cluster's node groups",
                "ListNodegroups",
                state::max_results_range_message(),
            ),
            (
                "a listing of one cluster's add-ons",
                "ListAddons",
                state::max_results_range_message(),
            ),
            (
                "a read of one cluster's access entries",
                "ListAccessEntries",
                state::max_results_number_range_message(),
            ),
            (
                "a read of the account's access policies",
                "ListAccessPolicies",
                state::max_results_number_range_message(),
            ),
            (
                "a read of one access entry's associated policies",
                "ListAssociatedAccessPolicies",
                state::max_results_number_range_message(),
            ),
            (
                "a read of one cluster's pod identity associations",
                "ListPodIdentityAssociations",
                state::max_results_number_range_message(),
            ),
        ];
        for (case, operation, expected) in rows {
            for (end, kind) in [
                (
                    "below the minimum",
                    ViolationKind::MinValue(state::MIN_LIST_MAX_RESULTS.to_string()),
                ),
                (
                    "above the maximum",
                    ViolationKind::MaxValue(state::MAX_LIST_MAX_RESULTS.to_string()),
                ),
            ] {
                let refused = page_size_refusal(
                    operation,
                    &[violation("maxResults", kind, Some("101"))],
                );
                assert_eq!(
                    refused.as_ref().and_then(|refusal| refusal.message.as_deref()),
                    Some(expected.as_str()),
                    "case {case:?} ({operation}, {end}): expected {expected:?}, got {refused:?}"
                );
            }
        }

        // Nothing else is answered here: another member's range, and a bound this model
        // does not publish.
        for (case, path, kind) in [
            (
                "another member's range",
                "diskSize",
                ViolationKind::MinValue("1".to_string()),
            ),
            (
                "a maximum this model does not publish",
                "maxResults",
                ViolationKind::MaxValue("1000".to_string()),
            ),
        ] {
            let refused =
                page_size_refusal("ListAccessEntries", &[violation(path, kind, Some("0"))]);
            assert!(
                refused.is_none(),
                "case {case:?}: expected the framework's report, got {refused:?}"
            );
        }
    }

    /// RULE: an operation that states a page-size contract of its own holds the page size to
    /// the range IT accepts and words a refusal in ITS sentence — which, where that sentence
    /// is value-bearing, states the page size the request asked for and the one bound that
    /// value broke.
    ///
    /// The rows span what the rule generalises over: which operation stated the contract (one
    /// of each wording, and one that states none), which end of its range the value lay
    /// outside, and how far outside it lay.
    #[test]
    fn an_operation_with_its_own_contract_words_the_page_size_it_was_asked_for() {
        // (case, the operation, the page sizes it accepts, the sentence per asked-for size)
        type Sentence = fn(i64) -> String;
        let number_range: Sentence = |_| state::max_results_number_range_message();
        let cluster_versions: Sentence = |_| state::cluster_versions_max_results_message();
        let rows: Vec<(&str, &str, ::std::ops::RangeInclusive<i64>, Sentence)> = vec![
            (
                "a read of one cluster's access entries",
                "ListAccessEntries",
                state::MIN_LIST_MAX_RESULTS..=state::MAX_LIST_MAX_RESULTS,
                number_range,
            ),
            (
                "a read of one cluster's pod identity associations",
                "ListPodIdentityAssociations",
                state::MIN_LIST_MAX_RESULTS..=state::MAX_LIST_MAX_RESULTS,
                number_range,
            ),
            (
                "the published cluster-version calendar",
                "DescribeClusterVersions",
                state::MIN_CLUSTER_VERSIONS_MAX_RESULTS..=state::MAX_LIST_MAX_RESULTS,
                cluster_versions,
            ),
            (
                "the account's EKS Anywhere subscriptions",
                "ListEksAnywhereSubscriptions",
                state::MIN_LIST_MAX_RESULTS..=state::MAX_LIST_MAX_RESULTS,
                broken_bound_sentence,
            ),
        ];

        for (case, operation, accepted, sentence) in rows {
            let contract = page_size_contract(operation)
                .unwrap_or_else(|| panic!("case {case:?}: {operation} states a contract"));
            assert_eq!(
                contract.0, accepted,
                "case {case:?} ({operation}): expected the range {accepted:?}, got {:?}",
                contract.0
            );
            // Every page size outside that range, at both ends and at two distances from
            // each: the wording renders the value it was asked about.
            for asked in [
                contract.0.start() - 1,
                contract.0.start() - 10 * state::MAX_LIST_MAX_RESULTS,
                contract.0.end() + 1,
                10 * contract.0.end(),
            ] {
                let expected = sentence(asked);
                let stated = contract.1.sentence(asked);
                assert_eq!(
                    stated, expected,
                    "case {case:?} ({operation}, maxResults={asked}): expected {expected:?}, \
                     got {stated:?}"
                );
            }
        }

        // An operation that states no contract of its own is judged by the modelled bound
        // and worded by the seams above.
        for operation in ["ListClusters", "ListNodegroups", "DescribeAddonVersions"] {
            assert!(
                page_size_contract(operation).is_none(),
                "case {operation}: expected no contract of its own"
            );
        }
    }

    /// The sentence the value-bearing wording states for `asked`: the ONE bound that value
    /// broke, with the value itself.
    fn broken_bound_sentence(asked: i64) -> String {
        if asked > state::MAX_LIST_MAX_RESULTS {
            state::max_results_above_maximum_message(asked)
        } else {
            state::max_results_below_minimum_message(asked)
        }
    }

    /// RULE: a member this API requires and the request omitted earns EKS's
    /// required-parameter sentence, whichever member it is.
    #[test]
    fn an_omitted_required_member_earns_the_required_sentence() {
        for member in ["name", "roleArn", "resourcesVpcConfig", "clusterName"] {
            let refused = refusal_message(&[violation(
                member,
                ViolationKind::MissingRequiredMember,
                None,
            )]);
            assert_eq!(
                refused.as_deref(),
                Some(state::parameter_required_message(member).as_str()),
                "case {member:?}: expected the required sentence, got {refused:?}"
            );
        }
    }

    /// RULE: a value outside the cluster-name grammar earns EKS's invalid-characters
    /// sentence naming the member it arrived in — and a pattern that is NOT that
    /// grammar earns the framework's report instead.
    #[test]
    fn a_value_outside_the_cluster_name_grammar_earns_the_characters_sentence() {
        for (member, value) in [("name", "probe cluster"), ("name", "-leading")] {
            let refused = refusal_message(&[violation(
                member,
                ViolationKind::Pattern(state::CLUSTER_NAME_PATTERN.to_string()),
                Some(value),
            )]);
            assert_eq!(
                refused.as_deref(),
                Some(state::parameter_invalid_characters_message(member).as_str()),
                "case {value:?}: expected the invalid-characters sentence, got {refused:?}"
            );
        }

        assert_eq!(
            refusal_message(&[violation(
                "configurationValues",
                ViolationKind::Pattern("^[0-9]+$".to_string()),
                Some("x"),
            )]),
            None,
            "a pattern that is not the cluster-name grammar keeps the framework's report"
        );
    }

    /// RULE: a page size outside the published bounds earns EKS's range sentence,
    /// whichever end it broke; a bound that is not the published one does not.
    #[test]
    fn a_page_size_outside_the_bounds_earns_the_range_sentence() {
        let expected = state::max_results_range_message();
        for (case, kind) in [
            (
                "below the minimum",
                ViolationKind::MinValue(state::MIN_LIST_MAX_RESULTS.to_string()),
            ),
            (
                "above the maximum",
                ViolationKind::MaxValue(state::MAX_LIST_MAX_RESULTS.to_string()),
            ),
        ] {
            let refused = refusal_message(&[violation("maxResults", kind, Some("101"))]);
            assert_eq!(
                refused.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the range sentence, got {refused:?}"
            );
        }

        for (case, path, kind) in [
            (
                "another member's range",
                "diskSize",
                ViolationKind::MinValue("1".to_string()),
            ),
            (
                "a maximum this model does not publish",
                "maxResults",
                ViolationKind::MaxValue("1000".to_string()),
            ),
        ] {
            assert_eq!(
                refusal_message(&[violation(path, kind, Some("0"))]),
                None,
                "case {case:?}: expected the framework's report"
            );
        }
    }

    /// RULE: the catalog's support-status filter earns EKS's own sentence naming the
    /// rejected value, in either modelled spelling of that filter; so does a control-plane
    /// log type, wherever it sits; another enum member earns the sentence naming it and the
    /// values it accepts.
    #[test]
    fn an_out_of_set_status_filter_earns_the_status_sentence() {
        // The walk states the value set in the MODEL's order, which is not the order
        // the generated constant holds; both are the same set. The rows span the two
        // spellings the model gives this filter, each with its own value set
        // (`smithy_query(query="shape", shape="ClusterVersionStatus,VersionStatus")`).
        let spellings: [(&str, Vec<String>); 2] = [
            (
                "status",
                ["unsupported", "standard-support", "extended-support"]
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect(),
            ),
            (
                "versionStatus",
                ["UNSUPPORTED", "STANDARD_SUPPORT", "EXTENDED_SUPPORT"]
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect(),
            ),
        ];
        for (member, declared) in spellings {
            for value in [
                "standard_support",
                "STANDARD-SUPPORT",
                "RETIRED_SUPPORT",
                "",
                "bogus",
            ] {
                let refused = refusal_message(&[violation(
                    member,
                    ViolationKind::EnumValue(declared.clone()),
                    Some(value),
                )]);
                assert_eq!(
                    refused.as_deref(),
                    Some(state::cluster_version_status_message(value).as_str()),
                    "case {member}={value:?}: expected the status sentence, got {refused:?}"
                );
            }
        }

        // A log type is judged inside two nested lists, so its sentence has to hold
        // for a position the member-named sentences cannot name.
        let log_types: Vec<String> = LOG_TYPE_VALUES
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        for value in ["API", "AUDIT", "nothing"] {
            let refused = refusal_message(&[violation(
                "logging.clusterLogging.1.member.types.1.member",
                ViolationKind::EnumValue(log_types.clone()),
                Some(value),
            )]);
            assert_eq!(
                refused.as_deref(),
                Some(state::unsupported_log_type_message(value).as_str()),
                "case {value:?}: expected the log-type sentence, got {refused:?}"
            );
        }

        // And a member NESTED in a structure is named by its OWN name, not by the path the
        // request spelled it at — except where this API words that member's refusal itself,
        // which the connector's provider does (asserted over its real value set below).
        assert_eq!(
            refusal_message(&[violation(
                "accessConfig.authenticationMode",
                ViolationKind::EnumValue(
                    ["API", "API_AND_CONFIG_MAP", "CONFIG_MAP"]
                        .iter()
                        .map(|value| (*value).to_string())
                        .collect()
                ),
                Some("api"),
            )])
            .as_deref(),
            Some("authenticationMode must be one of [API, API_AND_CONFIG_MAP, CONFIG_MAP]"),
            "a nested enum member is named by the member alone"
        );

        // The connector's provider carries its own sentence: the preamble, the member at
        // the path it arrived at, and the values the model declares for it.
        let providers: Vec<String> = ["EKS_ANYWHERE", "ANTHOS", "GKE"]
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        assert_eq!(
            refusal_message(&[violation(
                "connectorConfig.provider",
                ViolationKind::EnumValue(
                    CONNECTOR_CONFIG_PROVIDER_VALUES
                        .iter()
                        .map(|value| (*value).to_string())
                        .collect()
                ),
                Some("eks_anywhere"),
            )])
            .as_deref(),
            Some(
                state::provider_must_be_one_of_message(
                    "connectorConfig.provider",
                    &CONNECTOR_CONFIG_PROVIDER_VALUES
                        .iter()
                        .map(|value| (*value).to_string())
                        .collect::<Vec<String>>()
                )
                .as_str()
            ),
            "the connector's provider is named at its path, after this API's preamble"
        );
        // A set that is NOT that enum's keeps the sentence every other value-set member
        // earns, so the preamble belongs to the member rather than to the word "provider".
        assert_eq!(
            refusal_message(&[violation(
                "connectorConfig.provider",
                ViolationKind::EnumValue(providers.clone()),
                Some("eks_anywhere"),
            )])
            .as_deref(),
            Some("provider must be one of [EKS_ANYWHERE, ANTHOS, GKE]"),
            "another nested enum member is named by the member alone"
        );

        // A value INSIDE a collection, judged against an enum this API states no
        // sentence of its own for, keeps the framework's report: these sentences name
        // one parameter and cannot say which element of a list it was.
        assert_eq!(
            refusal_message(&[violation(
                "filter.categories.1.member",
                ViolationKind::EnumValue(vec!["UPGRADE_READINESS".to_string()]),
                Some("COST_OPTIMIZATION"),
            )]),
            None,
            "a violation inside a collection keeps the framework's report"
        );
    }

    /// RULE: the refusal of a request that names its cluster in the body carries that
    /// name beside the sentence — and names none when the request named none.
    #[test]
    fn a_create_refusal_names_the_requested_cluster() {
        let violations = vec![violation(
            "name",
            ViolationKind::Pattern(state::CLUSTER_NAME_PATTERN.to_string()),
            Some("probe cluster"),
        )];
        let refusal = cluster_name_parameter_refusal(&violations, "probe cluster")
            .expect("a pattern violation is worded");
        assert_eq!(
            refusal.cluster_name.as_deref(),
            Some("probe cluster"),
            "expected the requested name, got {:?}",
            refusal.cluster_name
        );
        assert_eq!(
            refusal.message.as_deref(),
            Some(state::parameter_invalid_characters_message("name").as_str()),
            "expected the invalid-characters sentence, got {:?}",
            refusal.message
        );

        let omitted = vec![violation(
            "name",
            ViolationKind::MissingRequiredMember,
            None,
        )];
        let refusal =
            cluster_name_parameter_refusal(&omitted, "").expect("an omitted required member is worded");
        assert_eq!(
            refusal.cluster_name, None,
            "a request that named no cluster names none in its refusal, got {:?}",
            refusal.cluster_name
        );
        assert_eq!(
            refusal.message.as_deref(),
            Some(state::parameter_required_message("name").as_str()),
            "expected the required sentence, got {:?}",
            refusal.message
        );

        assert!(
            cluster_name_parameter_refusal(
                &[violation(
                    "tags",
                    ViolationKind::MaxLength(50),
                    Some("{}"),
                )],
                "probe",
            )
            .is_none(),
            "a rule this API states no sentence for keeps the framework's report"
        );

        // The value-set sentence names the member it is about and no cluster.
        let value_set = cluster_name_parameter_refusal(
            &[violation(
                "authenticationMode",
                ViolationKind::EnumValue(vec!["API".to_string()]),
                Some("api"),
            )],
            "probe",
        )
        .expect("a value outside an enum's set is worded");
        assert_eq!(
            value_set.cluster_name, None,
            "the value-set refusal names no cluster, got {:?}",
            value_set.cluster_name
        );
    }

    /// RULE: a cluster-name member past its published maximum earns EKS's length
    /// sentence, naming the member and the maximum the model states for it.
    #[test]
    fn a_cluster_name_past_its_maximum_earns_the_length_sentence() {
        for member in CLUSTER_NAME_MEMBERS {
            let refused = refusal_message(&[violation(
                member,
                ViolationKind::MaxLength(state::MAX_CLUSTER_NAME_LEN as i64),
                Some("c".repeat(state::MAX_CLUSTER_NAME_LEN + 1).as_str()),
            )]);
            assert_eq!(
                refused.as_deref(),
                Some(
                    state::parameter_too_long_message(
                        member,
                        state::MAX_CLUSTER_NAME_LEN as i64
                    )
                    .as_str()
                ),
                "case {member:?}: expected the length sentence, got {refused:?}"
            );
        }

        assert_eq!(
            refusal_message(&[violation(
                "tags",
                ViolationKind::MaxLength(50),
                Some("{}"),
            )]),
            None,
            "a length maximum on a member that carries no cluster name keeps the \
             framework's report"
        );
    }

    /// RULE: the add-on namespace is judged as an RFC 1123 DNS label, so a value broken
    /// on the modelled length bound earns that member's own sentence rather than the
    /// framework's constrained-leaf report.
    #[test]
    fn an_add_on_namespace_outside_the_label_form_earns_the_label_sentence() {
        // (case, the violated bound, the value as sent)
        let rows: [(&str, ViolationKind, String); 3] = [
            (
                "past the modelled maximum",
                ViolationKind::MaxLength(state::MAX_DNS_LABEL_LEN as i64),
                "n".repeat(state::MAX_DNS_LABEL_LEN + 1),
            ),
            (
                "far past the modelled maximum",
                ViolationKind::MaxLength(state::MAX_DNS_LABEL_LEN as i64),
                "n".repeat(state::MAX_DNS_LABEL_LEN * 4),
            ),
            (
                "below the modelled minimum, which is the empty value",
                ViolationKind::MinLength(1),
                String::new(),
            ),
        ];

        for (case, kind, value) in rows {
            let refused = refusal_message(&[violation(
                "namespaceConfig.namespace",
                kind,
                Some(value.as_str()),
            )]);
            assert_eq!(
                refused.as_deref(),
                Some(state::NAMESPACE_NOT_A_DNS_LABEL_MESSAGE),
                "case {case:?}: expected the DNS-label sentence, got {refused:?}"
            );
            assert!(
                value.is_empty() || refused.is_none_or(|reported| !reported.contains(&value)),
                "case {case:?}: the sentence echoes no value of the request"
            );
        }
    }

    /// RULE: an `encryptionConfig` carrying more than the one entry this API supports is
    /// refused as the feature limitation it is, wherever the member sits; another list's
    /// bound keeps the framework's report.
    #[test]
    fn a_second_encryption_config_earns_the_unsupported_sentence() {
        // The member arrives at the same path in both operations that carry it, so the
        // rows vary along the SUBMITTED SIZE the walk reports, which the sentence does
        // not state.
        for submitted in ["2 items", "3 items", "7 items"] {
            let refused = refusal_message(&[violation(
                "encryptionConfig",
                ViolationKind::MaxLength(MAX_ENCRYPTION_CONFIGS),
                Some(submitted),
            )]);
            assert_eq!(
                refused.as_deref(),
                Some(state::MULTIPLE_ENCRYPTION_CONFIGS_UNSUPPORTED),
                "case {submitted:?}: expected the unsupported sentence, got {refused:?}"
            );
        }

        for (case, path, kind) in [
            (
                "a bound this model does not publish for the member",
                "encryptionConfig",
                ViolationKind::MaxLength(5),
            ),
            (
                "another list bounded at one entry",
                "accessConfig",
                ViolationKind::MaxLength(MAX_ENCRYPTION_CONFIGS),
            ),
        ] {
            assert_eq!(
                refusal_message(&[violation(path, kind, Some("2 items"))]),
                None,
                "case {case:?}: expected the framework's report"
            );
        }
    }
}
