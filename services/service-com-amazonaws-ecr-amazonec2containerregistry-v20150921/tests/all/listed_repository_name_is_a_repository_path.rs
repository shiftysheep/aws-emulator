// SPDX-License-Identifier: CC0-1.0

//! What a listing judges about the `repositoryName` it is asked to resolve, end to end over
//! the wire.
//!
//! RULE: `ListImages` holds the name to the part of `RepositoryName`'s expression that decides
//! whether it names a repository PATH at all — every `/`-separated segment is there and begins
//! and ends with something other than the separators `.`, `_` and `-`
//! (`^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$`,
//! `smithy_query(query="shape", shape="RepositoryName")`) — and that judgement is an
//! input-validation failure taken BEFORE the registry is asked whether it holds such a
//! repository: HTTP 400 `InvalidParameterException` stating the expression ECR publishes. A
//! name whose segments ARE bounded reaches the lookup whatever else it carries, so a name no
//! repository of this registry answers to is the modelled `RepositoryNotFoundException`.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: which
//! separator bounds the name and at which end, which segment of a namespaced name is
//! unbounded, how many segments there are, and — on the other side of the rule — names the
//! expression does not admit for any other reason (an authority carrying a port, a reference
//! carrying a tag, an upper-case letter, a space), which still reach the lookup. The recorded
//! instance, a name ending in `-`, is one of the rows, marked as such. Every case goes through
//! the router, so each exercises routing, the boundary validator, the handler and the
//! persisted state.

use serde_json::json;

use crate::wire::{call, emulator, ok, REGISTRY_ID};

/// The error code ECR states a refused parameter with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole clause a name outside the expression is refused in, written out literally: the
/// expression as ECR publishes it — the model's body with the anchoring dropped and the
/// namespace separator bare.
fn expression_clause() -> String {
    concat!(
        "Invalid parameter at 'repositoryName' failed to satisfy constraint: ",
        r"'must satisfy regular expression '[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*",
        r"(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*''"
    )
    .to_string()
}

/// The sentence ECR states a repository this registry does not hold with.
fn repository_not_found(name: &str) -> String {
    format!("The repository with name '{name}' does not exist in the registry with id '{REGISTRY_ID}'")
}

/// A name whose segments are not bounded by the characters the expression requires is the
/// parameter failure, stated ahead of any lookup; every other length-legal name is looked up.
#[tokio::test]
async fn a_listing_refuses_a_name_that_is_no_repository_path() {
    // (case, the repositoryName sent, whether the expression's segment boundary admits it)
    let names: Vec<(&str, &str, bool)> = vec![
        (
            // The recorded instance: a name ending in the hyphen separator.
            "a trailing hyphen",
            "sim-probe-ecr-lip-f0de647a-",
            false,
        ),
        ("a trailing run of hyphens", "probe--", false),
        ("a trailing period", "probe.", false),
        ("a trailing underscore", "probe_", false),
        ("a leading hyphen", "-probe", false),
        ("a leading period", ".probe", false),
        ("a leading underscore", "_probe", false),
        ("an unbounded first segment of a namespace", "team-/app", false),
        ("an unbounded last segment of a namespace", "team/app-", false),
        ("an unbounded middle segment of three", "team/app-/build", false),
        ("a trailing namespace separator", "team/", false),
        ("a leading namespace separator", "/team", false),
        ("an empty segment between two names", "team//app", false),
        ("nothing but separators", "--", false),
        // The other side of the rule: every name whose segments ARE bounded reaches the
        // lookup, including names the expression does not admit for another reason.
        ("a plain name no repository carries", "absent-repository", true),
        ("separators between two runs each", "a.b_c__d--e", true),
        ("a namespaced name", "team/absent-repository", true),
        ("three namespace levels", "team/app/build", true),
        (
            "a registry-qualified image reference",
            "000000000000.dkr.ecr.us-west-2.amazonaws.com/absent-repository",
            true,
        ),
        ("an authority carrying a port", "127.0.0.1:4566/absent", true),
        ("a reference carrying a tag", "absent-repository:latest", true),
        ("an uppercase letter", "Absent-Repository", true),
        ("a space", "absent repository", true),
        ("the shortest name the model admits", "ab", true),
    ];

    let router = emulator();
    for (case, name, looked_up) in &names {
        let answer = call(&router, "ListImages", &json!({"repositoryName": name})).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
        let (code, expected) = if *looked_up {
            ("RepositoryNotFoundException", repository_not_found(name))
        } else {
            (INVALID_PARAMETER, expression_clause())
        };
        assert_eq!(
            answer.error_code(),
            code,
            "case {case:?}: expected {code}, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
    }
}

/// The judgement is about the request, so it does not depend on the registry's contents: the
/// same unbounded name is refused as a parameter whether or not the registry holds
/// repositories, and a name the registry DOES hold is still served.
#[tokio::test]
async fn the_refusal_does_not_depend_on_what_the_registry_holds() {
    let router = emulator();
    let unbounded = "held-repository-";

    // Before anything exists.
    let empty_registry = call(
        &router,
        "ListImages",
        &json!({"repositoryName": unbounded}),
    )
    .await;
    assert_eq!(
        empty_registry.error_code(),
        INVALID_PARAMETER,
        "an empty registry must still refuse the parameter, got {:?}",
        empty_registry.body
    );

    // And with a repository of the bounded name in place.
    let held = "held-repository";
    ok(
        &router,
        "the repository the listing serves",
        "CreateRepository",
        &json!({"repositoryName": held}),
    )
    .await;
    let after_create = call(
        &router,
        "ListImages",
        &json!({"repositoryName": unbounded}),
    )
    .await;
    assert_eq!(
        after_create.error_code(),
        INVALID_PARAMETER,
        "the parameter is refused whatever the registry holds, got {:?}",
        after_create.body
    );
    assert_eq!(
        after_create.message(),
        expression_clause(),
        "expected {:?}, got {:?}",
        expression_clause(),
        after_create.message()
    );
    let listed = call(&router, "ListImages", &json!({"repositoryName": held})).await;
    assert_eq!(
        listed.status, 200,
        "a name this registry holds a repository for must be listed, got {} with {:?}",
        listed.status, listed.body
    );
}
