// SPDX-License-Identifier: CC0-1.0

//! Which repository creation template a delete removes, end to end over the wire.
//!
//! RULE: a repository creation template is a record of the registry keyed by the prefix it was
//! stored under, and a delete removes the template answering to the prefix the request spells
//! — exactly. The slash ECR assumes at the end of a prefix ("There is always an assumed /
//! applied to the end of the prefix", `Prefix`) decides which repository NAMES a prefix covers,
//! not which stored record a request addresses, so a prefix no stored template carries removes
//! nothing and is refused with HTTP 400 `TemplateNotFoundException` naming the prefix the
//! request gave and the registry it was looked for in; the template is still there to be
//! deleted by the prefix it carries, and that delete answers with the record it removed.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: how the stored
//! prefix is spelled (a plain namespace, a nested one, a single character, the registry-wide
//! `ROOT`, a prefix created with the assumed slash) crossed with the spelling the delete
//! addresses it by. The recorded instance — a template created without the slash and deleted
//! with it — is one of the rows, marked as such. Every case goes through the router, so each
//! exercises routing, the handler, the persisted state and the serialization of the record the
//! delete answers with.

use serde_json::{json, Value};

use crate::wire::{call, emulator, ok, REGISTRY_ID};

/// The scenarios the templates below apply for, so the stored record carries a list to echo.
const APPLIED_FOR: [&str; 1] = ["REPLICATION"];

/// The sentence ECR states a prefix no template answers to with, written out literally for the
/// same reason every other sentence in these suites is.
fn template_not_found(prefix: &str) -> String {
    format!(
        "A repository creation template with prefix '{prefix}' is not found in the registry with \
         id '{REGISTRY_ID}'"
    )
}

/// The prefix the registry stored a template created under `created_as`: the assumed trailing
/// slash is not part of the namespace's identity, so the create drops it.
fn stored_prefix(created_as: &str) -> &str {
    created_as.strip_suffix('/').unwrap_or(created_as)
}

/// A delete addresses the template by the prefix the registry stored it under: any other
/// spelling is refused and removes nothing, and the stored spelling answers with the record.
#[tokio::test]
async fn a_template_is_deleted_only_by_the_prefix_it_is_stored_under() {
    // (case, the prefix the create was given, the prefix the first delete spells)
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            // The recorded instance: created without the slash, deleted with it.
            "a plain prefix addressed with the assumed slash",
            "sim-plain",
            "sim-plain/",
        ),
        (
            "a prefix created WITH the assumed slash, addressed with it again",
            "sim-slashed/",
            "sim-slashed/",
        ),
        (
            "a nested prefix addressed with the assumed slash",
            "team/app",
            "team/app/",
        ),
        (
            "a single-character prefix addressed with the assumed slash",
            "x",
            "x/",
        ),
        (
            // `Prefix` admits the registry-wide value only as `ROOT`
            // (`smithy_query(query="shape", shape="Prefix")`), so the other spelling a caller
            // reaches for is the lower-case word, which names a namespace of its own.
            "the registry-wide prefix addressed in lower case",
            "ROOT",
            "root",
        ),
        (
            "a prefix addressed by a longer namespace of its own",
            "parent",
            "parent/child",
        ),
    ];

    for (case, created_as, requested) in rows {
        let router = emulator();
        let created = ok(
            &router,
            case,
            "CreateRepositoryCreationTemplate",
            &json!({
                "prefix": created_as,
                "appliedFor": APPLIED_FOR,
                "description": "prefix pattern target",
                "encryptionConfiguration": {"encryptionType": "AES256"},
                "imageTagMutability": "MUTABLE",
            }),
        )
        .await;
        let stored = created["repositoryCreationTemplate"].clone();
        let stored_as = stored_prefix(created_as);
        assert_eq!(
            stored["prefix"].as_str(),
            Some(stored_as),
            "case {case:?}: the create stores the prefix without the assumed slash, got {stored:?}"
        );

        if requested != stored_as {
            let refusal = call(
                &router,
                "DeleteRepositoryCreationTemplate",
                &json!({"prefix": requested}),
            )
            .await;
            assert_eq!(
                refusal.status, 400,
                "case {case:?}: expected HTTP 400 for {requested:?}, got {} with {:?}",
                refusal.status, refusal.body
            );
            assert_eq!(
                refusal.error_code(),
                "TemplateNotFoundException",
                "case {case:?}: expected TemplateNotFoundException for {requested:?}, got {:?}",
                refusal.body
            );
            assert_eq!(
                refusal.message(),
                template_not_found(requested),
                "case {case:?}: expected {:?}, got {:?}",
                template_not_found(requested),
                refusal.message()
            );
            assert!(
                refusal.body.get("registryId").is_none()
                    && refusal.body.get("repositoryCreationTemplate").is_none(),
                "case {case:?}: a refused delete reports no record, got {:?}",
                refusal.body
            );

            // And it removed nothing: the registry still holds the template as created.
            let described = ok(
                &router,
                case,
                "DescribeRepositoryCreationTemplates",
                &json!({}),
            )
            .await;
            assert_eq!(
                described["repositoryCreationTemplates"],
                json!([stored.clone()]),
                "case {case:?}: the refused delete must leave the template, got {:?}",
                described["repositoryCreationTemplates"]
            );
        }

        // The prefix the registry stored it under removes it, and answers with the record.
        let removed = ok(
            &router,
            case,
            "DeleteRepositoryCreationTemplate",
            &json!({"prefix": stored_as}),
        )
        .await;
        assert_eq!(
            removed["registryId"].as_str(),
            Some(REGISTRY_ID),
            "case {case:?}: the delete reports this registry, got {removed:?}"
        );
        assert_eq!(
            removed["repositoryCreationTemplate"], stored,
            "case {case:?}: the delete answers with the stored template, got {:?}",
            removed["repositoryCreationTemplate"]
        );

        // Exactly that record is gone, and a repeat of the delete is refused the same way.
        let described = ok(
            &router,
            case,
            "DescribeRepositoryCreationTemplates",
            &json!({}),
        )
        .await;
        assert_eq!(
            described["repositoryCreationTemplates"],
            Value::Array(Vec::new()),
            "case {case:?}: the registry must hold no template, got {:?}",
            described["repositoryCreationTemplates"]
        );
        let again = call(
            &router,
            "DeleteRepositoryCreationTemplate",
            &json!({"prefix": stored_as}),
        )
        .await;
        assert_eq!(
            again.error_code(),
            "TemplateNotFoundException",
            "case {case:?}: a re-delete is refused, got {:?}",
            again.body
        );
        assert_eq!(
            again.message(),
            template_not_found(stored_as),
            "case {case:?}: expected {:?}, got {:?}",
            template_not_found(stored_as),
            again.message()
        );
    }
}

