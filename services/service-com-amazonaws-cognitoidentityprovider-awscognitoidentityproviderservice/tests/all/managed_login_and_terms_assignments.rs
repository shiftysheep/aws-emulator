// SPDX-License-Identifier: CC0-1.0

//! The assignment between a user pool's managed login resources and its app
//! clients, over the wire, driven through the router exactly as an SDK drives it
//! (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE under test: a managed login branding style and a set of terms documents
//! exist in a user pool independently of its app clients, and each app client's
//! assignment to one is a record of its own — the pool, the resource, the app
//! client and the instant it was made. The create makes that record when it names
//! an app client and makes none when it does not; `Associate*` makes it, moving
//! the app client off the resource it displayed in that slot and leaving that
//! resource stored; `Associate*` of an assignment that already stands changes
//! nothing and answers the standing one; `Disassociate*` removes just the record,
//! leaving the resource stored and succeeding for an app client that holds none;
//! and the listings report exactly the stored records
//! (`smithy_query(query="operation",operation="AssociateManagedLoginBranding,\
//! DisassociateManagedLoginBranding,ListManagedLoginBrandingAssociations,\
//! ListManagedLoginBrandings,AssociateTerms,DisassociateTerms,ListTermsAssociations")`).
//!
//! The rows span what the rule generalises over: WHICH resource is assigned (a
//! branding style, and a set of terms documents under each of the two names
//! `TermsNameType` admits, which is the slot an app client's terms assignment
//! occupies), so the same table drives the operations of both resources.

use crate::managed_login_branding::{call, client, error_code, ok, pool, router};
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A canonical v4 UUID that both `ManagedLoginBrandingIdType`'s and
/// `TermsIdType`'s pattern admit and that no create in this suite mints
/// (`smithy_query(query="operation",operation="AssociateManagedLoginBranding,AssociateTerms")`).
const UNMINTED_ID: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";

/// One kind of managed login resource an app client can be assigned, with the
/// operations that create, read, assign, unassign and list it.
struct Assignable {
    /// The case label every assertion of a row names.
    label: &'static str,
    /// The operation that creates one, and the output member it answers it in.
    create: &'static str,
    created_member: &'static str,
    /// The member every operation addresses one by.
    id_member: &'static str,
    /// The rest of the create request: what this resource needs beside the pool
    /// and the optional app client.
    body: fn() -> Value,
    /// The operation that reads one back by its id, and the member it answers.
    describe: &'static str,
    /// The assignment operations and the listing of the records they write.
    associate: &'static str,
    association_member: &'static str,
    disassociate: &'static str,
    list_associations: &'static str,
    associations_member: &'static str,
}

/// The table: a branding style, and a set of terms documents under each name
/// `TermsNameType`'s pattern admits
/// (`smithy_query(query="operation",operation="CreateTerms")`).
fn assignables() -> Vec<Assignable> {
    vec![
        Assignable {
            label: "managed login branding style",
            create: "CreateManagedLoginBranding",
            created_member: "ManagedLoginBranding",
            id_member: "ManagedLoginBrandingId",
            body: || json!({ "UseCognitoProvidedValues": true }),
            describe: "DescribeManagedLoginBranding",
            associate: "AssociateManagedLoginBranding",
            association_member: "ManagedLoginBrandingAssociation",
            disassociate: "DisassociateManagedLoginBranding",
            list_associations: "ListManagedLoginBrandingAssociations",
            associations_member: "ManagedLoginBrandingAssociations",
        },
        Assignable {
            label: "terms documents named terms-of-use",
            create: "CreateTerms",
            created_member: "Terms",
            id_member: "TermsId",
            body: || terms_body("terms-of-use"),
            describe: "DescribeTerms",
            associate: "AssociateTerms",
            association_member: "TermsAssociation",
            disassociate: "DisassociateTerms",
            list_associations: "ListTermsAssociations",
            associations_member: "TermsAssociations",
        },
        Assignable {
            label: "terms documents named privacy-policy",
            create: "CreateTerms",
            created_member: "Terms",
            id_member: "TermsId",
            body: || terms_body("privacy-policy"),
            describe: "DescribeTerms",
            associate: "AssociateTerms",
            association_member: "TermsAssociation",
            disassociate: "DisassociateTerms",
            list_associations: "ListTermsAssociations",
            associations_member: "TermsAssociations",
        },
    ]
}

