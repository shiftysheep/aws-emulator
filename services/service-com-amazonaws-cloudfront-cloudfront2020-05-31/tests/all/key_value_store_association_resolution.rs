// SPDX-License-Identifier: CC0-1.0

//! How a `KeyValueStoreAssociation` is RESOLVED to the key value store it names, on every
//! operation that stores a whole function configuration.
//!
//! **The rule under test.** `KeyValueStoreAssociation$KeyValueStoreARN` names a store by the
//! ARN that store's own create minted, so a function write resolves it against the STORED
//! records — by the ARN each record carries, whatever name it is held under and whenever it
//! was created. Every write path answers that one question the same way: an ARN a store holds
//! is accepted and read back, however many functions already name it and however the function
//! carrying it came to exist; only an ARN no store holds is refused, with the modelled
//! `InvalidArgument` (HTTP 400, "An argument is invalid") naming the ARN from the request.
//!
//! The rows differ along what the rule generalises over: WHICH write stores the configuration
//! (the first `CreateFunction`, a second create naming the same store, an `UpdateFunction`, and
//! a create that follows a delete — the shape a replacement takes), WHICH store the association
//! names (the one created first, the one created last, and the one whose name sorts first, so a
//! scan over records held by name finds it wherever it sits), and, for the refusals, WHY no
//! store answers to the ARN (one no create ever minted, one whose store was deleted, and one
//! belonging to another account).
//!
//! `FunctionConfig$KeyValueStoreAssociations` is the member the associations travel in and
//! `KeyValueStoreAssociation$KeyValueStoreARN` the ARN of each, `length 0..90` with the pattern
//! `^arn:aws(-[a-z]+)*:cloudfront::[0-9]{12}:key-value-store\/[0-9a-fA-F-]{36}$`
//! (`smithy_query(query="shape", shape="KeyValueStoreAssociation")`); `CreateFunction` and
//! `UpdateFunction` both declare `InvalidArgument` (client, httpError 400)
//! (`smithy_query(query="operation", operation="CreateFunction,UpdateFunction")`).

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{emulator, Answer, ACCOUNT_ID};
use crate::function_delete::delete_function;
use crate::function_lifecycle::{
    assert_summary, create_function, create_key_value_store, describe_function, Create,
};
use crate::function_update::update_function;
use crate::key_value_store_delete::delete_key_value_store;
use crate::key_value_store_lifecycle::describe_key_value_store;

/// The error every function write models for an argument it cannot use.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The stage a configuration a create or an update stores is read back at.
const STAGE_DEVELOPMENT: &str = "DEVELOPMENT";

/// The runtime each row names, one of the two the modelled `FunctionRuntime` enum admits.
const RUNTIME: &str = "cloudfront-js-2.0";

/// The code every row carries — the smallest a `FunctionBlob` admits, so no row is refused for
/// its code.
fn code() -> Vec<u8> {
    b"f".to_vec()
}

/// The message a configuration naming a key value store this service holds no record of is
/// refused with: the parameter the association travels as, then the ARN the REQUEST carried.
fn no_such_store(arn: &str) -> String {
    format!("The parameter KeyValueStoreAssociationArn is invalid; {arn} was not found.")
}

/// One `Create` for a function named `name` associating `arns`.
fn associating(case: &'static str, name: &str, arns: &[String]) -> Create {
    Create {
        case,
        name: name.to_string(),
        comment: "reads a key value store".to_string(),
        runtime: RUNTIME,
        code: code(),
        associations: arns.to_vec(),
        tags: Vec::new(),
    }
}

/// Assert the function `create` asked for is stored as it was submitted — the association
/// included — which is what `assert_summary` reads out of a describe's `FunctionSummary`.
async fn assert_stored_as_submitted(
    router: &MultiServiceRouter,
    create: &Create,
    context: &str,
) {
    let described = describe_function(router, &create.name, None).await;
    assert_eq!(
        described.status, 200,
        "case {} ({context}): the function must be readable, got {} with {}",
        create.case, described.status, described.raw
    );
    assert_summary(&described, create, STAGE_DEVELOPMENT, context);
}

