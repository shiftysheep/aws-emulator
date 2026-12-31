// SPDX-License-Identifier: CC0-1.0

//! The PUBLIC third-party resource types the extension registry of every account and Region
//! holds, end to end over the awsQuery wire.
//!
//! RULE: "the public extension registry is populated independently of the caller's account", so
//! a resource type a THIRD-PARTY publisher published to it is listed by
//! `ListTypes(Visibility=PUBLIC)` in every account and Region without anybody registering it,
//! belongs to the publisher that published it, and is `IsActivated` false until that account
//! activates it — which is what makes the discover-then-activate path reachable at all.
//!
//! Why a client cares: a caller that cannot discover any activatable third-party type cannot
//! reach `ActivateType` for one, and an API refusing an UNACTIVATED public type can never be
//! told apart from one refusing a type nothing publishes.
//!
//! The rows span what the rule generalises over: the publishers the catalogue holds (more than
//! one), and the two reads that must agree about one record — the LISTING of the registry and
//! the single read of one type. The listing assertions are made over the whole catalogue rather
//! than one entry, so an entry added later is held to the same rule.

use crate::stack_lifecycle::{call, member, router, xml_blocks, xml_text};

/// One summary the listing reported, as the three members this rule is about.
struct Summary {
    type_name: String,
    publisher_id: String,
    is_activated: Option<String>,
}