/// A `CreateTerms` body for `terms_name`, carrying the only values
/// `TermsSourceType` and `TermsEnforcementType` admit and the fallback
/// localization every set has to carry
/// (`smithy_query(query="operation",operation="CreateTerms")`).
fn terms_body(terms_name: &str) -> Value {
    json!({
        "TermsName": terms_name,
        "TermsSource": "LINK",
        "Enforcement": "NONE",
        "Links": { "cognito:default": "https://terms.example.com" },
    })
}

impl Assignable {
    /// The create request for `user_pool_id`, assigning `client_id` when one is
    /// named.
    fn create_request(&self, user_pool_id: &str, client_id: Option<&str>) -> Value {
        let mut body = Map::new();
        body.insert("UserPoolId".to_string(), json!(user_pool_id));
        if let Some(client_id) = client_id {
            body.insert("ClientId".to_string(), json!(client_id));
        }
        if let Some(members) = (self.body)().as_object() {
            for (member, value) in members {
                body.insert(member.clone(), value.clone());
            }
        }
        Value::Object(body)
    }

    /// Create one in `user_pool_id`, assigned to `client_id` when one is named,
    /// and return its minted id.
    async fn created(
        &self,
        router: &MultiServiceRouter,
        user_pool_id: &str,
        client_id: Option<&str>,
    ) -> String {
        let created = ok(
            router,
            self.create,
            &self.create_request(user_pool_id, client_id),
        )
        .await;
        created[self.created_member][self.id_member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: {} mints a {}, got {created}",
                    self.label, self.create, self.id_member
                )
            })
            .to_string()
    }

    /// The request that addresses the resource `id` of `user_pool_id`, with
    /// `client_id` when the operation takes one.
    fn addressed(&self, user_pool_id: &str, id: &str, client_id: Option<&str>) -> Value {
        let mut body = Map::new();
        body.insert("UserPoolId".to_string(), json!(user_pool_id));
        body.insert(self.id_member.to_string(), json!(id));
        if let Some(client_id) = client_id {
            body.insert("ClientId".to_string(), json!(client_id));
        }
        Value::Object(body)
    }

    /// The app clients the stored assignments of `id` name, in the order the
    /// listing reports them, gathered over every page.
    async fn assigned_clients(
        &self,
        router: &MultiServiceRouter,
        user_pool_id: &str,
        id: &str,
    ) -> Vec<String> {
        let mut clients = Vec::new();
        let mut next_token: Option<String> = None;
        loop {
            let mut body = self.addressed(user_pool_id, id, None);
            if let (Some(members), Some(token)) = (body.as_object_mut(), next_token.as_ref()) {
                members.insert("NextToken".to_string(), json!(token));
            }
            let payload = ok(router, self.list_associations, &body).await;
            let page = payload[self.associations_member]
                .as_array()
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: {} answers a list, got {payload}",
                        self.label, self.list_associations
                    )
                })
                .clone();
            for association in &page {
                clients.push(
                    association["ClientId"]
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!(
                                "case {:?}: an assignment names its app client, got {association}",
                                self.label
                            )
                        })
                        .to_string(),
                );
            }
            match payload["NextToken"].as_str() {
                Some(token) => next_token = Some(token.to_string()),
                None => break,
            }
        }
        clients
    }

    /// The one stored assignment of `id` to `client_id`, or `None` when the app
    /// client holds none.
    async fn assignment(
        &self,
        router: &MultiServiceRouter,
        user_pool_id: &str,
        id: &str,
        client_id: &str,
    ) -> Option<Value> {
        let payload = ok(
            router,
            self.list_associations,
            &self.addressed(user_pool_id, id, None),
        )
        .await;
        payload[self.associations_member]
            .as_array()
            .into_iter()
            .flatten()
            .find(|association| association["ClientId"] == json!(client_id))
            .cloned()
    }
}