/// Take the store `name` away, under the version it stands at, so a row can name the ARN of a
/// store this service no longer holds. Both calls are the suites' own: the read the lifecycle
/// suite writes and the delete the delete suite writes, rather than a third copy of either.
async fn remove_key_value_store(router: &MultiServiceRouter, name: &str) {
    let described = describe_key_value_store(router, name).await;
    assert_eq!(
        described.status, 200,
        "the store {name} must be readable before it is deleted, got {} with {}",
        described.status, described.raw
    );
    let etag = described.header("etag").to_string();
    let deleted = delete_key_value_store(router, name, Some(&etag)).await;
    assert_eq!(
        deleted.status, 204,
        "the store {name} must be deleted, got {} with {}",
        deleted.status, deleted.raw
    );
}

/// The three stores every acceptance row draws from, created in an order that does not follow
/// their names: the names sort `aaa_store` < `mmm_store` < `zzz_store` while the creates run
/// middle, last, first — so neither the order of creation nor the order of the names decides
/// which record a resolution reaches first.
async fn stores(router: &MultiServiceRouter) -> [(&'static str, String); 3] {
    let created_first = create_key_value_store(router, "mmm_store").await;
    let created_last = create_key_value_store(router, "zzz_store").await;
    let sorts_first = create_key_value_store(router, "aaa_store").await;
    [
        ("the store created first", created_first),
        ("the store created last", created_last),
        ("the store whose name sorts first", sorts_first),
    ]
}

/// Which write stores a row's configuration.
#[derive(Debug, Clone, Copy)]
enum Written {
    /// `POST /2020-05-31/function` — the first function to name the store.
    Create,
    /// A second `POST /2020-05-31/function`, over a function already naming the same store.
    SecondCreate,
    /// `PUT /2020-05-31/function/{Name}`, over a function created without an association.
    Update,
    /// A create under a new name once the function that named the store has been deleted —
    /// the shape a REPLACEMENT takes, where the store the replacement names is one this
    /// service already holds.
    CreateAfterDelete,
}

/// Store `arns` through the write `written` names, and answer the `Create` the stored function
/// is expected to read back as.
async fn write(
    router: &MultiServiceRouter,
    case: &'static str,
    name: &str,
    arns: &[String],
    written: Written,
) -> Create {
    match written {
        Written::Create => {
            let create = associating(case, name, arns);
            assert_created(case, &create_function(router, &create.xml()).await);
            create
        }
        Written::SecondCreate => {
            let first = associating(case, &format!("{name}_first"), arns);
            assert_created(case, &create_function(router, &first.xml()).await);
            let second = associating(case, name, arns);
            assert_created(case, &create_function(router, &second.xml()).await);
            // A second association is not a move: the function that named the store first
            // still names it.
            assert_stored_as_submitted(router, &first, "the first function").await;
            second
        }
        Written::Update => {
            let seed = associating(case, name, &[]);
            let created = create_function(router, &seed.xml()).await;
            assert_created(case, &created);
            let update = associating(case, name, arns);
            let answer = update_function(router, name, &update, Some(created.header("etag"))).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the update to be stored, got {} with {}",
                answer.status, answer.raw
            );
            update
        }
        Written::CreateAfterDelete => {
            let retired = associating(case, &format!("{name}_retired"), arns);
            let created = create_function(router, &retired.xml()).await;
            assert_created(case, &created);
            let deleted = delete_function(router, &retired.name, created.header("etag")).await;
            assert_eq!(
                deleted.status, 204,
                "case {case:?}: expected the function to be deleted, got {} with {}",
                deleted.status, deleted.raw
            );
            let replacement = associating(case, name, arns);
            assert_created(case, &create_function(router, &replacement.xml()).await);
            replacement
        }
    }
}

/// A create the service accepted answers HTTP 201.
fn assert_created(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 201,
        "case {case:?}: expected the create to be accepted, got {} with {}",
        answer.status, answer.raw
    );
}

