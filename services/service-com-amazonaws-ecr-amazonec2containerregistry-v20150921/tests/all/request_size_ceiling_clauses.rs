// SPDX-License-Identifier: CC0-1.0

//! The CEILING on how much one call may carry, and how this registry words a request that
//! goes past it.
//!
//! A ceiling is a limit on the CALL rather than on the well-formedness of one value: how
//! many repository names a read may batch over, how long a policy document may run to. ECR
//! polices it in its own code, and states such a refusal against the VALUE it publishes —
//! the list of repository names, the policy document — rather than against the member the
//! request spells it in, with the requirement as a sentence of its own:
//! `Invalid parameter at 'RepositoryNameList' failed to satisfy constraint: 'Must have
//! length less than or equal to <the modelled maximum>'`, and no `Member` in front of it.
//!
//! The other half of the rule is what KEEPS the model-driven walk's clause: every other
//! constraint of those same members — the minimum number of names a read admits — and the
//! maximum of every value class ECR publishes no name for, each stated under the member path
//! the walk reported and in the walk's own `Member must …` wording. A member NAME is not the
//! class: the list of names the scanning batch carries is a modelled class of its own, spelled
//! under the same `repositoryNames` as the listing's and bounded differently, and its ceiling
//! is the walk's to state.
//!
//! The rows span the class rather than the one request that showed it: each operation that
//! carries one of these values, each value's own modelled maximum, and for every one of them
//! the published bound itself as well as one past it.
//!
//! The wire harness is `crate::wire`'s: every case goes through the router, so each row
//! exercises routing, deserialization and the refusal seam — the path a client takes.

use serde_json::{json, Value};

use crate::wire::{call, emulator, Answer};

/// The error code ECR states an input it will not accept with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The template every refused parameter of this service is stated in, spelled out here
/// rather than imported so a wrong frame in the implementation fails these tests.
fn clause(parameter: &str, constraint: &str) -> String {
    format!("Invalid parameter at '{parameter}' failed to satisfy constraint: '{constraint}'")
}

/// The requirement a value past its ceiling failed, as ECR states it: a sentence of its own,
/// with no `Member` in front of it.
fn ceiling_requirement(limit: usize) -> String {
    format!("Must have length less than or equal to {limit}")
}

/// The requirement the model-driven walk states for the same bound, about the `Member` whose
/// value broke it — what every member outside the ceiling rule is refused with.
fn walk_requirement(bound: &str, limit: usize) -> String {
    format!("Member must have length {bound} than or equal to {limit}")
}

/// A list of `count` well-formed repository names, which is the only thing varied: every
/// name admits the naming grammar, so what a refusal is about is the SIZE of the list.
fn names(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!(format!("app-{index:04}")))
            .collect(),
    )
}

/// A `policyText` of exactly `size` characters. Not a policy document: a ceiling is judged at
/// the boundary, before any handler reads the value, so what the characters spell cannot
/// matter to the clause under test.
fn policy_of_size(size: usize) -> Value {
    json!("p".repeat(size))
}

/// A repository name this registry would accept, for the writers whose other members must be
/// well formed so the clause under test is the only one stated.
const REPOSITORY: &str = "platform/ceiling";

/// The published maximum of `RepositoryNameList`, the list `DescribeRepositories` batches
/// over (`smithy_query(query="operation", operation="DescribeRepositories")`:
/// `repositoryNames` targets `RepositoryNameList`, `@length(min: 1, max: 100)`).
const MAX_DESCRIBED_NAMES: usize = 100;

/// The published maximum of `ScanningConfigurationRepositoryNameList`, the same list of names
/// as `BatchGetRepositoryScanningConfiguration` batches over
/// (`smithy_query(query="operation", operation="BatchGetRepositoryScanningConfiguration")`:
/// `@length(min: 1, max: 25)`).
const MAX_SCANNED_NAMES: usize = 25;

/// The published maximum of a resource policy document, which this model spells for both
/// scopes alike (`smithy_query(query="operation", operation="SetRepositoryPolicy")`:
/// `policyText` targets `RepositoryPolicyText`, `@length(min: 0, max: 10240)`;
/// `operation="PutRegistryPolicy"`: `RegistryPolicyText`, the same bound).
const MAX_POLICY_TEXT: usize = 10240;

/// The published maximum of a repository creation template's `description`
/// (`smithy_query(query="operation", operation="CreateRepositoryCreationTemplate")`:
/// `description` targets `RepositoryTemplateDescription`, `@length(min: 0, max: 256)`) — a
/// member whose value ECR publishes no name for, so its ceiling is the walk's to state.
const MAX_TEMPLATE_DESCRIPTION: usize = 256;