#[tokio::test]
async fn an_assignment_is_one_record_every_operation_agrees_on() {
    let router = router();
    for case in assignables() {
        let label = case.label;
        let user_pool_id = pool(&router, "assignments").await;
        let first = client(&router, &user_pool_id, "first").await;
        let second = client(&router, &user_pool_id, "second").await;
        let id = case.created(&router, &user_pool_id, None).await;

        // A resource created without an app client is assigned to none.
        assert_eq!(
            case.assigned_clients(&router, &user_pool_id, &id).await,
            Vec::<String>::new(),
            "case {label:?}: a resource created without an app client is assigned to none"
        );

        // The assignment the assign answers names the pool, the resource, the app
        // client and the instant it was made.
        let answered = ok(
            &router,
            case.associate,
            &case.addressed(&user_pool_id, &id, Some(&first)),
        )
        .await;
        let association = answered[case.association_member].clone();
        assert_eq!(
            (
                association["UserPoolId"].clone(),
                association[case.id_member].clone(),
                association["ClientId"].clone()
            ),
            (
                json!(user_pool_id.clone()),
                json!(id.clone()),
                json!(first.clone())
            ),
            "case {label:?}: the assignment names the pool, the resource and the app client, \
             got {association}"
        );
        assert!(
            association["CreationDate"].is_number(),
            "case {label:?}: the assignment carries the instant it was made, got {association}"
        );

        // The listing reports exactly that record.
        assert_eq!(
            case.assignment(&router, &user_pool_id, &id, &first).await,
            Some(association.clone()),
            "case {label:?}: the listing reports the assignment the assign answered"
        );

        // Assigning an assignment that already stands changes nothing and answers
        // the standing one, down to the instant it was made.
        let again = ok(
            &router,
            case.associate,
            &case.addressed(&user_pool_id, &id, Some(&first)),
        )
        .await;
        assert_eq!(
            again[case.association_member], association,
            "case {label:?}: assigning again answers the standing assignment, got {again}"
        );
        assert_eq!(
            case.assigned_clients(&router, &user_pool_id, &id).await,
            vec![first.clone()],
            "case {label:?}: assigning again leaves one record"
        );

        // A second app client is a second record, and the listing is ordered by
        // app client so a paginating client reads each page once.
        ok(
            &router,
            case.associate,
            &case.addressed(&user_pool_id, &id, Some(&second)),
        )
        .await;
        let mut expected = vec![first.clone(), second.clone()];
        expected.sort();
        assert_eq!(
            case.assigned_clients(&router, &user_pool_id, &id).await,
            expected,
            "case {label:?}: every assigned app client is reported, in ascending order"
        );

        // Unassigning removes just that record and leaves the resource stored.
        ok(
            &router,
            case.disassociate,
            &case.addressed(&user_pool_id, &id, Some(&first)),
        )
        .await;
        assert_eq!(
            case.assigned_clients(&router, &user_pool_id, &id).await,
            vec![second.clone()],
            "case {label:?}: unassigning removes the one record it names"
        );
        let read = ok(
            &router,
            case.describe,
            &case.addressed(&user_pool_id, &id, None),
        )
        .await;
        assert_eq!(
            read[case.created_member][case.id_member],
            json!(id.clone()),
            "case {label:?}: the resource an app client left is still stored, got {read}"
        );

        // Unassigning an app client that holds no record changes nothing and
        // succeeds.
        ok(
            &router,
            case.disassociate,
            &case.addressed(&user_pool_id, &id, Some(&first)),
        )
        .await;
        assert_eq!(
            case.assigned_clients(&router, &user_pool_id, &id).await,
            vec![second.clone()],
            "case {label:?}: unassigning an app client that holds no record changes nothing"
        );
    }
}

#[tokio::test]
async fn an_absent_resource_or_app_client_is_refused() {
    let router = router();
    for case in assignables() {
        let label = case.label;
        let user_pool_id = pool(&router, "assignments-refusals").await;
        let assigned = client(&router, &user_pool_id, "assigned").await;
        let id = case.created(&router, &user_pool_id, None).await;

        // An id the pool does not hold names no resource to assign, unassign or
        // list the app clients of.
        for operation in [case.associate, case.disassociate, case.list_associations] {
            let client_id = (operation != case.list_associations).then_some(assigned.as_str());
            let (status, payload) = call(
                &router,
                operation,
                &case.addressed(&user_pool_id, UNMINTED_ID, client_id),
            )
            .await;
            assert_eq!(
                (status, error_code(&payload)),
                (400, "ResourceNotFoundException"),
                "case {label:?}: {operation} on an id the pool does not hold is refused, \
                 got {status} with {payload}"
            );
        }

        // An app client the pool does not hold is nothing to assign the resource
        // to.
        let (status, payload) = call(
            &router,
            case.associate,
            &case.addressed(&user_pool_id, &id, Some("absentclient")),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, "ResourceNotFoundException"),
            "case {label:?}: assigning to an app client the pool does not hold is refused, \
             got {status} with {payload}"
        );
        assert_eq!(
            case.assigned_clients(&router, &user_pool_id, &id).await,
            Vec::<String>::new(),
            "case {label:?}: a refused assign writes no record"
        );
    }
}