/// RULE: an association naming a key value store this service HOLDS is accepted and read back,
/// whichever write stores the configuration, whichever stored store it names, and however many
/// functions already name it.
#[tokio::test]
async fn an_association_naming_a_stored_key_value_store_is_accepted_on_every_write() {
    let router = emulator();
    let held = stores(&router).await;
    let writes: [(&'static str, Written); 4] = [
        ("a first create", Written::Create),
        ("a second create naming the same store", Written::SecondCreate),
        ("an update", Written::Update),
        (
            "a create after the function naming the store was deleted",
            Written::CreateAfterDelete,
        ),
    ];

    for (index, (store_case, arn)) in held.iter().enumerate() {
        for (position, (write_case, written)) in writes.into_iter().enumerate() {
            let name = format!("assoc_{index}_{position}");
            let create = write(
                &router,
                write_case,
                &name,
                std::slice::from_ref(arn),
                written,
            )
            .await;
            assert_stored_as_submitted(&router, &create, store_case).await;
        }
    }
}

/// RULE: an association naming a key value store this service holds NO record of is refused
/// with the modelled `InvalidArgument` (HTTP 400) naming the ARN the request carried — on the
/// create and the update alike — and the refused write stores nothing.
#[tokio::test]
async fn an_association_naming_no_stored_key_value_store_is_refused() {
    let router = emulator();
    let held = create_key_value_store(&router, "the_store_that_stays").await;
    let removed = create_key_value_store(&router, "the_store_that_goes").await;
    remove_key_value_store(&router, "the_store_that_goes").await;
    // A well-formed store ARN — the pattern the member fixes — that no create ever minted,
    // and one whose account is not this emulator's.
    let never_created = format!(
        "arn:aws:cloudfront::{ACCOUNT_ID}:key-value-store/\
         00000000-0000-4000-8000-000000000000"
    );
    let another_account =
        "arn:aws:cloudfront::123456789012:key-value-store/11111111-2222-4333-8444-555555555555"
            .to_string();

    let rows: [(&'static str, String); 3] = [
        ("an ARN no create ever minted", never_created),
        ("the ARN of a store that was deleted", removed),
        ("the ARN of another account's store", another_account),
    ];

    for (index, (case, arn)) in rows.into_iter().enumerate() {
        // The create path: refused, and the name it asked for names no function.
        let name = format!("absent_{index}");
        let create = associating(case, &name, std::slice::from_ref(&arn));
        assert_refused(case, &create_function(&router, &create.xml()).await, &arn);
        let described = describe_function(&router, &name, None).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: the refused create must store nothing, got {} with {}",
            described.status, described.raw
        );

        // The update path, over a function holding an association this service DOES hold: the
        // refusal leaves that configuration and its version alone.
        let seeded = format!("absent_update_{index}");
        let seed = associating(case, &seeded, std::slice::from_ref(&held));
        let created = create_function(&router, &seed.xml()).await;
        assert_created(case, &created);
        let etag = created.header("etag").to_string();
        let update = associating(case, &seeded, std::slice::from_ref(&arn));
        let answer = update_function(&router, &seeded, &update, Some(&etag)).await;
        assert_refused(case, &answer, &arn);
        assert_stored_as_submitted(&router, &seed, "after the refusal").await;
        let described = describe_function(&router, &seeded, None).await;
        assert_eq!(
            described.header("etag"),
            etag,
            "case {case:?}: the refused update must leave the version alone, got {}",
            described.raw
        );
    }
}

/// Assert `answer` is the refusal an association naming no stored store earns: HTTP 400, the
/// modelled `InvalidArgument`, and the sentence naming the ARN the request carried.
fn assert_refused(case: &str, answer: &Answer, arn: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        INVALID_ARGUMENT,
        "case {case:?}: expected {INVALID_ARGUMENT}, got {:?} in {}",
        answer.error_code(),
        answer.raw
    );
    let expected = no_such_store(arn);
    assert_eq!(
        answer.root().find_text("Message").unwrap_or_default(),
        expected,
        "case {case:?}: expected {expected:?}, got {}",
        answer.raw
    );
}