/// One registry holding several templates: a delete removes the one its prefix names and
/// leaves every other, whichever spelling the request used.
#[tokio::test]
async fn a_delete_leaves_every_template_its_prefix_does_not_name() {
    let router = emulator();
    let prefixes = ["alpha", "alpha/inner", "beta", "ROOT"];
    for prefix in prefixes {
        ok(
            &router,
            prefix,
            "CreateRepositoryCreationTemplate",
            &json!({"prefix": prefix, "appliedFor": APPLIED_FOR}),
        )
        .await;
    }

    // A spelling no stored template carries leaves all four in place. `Prefix` admits the
    // registry-wide value only as `ROOT`, so the spelling tried for it is the lower-case word.
    for requested in ["alpha/", "alpha/inner/", "beta/", "root", "gamma"] {
        let refusal = call(
            &router,
            "DeleteRepositoryCreationTemplate",
            &json!({"prefix": requested}),
        )
        .await;
        assert_eq!(
            refusal.error_code(),
            "TemplateNotFoundException",
            "case {requested:?}: expected TemplateNotFoundException, got {:?}",
            refusal.body
        );
    }
    let described = ok(
        &router,
        "every template still stored",
        "DescribeRepositoryCreationTemplates",
        &json!({}),
    )
    .await;
    let listed: Vec<String> = described["repositoryCreationTemplates"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|template| template["prefix"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        listed,
        vec!["ROOT", "alpha", "alpha/inner", "beta"],
        "the refused deletes must leave every template, got {listed:?}"
    );

    // And the stored spelling removes exactly one of them.
    ok(
        &router,
        "the nested prefix",
        "DeleteRepositoryCreationTemplate",
        &json!({"prefix": "alpha/inner"}),
    )
    .await;
    let described = ok(
        &router,
        "the templates left",
        "DescribeRepositoryCreationTemplates",
        &json!({}),
    )
    .await;
    let listed: Vec<String> = described["repositoryCreationTemplates"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|template| template["prefix"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        listed,
        vec!["ROOT", "alpha", "beta"],
        "the delete must remove only the template it named, got {listed:?}"
    );
}