#[tokio::test]
async fn a_create_assigns_the_app_client_it_names_and_no_other() {
    let router = router();
    for case in assignables() {
        let label = case.label;
        let user_pool_id = pool(&router, "assignments-create").await;
        let named = client(&router, &user_pool_id, "named").await;

        let assigned = case.created(&router, &user_pool_id, Some(&named)).await;
        assert_eq!(
            case.assigned_clients(&router, &user_pool_id, &assigned)
                .await,
            vec![named.clone()],
            "case {label:?}: a create that names an app client assigns it"
        );

        let unassigned = case.created(&router, &user_pool_id, None).await;
        assert_eq!(
            case.assigned_clients(&router, &user_pool_id, &unassigned)
                .await,
            Vec::<String>::new(),
            "case {label:?}: a create that names no app client assigns none"
        );
    }
}

#[tokio::test]
async fn assigning_a_branding_style_moves_the_app_client_off_the_one_it_displayed() {
    let router = router();
    let case = &assignables()[0];
    let user_pool_id = pool(&router, "branding-move").await;
    let moved = client(&router, &user_pool_id, "moved").await;

    let displayed = case.created(&router, &user_pool_id, Some(&moved)).await;
    let requested = case.created(&router, &user_pool_id, None).await;
    ok(
        &router,
        case.associate,
        &case.addressed(&user_pool_id, &requested, Some(&moved)),
    )
    .await;

    assert_eq!(
        (
            case.assigned_clients(&router, &user_pool_id, &displayed)
                .await,
            case.assigned_clients(&router, &user_pool_id, &requested)
                .await
        ),
        (Vec::<String>::new(), vec![moved.clone()]),
        "case {:?}: the app client moves to the requested style in one step",
        case.label
    );

    // The style the app client left remains in the pool, and the app client now
    // displays the requested one.
    let left = ok(
        &router,
        case.describe,
        &case.addressed(&user_pool_id, &displayed, None),
    )
    .await;
    assert_eq!(
        left["ManagedLoginBranding"]["ManagedLoginBrandingId"],
        json!(displayed.clone()),
        "case {:?}: the style the app client left remains stored, got {left}",
        case.label
    );
    let by_client = ok(
        &router,
        "DescribeManagedLoginBrandingByClient",
        &json!({ "UserPoolId": user_pool_id, "ClientId": moved }),
    )
    .await;
    assert_eq!(
        by_client["ManagedLoginBranding"]["ManagedLoginBrandingId"],
        json!(requested.clone()),
        "case {:?}: a read by app client answers the style it was moved to, got {by_client}",
        case.label
    );
}

#[tokio::test]
async fn assigning_terms_documents_moves_the_app_client_within_one_terms_name_only() {
    let router = router();
    let terms_of_use = &assignables()[1];
    let privacy_policy = &assignables()[2];
    let user_pool_id = pool(&router, "terms-move").await;
    let moved = client(&router, &user_pool_id, "moved").await;

    let displayed = terms_of_use
        .created(&router, &user_pool_id, Some(&moved))
        .await;
    let requested = terms_of_use.created(&router, &user_pool_id, None).await;
    let other_name = privacy_policy
        .created(&router, &user_pool_id, Some(&moved))
        .await;
    ok(
        &router,
        terms_of_use.associate,
        &terms_of_use.addressed(&user_pool_id, &requested, Some(&moved)),
    )
    .await;

    assert_eq!(
        (
            terms_of_use
                .assigned_clients(&router, &user_pool_id, &displayed)
                .await,
            terms_of_use
                .assigned_clients(&router, &user_pool_id, &requested)
                .await,
            privacy_policy
                .assigned_clients(&router, &user_pool_id, &other_name)
                .await
        ),
        (
            Vec::<String>::new(),
            vec![moved.clone()],
            vec![moved.clone()]
        ),
        "the app client moves within terms-of-use and keeps its privacy-policy assignment"
    );

    // Each name is read back through the app client, and the set it left remains
    // in the pool.
    for (terms_name, expected) in [
        ("terms-of-use", requested.clone()),
        ("privacy-policy", other_name.clone()),
    ] {
        let read = ok(
            &router,
            "DescribeTermsByClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": moved,
                "TermsName": terms_name,
            }),
        )
        .await;
        assert_eq!(
            read["Terms"]["TermsId"],
            json!(expected),
            "case {terms_name:?}: a read by app client answers the set it displays, got {read}"
        );
    }
    let left = ok(
        &router,
        "DescribeTerms",
        &json!({ "UserPoolId": user_pool_id, "TermsId": displayed }),
    )
    .await;
    assert_eq!(
        (
            left["Terms"]["TermsId"].clone(),
            left["Terms"]["ClientId"].clone()
        ),
        (json!(displayed.clone()), json!("")),
        "the set the app client left remains stored and reports no app client, got {left}"
    );
}