/// The request `CreateRepositoryCreationTemplate` takes with a `description` of `size`
/// characters: its two required members well formed, so the description is the only member at
/// fault.
fn template_with_description(size: usize) -> Value {
    json!({
        "prefix": "platform/ceiling",
        "appliedFor": ["REPLICATION"],
        "description": "d".repeat(size),
    })
}

/// The answer to one call, asserted to be this service's client-input refusal.
async fn refusal(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> String {
    let answer = call(router, operation, request).await;
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400 from {operation}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        INVALID_PARAMETER,
        "case {case:?}: expected {INVALID_PARAMETER} from {operation}, got {:?}",
        answer.body
    );
    answer.message().to_string()
}

/// One value past its published ceiling is refused against the value ECR publishes, with the
/// requirement stated as a sentence of its own.
///
/// The rows differ along what the rule generalises over: which value carries the ceiling (a
/// list of repository names, a policy document), which operation carries it, and which
/// maximum the model declares for that operation's own spelling of the value.
#[tokio::test]
async fn a_value_past_its_ceiling_is_refused_against_the_published_value() {
    // (case, operation, the request one past the ceiling, the published value, the maximum)
    let rows: Vec<(&str, &str, Value, &str, usize)> = vec![
        (
            "one name past the listing's ceiling",
            "DescribeRepositories",
            json!({ "repositoryNames": names(MAX_DESCRIBED_NAMES + 1) }),
            "RepositoryNameList",
            MAX_DESCRIBED_NAMES,
        ),
        (
            "one character past the repository policy's ceiling",
            "SetRepositoryPolicy",
            json!({
                "repositoryName": REPOSITORY,
                "policyText": policy_of_size(MAX_POLICY_TEXT + 1),
            }),
            "PolicyText",
            MAX_POLICY_TEXT,
        ),
        (
            "one character past the registry policy's ceiling",
            "PutRegistryPolicy",
            json!({ "policyText": policy_of_size(MAX_POLICY_TEXT + 1) }),
            "PolicyText",
            MAX_POLICY_TEXT,
        ),
        (
            "well past the registry policy's ceiling, so no one length is the rule",
            "PutRegistryPolicy",
            json!({ "policyText": policy_of_size(MAX_POLICY_TEXT * 2) }),
            "PolicyText",
            MAX_POLICY_TEXT,
        ),
    ];

    let router = emulator();
    for (case, operation, request, published, limit) in rows {
        let expected = clause(published, &ceiling_requirement(limit));
        let message = refusal(&router, case, operation, &request).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected the ceiling clause {expected:?}, got {message:?}"
        );
    }
}

/// The published bound ITSELF is not past the ceiling: a call carrying exactly as much as the
/// model admits is never answered the ceiling clause, and where the value is nothing but its
/// size the call is not refused as an invalid parameter at all.
///
/// The rows differ along the same axes as the refusals above — which value, which operation,
/// which modelled maximum — so each bound is exercised from the admitted side too. A row whose
/// value also has CONTENT the operation reads (a policy document, which these rows fill with
/// characters rather than with a policy) is still refused for that content, under the same
/// published name with a constraint of its own — which is exactly why the ceiling is asserted
/// by its REQUIREMENT and not merely by the parameter it names.
#[tokio::test]
async fn the_published_bound_itself_is_not_past_the_ceiling() {
    // (case, operation, the request carrying exactly the maximum, the maximum, whether the
    // value is nothing but its size — a list of well-formed names, which nothing else refuses)
    let rows: Vec<(&str, &str, Value, usize, bool)> = vec![
        (
            "the most names the listing admits",
            "DescribeRepositories",
            json!({ "repositoryNames": names(MAX_DESCRIBED_NAMES) }),
            MAX_DESCRIBED_NAMES,
            true,
        ),
        (
            "the most names the scanning batch admits",
            "BatchGetRepositoryScanningConfiguration",
            json!({ "repositoryNames": names(MAX_SCANNED_NAMES) }),
            MAX_SCANNED_NAMES,
            true,
        ),
        (
            "a repository policy of exactly the admitted size",
            "SetRepositoryPolicy",
            json!({
                "repositoryName": REPOSITORY,
                "policyText": policy_of_size(MAX_POLICY_TEXT),
            }),
            MAX_POLICY_TEXT,
            false,
        ),
        (
            "a registry policy of exactly the admitted size",
            "PutRegistryPolicy",
            json!({ "policyText": policy_of_size(MAX_POLICY_TEXT) }),
            MAX_POLICY_TEXT,
            false,
        ),
    ];

    let router = emulator();
    for (case, operation, request, limit, size_alone) in rows {
        let answer: Answer = call(&router, operation, &request).await;
        let message = answer.message();
        assert!(
            !message.contains(&ceiling_requirement(limit)),
            "case {case:?}: the published bound must not be refused as a ceiling, got {:?}",
            answer.body
        );
        assert!(
            !message.contains("Must have length") && !message.contains("must have length"),
            "case {case:?}: no length bound is missed at the published bound, got {:?}",
            answer.body
        );
        if size_alone {
            assert_ne!(
                answer.error_code(),
                INVALID_PARAMETER,
                "case {case:?}: a list of exactly the admitted size is no invalid parameter, \
                 got {:?}",
                answer.body
            );
        }
    }
}