/// Every `TypeSummary` of a response, read out of the `TypeSummaries` list so each member's
/// values stay together.
fn summaries(body: &str) -> Vec<Summary> {
    xml_blocks(body, "TypeSummaries")
        .first()
        .map(|list| {
            xml_blocks(list, "member")
                .iter()
                .map(|entry| Summary {
                    type_name: xml_text(entry, "TypeName").unwrap_or_default(),
                    publisher_id: xml_text(entry, "PublisherId").unwrap_or_default(),
                    is_activated: xml_text(entry, "IsActivated"),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `ListTypes` narrowed to the public resource types of publishers other than Amazon.
async fn public_third_party_resource_types(
    router: &smithy_server_runtime::MultiServiceRouter,
) -> Vec<Summary> {
    let (status, body) = call(
        router,
        "ListTypes",
        &[
            member("Visibility", "PUBLIC"),
            member("Type", "RESOURCE"),
            member("Filters.Category", "THIRD_PARTY"),
            member("MaxResults", "100"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "ListTypes(PUBLIC, RESOURCE, THIRD_PARTY) must answer 200, got {status} {body}"
    );
    summaries(&body)
}

#[tokio::test]
async fn the_public_registry_lists_unactivated_third_party_resource_types() {
    let router = router();
    let listed = public_third_party_resource_types(&router).await;
    assert!(
        !listed.is_empty(),
        "expected the public registry to hold third-party resource types, got none"
    );

    // Every one of them belongs to a publisher and is activated in no account that has not
    // activated it: that is what makes it a type a caller may discover and then activate.
    for summary in &listed {
        let name = &summary.type_name;
        assert!(
            !summary.publisher_id.is_empty(),
            "case {name:?}: expected a public third-party type to name its publisher, got none"
        );
        assert_eq!(
            summary.is_activated.as_deref(),
            Some("false"),
            "case {name:?}: expected an unactivated public type, got {:?}",
            summary.is_activated
        );
    }

    // The catalogue holds more than one publisher's types, so "a third party" is not one
    // publisher's special case.
    let publishers: std::collections::BTreeSet<&str> = listed
        .iter()
        .map(|summary| summary.publisher_id.as_str())
        .collect();
    assert!(
        publishers.len() > 1,
        "expected the public catalogue to hold more than one publisher's types, got \
         {publishers:?}"
    );

    // ...and the namespaces it holds are more than one too, which is what a caller enumerating
    // the registry for a particular publisher's namespace walks.
    let namespaces: std::collections::BTreeSet<String> = listed
        .iter()
        .filter_map(|summary| {
            summary
                .type_name
                .split("::")
                .next()
                .map(ToString::to_string)
        })
        .collect();
    assert!(
        namespaces.len() > 1,
        "expected the public catalogue to span more than one namespace, got {namespaces:?}"
    );
}

#[tokio::test]
async fn the_listing_and_the_single_read_agree_about_each_public_third_party_type() {
    let router = router();
    let listed = public_third_party_resource_types(&router).await;
    for summary in &listed {
        let name = &summary.type_name;
        // A public extension a PUBLISHER published is addressed by that publisher: a read
        // naming its id resolves it, which is the id the listing reported for it.
        let (status, body) = call(
            &router,
            "DescribeType",
            &[
                member("Type", "RESOURCE"),
                member("TypeName", name),
                member("PublisherId", &summary.publisher_id),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: a listed type must be readable under its publisher, got {status} \
             {body}"
        );
        assert_eq!(
            xml_text(&body, "Visibility").as_deref(),
            Some("PUBLIC"),
            "case {name:?}: expected the read to report the type PUBLIC, got {body}"
        );
        assert_eq!(
            xml_text(&body, "IsActivated").as_deref(),
            Some("false"),
            "case {name:?}: expected the read to agree that nothing activated it, got {body}"
        );
        assert_eq!(
            xml_text(&body, "PublisherId").as_deref(),
            Some(summary.publisher_id.as_str()),
            "case {name:?}: expected the read to name the publisher the listing reported, got \
             {body}"
        );
        // ...and the SAME read naming no publisher resolves nothing: what a `TypeName` alone
        // addresses is this account's own registry and the extensions Amazon Web Services
        // publishes, neither of which holds a third party's unactivated extension.
        let (status, body) = call(
            &router,
            "DescribeType",
            &[member("Type", "RESOURCE"), member("TypeName", name)],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {name:?}: expected a read naming no publisher to be refused, got {status} \
             {body}"
        );
        assert!(
            body.contains("TypeNotFoundException")
                && body.contains(&format!(
                    "The type &apos;{name}&apos; cannot be found."
                )),
            "case {name:?}: expected the registry's not-found refusal, got {body}"
        );
    }
}

#[tokio::test]
async fn a_public_third_party_type_is_listed_by_its_namespace_prefix() {
    let router = router();
    let all = public_third_party_resource_types(&router).await;
    // One row per narrowing a client discovering a particular publisher's namespace uses:
    // `Filters$TypeNamePrefix`, "a prefix to use as a filter for results", spelled as the
    // namespace alone and as the namespace with its separator, beside the whole-catalogue
    // listing above.
    for prefix in ["AWSQS", "AWSQS::"] {
        let (status, body) = call(
            &router,
            "ListTypes",
            &[
                member("Visibility", "PUBLIC"),
                member("Type", "RESOURCE"),
                member("Filters.TypeNamePrefix", prefix),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {prefix:?}: ListTypes must answer 200, got {status} {body}"
        );
        let listed = summaries(&body);
        assert!(
            !listed.is_empty(),
            "case {prefix:?}: expected the registry to list the namespace's types, got {body}"
        );
        for summary in &listed {
            let name = &summary.type_name;
            assert!(
                name.starts_with(prefix),
                "case {prefix:?}: expected every listed type to carry the prefix, got {name:?}"
            );
            assert_eq!(
                summary.is_activated.as_deref(),
                Some("false"),
                "case {prefix:?}: expected {name:?} to be activated in no account, got {:?}",
                summary.is_activated
            );
            assert!(
                all.iter().any(|every| &every.type_name == name),
                "case {prefix:?}: expected {name:?} to be in the whole third-party listing too, \
                 got {:?}",
                all.iter()
                    .map(|every| every.type_name.as_str())
                    .collect::<Vec<&str>>()
            );
        }
    }
}

#[tokio::test]
async fn an_unactivated_public_type_is_in_no_accounts_private_listing() {
    let router = router();
    let public = public_third_party_resource_types(&router).await;
    let (status, body) = call(
        &router,
        "ListTypes",
        &[
            member("Visibility", "PRIVATE"),
            member("Type", "RESOURCE"),
            member("MaxResults", "100"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "ListTypes(PRIVATE, RESOURCE) must answer 200, got {status} {body}"
    );
    let private: Vec<String> = summaries(&body)
        .into_iter()
        .map(|summary| summary.type_name)
        .collect();
    for summary in &public {
        let name = &summary.type_name;
        assert!(
            !private.contains(name),
            "case {name:?}: expected a type nothing activated to be in no PRIVATE listing, got \
             {private:?}"
        );
    }
}