#[tokio::test]
async fn the_style_listing_reports_every_style_of_the_pool_with_its_name() {
    let router = router();
    let user_pool_id = pool(&router, "branding-listing").await;
    let named = client(&router, &user_pool_id, "named").await;

    // Three styles: one assigned at creation, one created without an app client,
    // and one carrying the friendly name a listing reports.
    let assigned = ok(
        &router,
        "CreateManagedLoginBranding",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": named,
            "UseCognitoProvidedValues": true,
        }),
    )
    .await;
    let unassigned = ok(
        &router,
        "CreateManagedLoginBranding",
        &json!({ "UserPoolId": user_pool_id, "UseCognitoProvidedValues": true }),
    )
    .await;
    let with_name = ok(
        &router,
        "CreateManagedLoginBranding",
        &json!({
            "UserPoolId": user_pool_id,
            "ManagedLoginBrandingName": "checkout",
            "UseCognitoProvidedValues": true,
        }),
    )
    .await;

    // The friendly name is stored, so a read of that style answers it.
    assert_eq!(
        with_name["ManagedLoginBranding"]["ManagedLoginBrandingName"],
        json!("checkout"),
        "a create that names the style answers that name, got {with_name}"
    );

    // Every style of the pool is listed, whatever app client displays it, and one
    // page at a time.
    let mut listed: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut body = Map::new();
        body.insert("UserPoolId".to_string(), json!(user_pool_id));
        body.insert("MaxResults".to_string(), json!(1));
        if let Some(token) = next_token.as_ref() {
            body.insert("NextToken".to_string(), json!(token));
        }
        let payload = ok(
            &router,
            "ListManagedLoginBrandings",
            &Value::Object(body),
        )
        .await;
        let page = payload["ManagedLoginBrandings"]
            .as_array()
            .unwrap_or_else(|| panic!("ListManagedLoginBrandings answers a list, got {payload}"))
            .clone();
        assert!(
            page.len() <= 1,
            "a page serves at most the MaxResults asked for, got {page:?}"
        );
        listed.extend(page);
        match payload["NextToken"].as_str() {
            Some(token) => next_token = Some(token.to_string()),
            None => break,
        }
    }

    let mut ids: Vec<&str> = listed
        .iter()
        .filter_map(|summary| summary["ManagedLoginBrandingId"].as_str())
        .collect();
    ids.sort_unstable();
    let mut expected: Vec<&str> = [&assigned, &unassigned, &with_name]
        .iter()
        .filter_map(|created| created["ManagedLoginBranding"]["ManagedLoginBrandingId"].as_str())
        .collect();
    expected.sort_unstable();
    assert_eq!(
        ids, expected,
        "every style of the pool is listed over the pages, got {listed:?}"
    );

    // A summary renders the stored style: its id, its friendly name, its pool and
    // its default-style flag, and no settings or assets.
    let summary = listed
        .iter()
        .find(|summary| {
            summary["ManagedLoginBrandingId"]
                == with_name["ManagedLoginBranding"]["ManagedLoginBrandingId"]
        })
        .unwrap_or_else(|| panic!("the named style is listed, got {listed:?}"));
    assert_eq!(
        (
            summary["ManagedLoginBrandingName"].clone(),
            summary["UserPoolId"].clone(),
            summary["UseCognitoProvidedValues"].clone(),
            summary.get("Settings").cloned(),
            summary.get("Assets").cloned(),
        ),
        (
            json!("checkout"),
            json!(user_pool_id.clone()),
            json!(true),
            None,
            None,
        ),
        "a summary renders the stored style without its settings and assets, got {summary}"
    );
}