/// Every other constraint keeps the model-driven walk's clause: the member path the walk
/// reported, and the requirement stated about the `Member` whose value broke it.
///
/// The rows differ along what the rule generalises over: which end of the bound was missed
/// (the minimum of a list that carries a ceiling, the maximum of a member that carries none)
/// and which operation and member carry it.
#[tokio::test]
async fn every_other_bound_keeps_the_walks_member_clause() {
    // (case, operation, request, the member the clause names, the requirement it states)
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            // The SAME member as the listing's ceiling, at the other end of its bound: the
            // minimum is no limit on how much a call may carry.
            "a listing that names nothing at all",
            "DescribeRepositories",
            json!({ "repositoryNames": names(0) }),
            "repositoryNames",
            walk_requirement("greater", 1),
        ),
        (
            // A member whose value ECR publishes no name for: its maximum is the walk's.
            "a template description one character past its maximum",
            "CreateRepositoryCreationTemplate",
            template_with_description(MAX_TEMPLATE_DESCRIPTION + 1),
            "description",
            walk_requirement("less", MAX_TEMPLATE_DESCRIPTION),
        ),
        (
            // The same member NAME as the listing's ceiling carrying a DIFFERENT value class:
            // the scanning batch's own list of names, whose maximum ECR publishes no name
            // for, so the walk states it about the `Member` at the wire member spelled.
            "one name past the scanning batch's own ceiling",
            "BatchGetRepositoryScanningConfiguration",
            json!({ "repositoryNames": names(MAX_SCANNED_NAMES + 1) }),
            "repositoryNames",
            walk_requirement("less", MAX_SCANNED_NAMES),
        ),
    ];

    let router = emulator();
    for (case, operation, request, member, requirement) in rows {
        let expected = clause(member, &requirement);
        let message = refusal(&router, case, operation, &request).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected the walk's clause {expected:?}, got {message:?}"
        );
    }
}

/// What a maximum is stated against is the VALUE CLASS the member carries, not the member's
/// NAME: the two reads that batch over a list of repository names spell it under the same
/// `repositoryNames`, and carry different modelled classes of list — the 100-name list ECR
/// publishes as the value a listing enumerates, and the scanning batch's own 25-name list,
/// which ECR publishes no name for. So one of them is refused in ECR's own voice against the
/// published value and the other in the walk's, about the `Member` at the member the request
/// spells.
///
/// The rows cross the two classes with HOW FAR past the bound the call went, so neither the
/// member name nor one particular length can be what decides the clause.
#[tokio::test]
async fn a_maximum_is_stated_against_the_value_class_and_not_the_member_name() {
    // (case, operation, how many names, the parameter the clause names, its requirement)
    let rows: Vec<(&str, &str, usize, &str, String)> = vec![
        (
            "one name past the listing's published ceiling",
            "DescribeRepositories",
            MAX_DESCRIBED_NAMES + 1,
            "RepositoryNameList",
            ceiling_requirement(MAX_DESCRIBED_NAMES),
        ),
        (
            "far past the listing's published ceiling",
            "DescribeRepositories",
            MAX_DESCRIBED_NAMES * 2,
            "RepositoryNameList",
            ceiling_requirement(MAX_DESCRIBED_NAMES),
        ),
        (
            "one name past the scanning batch's modelled maximum",
            "BatchGetRepositoryScanningConfiguration",
            MAX_SCANNED_NAMES + 1,
            "repositoryNames",
            walk_requirement("less", MAX_SCANNED_NAMES),
        ),
        (
            "far past the scanning batch's modelled maximum",
            "BatchGetRepositoryScanningConfiguration",
            MAX_SCANNED_NAMES * 4,
            "repositoryNames",
            walk_requirement("less", MAX_SCANNED_NAMES),
        ),
    ];

    let router = emulator();
    for (case, operation, count, parameter, requirement) in rows {
        let expected = clause(parameter, &requirement);
        let request = json!({ "repositoryNames": names(count) });
        let message = refusal(&router, case, operation, &request).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}
