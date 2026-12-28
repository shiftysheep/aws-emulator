// SPDX-License-Identifier: CC0-1.0

//! What Service Catalog's error paths SAY, driven as awsJson1_1 requests through the same
//! `MultiServiceRouter` the production emulator mounts.
//!
//! Four rules, each asserted over a SET of inputs rather than one:
//!
//! * the page-size ceiling a paginated read enforces BEYOND its modelled range is that
//!   operation's own: `ListPortfolios` is recorded refusing a `PageSize` past twenty through
//!   request validation — HTTP 400 `ValidationException` with the lowercase `message`
//!   carrying the constraint envelope — while the sibling reads whose member targets the
//!   same wider shape serve every value that shape admits (`PageSize` `@range 0..20`, or
//!   `PageSizeMax100` `@range 0..100`; `smithy_query query="shape"
//!   shape="PageSizeMax100,ListPortfoliosInput"`);
//! * the read that DESCRIBES a provisioned product states the member it resolves one by —
//!   its `Id`, both members being optional — whichever member the caller supplied, so a
//!   lookup by `Name` leaves it absent and it reads as the literal `null`;
//! * a delete refused because dependents remain names the resource, its id and the kind of
//!   dependent still there;
//! * a refusal about the association between a self-service action and a product version
//!   names the whole (action, product, version) triple that association IS, and a request
//!   that supplies BOTH members of an id/name pair is refused in the words of those two
//!   members.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product, emulator, error_code, first_provisioning_artifact_id,
    message, seed_launch_path,
};

/// The largest page `ListPortfolios` serves: the maximum of the model's narrow page-size
/// shape (`PageSize`, `@range 0..20`), which most of this service's paginated inputs target
/// and which that operation's own request validation holds its wider member to as well.
const MAX_PAGE_SIZE: i64 = 20;

/// The largest `PageSize` the wider shape admits (`PageSizeMax100`, `@range 0..100`), which
/// is what a read with no ceiling of its own serves.
const MAX_WIDE_PAGE_SIZE: i64 = 100;

/// The error code request validation refuses a request with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The sentence a `PageSize` past [`MAX_PAGE_SIZE`] is refused with: AWS's
/// constraint-violation envelope over one clause, naming the member in the lowerCamel
/// spelling a violation path uses and stating the ceiling as the requirement.
fn page_size_refusal(page_size: i64) -> String {
    format!(
        "1 validation error detected: Value '{page_size}' at 'pageSize' failed to satisfy \
         constraint: Member must have value less than or equal to {MAX_PAGE_SIZE}"
    )
}

/// The paginated operations whose `PageSize` member the MODEL lets reach past the ceiling
/// (target `PageSizeMax100`) and that no recording shows refusing a value it admits, each
/// with the other members it requires: the rule is about the member, so every page size is
/// asked of all of them.
fn wide_page_size_operations(portfolio_id: &str, product_id: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "ListPortfoliosForProduct",
            json!({"ProductId": product_id}),
        ),
        ("ListAcceptedPortfolioShares", json!({})),
        (
            "DescribePortfolioShares",
            json!({"PortfolioId": portfolio_id, "Type": "ACCOUNT"}),
        ),
        ("SearchProducts", json!({})),
    ]
}

/// RULE: the ceiling `ListPortfolios` is recorded enforcing is that operation's own. A
/// `PageSize` within it is served; one past it is refused by request validation with the
/// constraint envelope, while the sibling reads carrying the same wider member serve every
/// value that member admits — and the store is left alone either way.
#[tokio::test]
async fn a_page_size_past_the_ceiling_is_refused_by_request_validation() {
    let router = emulator();
    let portfolio_id = create_portfolio(&router, "paged-portfolio", "acme", &[], "portfolio").await;
    let product_id = create_product(&router, "paged-product", "product").await;
    seed_launch_path(&router, &product_id, &portfolio_id).await;

    // Rows differ along the page size asked for: the modelled default, the smallest, the
    // ceiling itself, the first value past it, one between it and the wider shape's
    // maximum, and that maximum.
    let served = [0_i64, 1, MAX_PAGE_SIZE];
    let past_the_ceiling = [MAX_PAGE_SIZE + 1, 50, MAX_WIDE_PAGE_SIZE];

    for page_size in served.into_iter().chain(past_the_ceiling) {
        for (operation, request) in wide_page_size_operations(&portfolio_id, &product_id) {
            let case = format!("{operation} at PageSize {page_size}");
            let mut asked = request.clone();
            asked["PageSize"] = json!(page_size);
            let (status, body) = call(&router, operation, &asked).await;
            assert_eq!(
                status, 200,
                "case {case:?}: a PageSize the member's own shape admits is served by a read \
                 with no ceiling of its own, got {status} with {body}"
            );
        }
    }

    for page_size in served {
        let case = format!("ListPortfolios at PageSize {page_size}");
        let (status, body) = call(&router, "ListPortfolios", &json!({ "PageSize": page_size })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a PageSize within the ceiling is served, got {status} with {body}"
        );
    }
    for page_size in past_the_ceiling {
        let case = format!("ListPortfolios at PageSize {page_size}");
        let (status, body) = call(&router, "ListPortfolios", &json!({ "PageSize": page_size })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a PageSize past the ceiling is refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected the request-validation refusal, got {body}"
        );
        assert_eq!(
            // The member request validation carries its sentence in is the LOWERCASE
            // `message`, which is what a client reads it from.
            body["message"].as_str(),
            Some(page_size_refusal(page_size).as_str()),
            "case {case:?}: unexpected refusal sentence in {body}"
        );
    }

    // None of those refusals disturbed the store: the portfolio is still listed.
    let (status, listed) = call(&router, "ListPortfolios", &json!({})).await;
    assert_eq!(
        status, 200,
        "case \"after the refusals\": expected the list to be served, got {status} with {listed}"
    );
    let ids: Vec<&str> = listed["PortfolioDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a list of portfolios, got {listed}"))
        .iter()
        .filter_map(|detail| detail["Id"].as_str())
        .collect();
    assert_eq!(
        ids,
        vec![portfolio_id.as_str()],
        "case \"after the refusals\": the stored portfolio must still be listed, got {listed}"
    );
}

/// RULE: the read that describes a provisioned product states the `Id` member it resolves
/// one by, whichever member the caller supplied — so a lookup by `Name` states the literal
/// `null`, that member being absent.
#[tokio::test]
async fn the_describe_not_found_states_the_id_member_it_resolves_by() {
    let router = emulator();

    // Rows differ along the member the lookup used and the shape of the identifier: a
    // well-formed id nothing carries, an id at the modelled minimum length, a name at the
    // minimum, and a name of the shape a provisioned product's really has.
    let cases = [
        ("Id", "pp-000000000000"),
        ("Id", "p"),
        ("Name", "q"),
        ("Name", "a-provisioned-product-nothing-stores"),
    ];

    for (member, identifier) in cases {
        let case = format!("{member} {identifier:?}");
        let (status, refused) = call(
            &router,
            "DescribeProvisionedProduct",
            &json!({member: identifier}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: an identifier that resolves nothing is refused, got {status} with \
             {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found, got {refused}"
        );
        let stated = if member == "Id" { identifier } else { "null" };
        assert_eq!(
            message(&refused),
            format!("Provisioned product not found: {stated}"),
            "case {case:?}: unexpected refusal sentence in {refused}"
        );
    }
}

/// RULE: a request that supplies BOTH members of one of this service's id/name pairs is
/// refused naming those two members as words, and nothing else.
#[tokio::test]
async fn both_members_of_an_id_and_name_pair_is_refused_in_the_words_of_the_pair() {
    let router = emulator();
    let portfolio_id = create_portfolio(&router, "pair-portfolio", "acme", &[], "portfolio").await;
    let product_id = create_product(&router, "pair-product", "product").await;
    seed_launch_path(&router, &product_id, &portfolio_id).await;

    // Rows differ along WHICH pair is supplied twice — and so along how many words each
    // member's name is spelled out of, one through three — and along the operation that
    // reads it.
    let cases: [(&str, &str, Value, &str); 3] = [
        (
            "the id/name pair of the provisioned-product read",
            "DescribeProvisionedProduct",
            json!({"Id": "pp-000000000000", "Name": "nothing-by-this-name"}),
            "Id and Name cannot be both specified",
        ),
        (
            "the product pair of the launch read",
            "DescribeProvisioningParameters",
            json!({
                "ProductId": product_id,
                "ProductName": "pair-product",
                "ProvisioningArtifactId": "pa-000000000000",
            }),
            "Product Id and Product Name cannot be both specified",
        ),
        (
            "the provisioned-product pair of the outputs read",
            "GetProvisionedProductOutputs",
            json!({
                "ProvisionedProductId": "pp-000000000000",
                "ProvisionedProductName": "nothing-by-this-name",
            }),
            "Provisioned Product Id and Provisioned Product Name cannot be both specified",
        ),
    ];

    for (case, operation, request, expected) in cases {
        let (status, refused) = call(&router, operation, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: both members of the pair is refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "InvalidParametersException",
            "case {case:?}: expected the modelled parameter error, got {refused}"
        );
        assert_eq!(
            message(&refused),
            expected,
            "case {case:?}: unexpected refusal sentence in {refused}"
        );
    }
}

/// Create one self-service action and answer the id the service minted.
async fn create_service_action(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        router,
        "CreateServiceAction",
        &json!({
            "Name": name,
            "DefinitionType": "SSM_AUTOMATION",
            "Definition": {"Name": "AWS-RestartEC2Instance", "Version": "1"},
            "IdempotencyToken": format!("{name}-token"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "seed CreateServiceAction({name:?}): expected 200, got {status} with {created}"
    );
    created["ServiceActionDetail"]["ServiceActionSummary"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seed CreateServiceAction({name:?}): no Id in {created}"))
        .to_string()
}

/// Associate one action with one product version, expecting the call to be served.
async fn associate(router: &MultiServiceRouter, product_id: &str, artifact_id: &str, action: &str) {
    let (status, body) = call(
        router,
        "AssociateServiceActionWithProvisioningArtifact",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": artifact_id,
            "ServiceActionId": action,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "seed AssociateServiceActionWithProvisioningArtifact: expected 200, got {status} with \
         {body}"
    );
}

/// RULE: a delete refused because dependents remain names the resource, its id and the kind
/// of dependent still there — and once no dependent is left the delete goes through.
#[tokio::test]
async fn a_delete_refused_for_remaining_dependents_names_them() {
    let router = emulator();
    let product_id = create_product(&router, "in-use-product", "product").await;
    let artifact_id = first_provisioning_artifact_id(&router, &product_id).await;

    // Rows differ along how many versions carry the action — one, then two — because the
    // refusal names the KIND of dependent rather than the one that held it.
    let second_product = create_product(&router, "in-use-product-2", "product-2").await;
    let second_artifact = first_provisioning_artifact_id(&router, &second_product).await;
    let carriers: [&[(&str, &str)]; 2] = [
        &[(&product_id, &artifact_id)],
        &[(&product_id, &artifact_id), (&second_product, &second_artifact)],
    ];

    for (index, versions) in carriers.into_iter().enumerate() {
        let case = format!("{} version(s) carry the action", versions.len());
        let action_id = create_service_action(&router, &format!("held-action-{index}")).await;
        for (product, artifact) in versions {
            associate(&router, product, artifact, &action_id).await;
        }

        let (status, refused) = call(&router, "DeleteServiceAction", &json!({"Id": action_id})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: an action a version carries cannot be deleted, got {status} with \
             {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceInUseException",
            "case {case:?}: expected the modelled in-use error, got {refused}"
        );
        assert_eq!(
            message(&refused),
            format!("Action {action_id} still has associated ProvisioningArtifacts"),
            "case {case:?}: unexpected refusal sentence in {refused}"
        );

        // The refused delete kept the action: it still reads back.
        let (status, described) = call(
            &router,
            "DescribeServiceAction",
            &json!({"Id": action_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the refused delete must keep the action, got {status} with {described}"
        );
        assert_eq!(
            described["ServiceActionDetail"]["ServiceActionSummary"]["Id"].as_str(),
            Some(action_id.as_str()),
            "case {case:?}: expected the stored action, got {described}"
        );

        // Released of every dependent, the action deletes and stops resolving.
        for (product, artifact) in versions {
            let (status, body) = call(
                &router,
                "DisassociateServiceActionFromProvisioningArtifact",
                &json!({
                    "ProductId": product,
                    "ProvisioningArtifactId": artifact,
                    "ServiceActionId": action_id,
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the disassociation to be served, got {status} with {body}"
            );
        }
        let (status, deleted) = call(&router, "DeleteServiceAction", &json!({"Id": action_id})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a released action deletes, got {status} with {deleted}"
        );
        let (status, gone) = call(
            &router,
            "DescribeServiceAction",
            &json!({"Id": action_id}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a deleted action stops resolving, got {status} with {gone}"
        );
    }
}

/// RULE: a refusal about the association between a self-service action and a product
/// version names the whole (action, product, version) triple that association IS.
#[tokio::test]
async fn an_association_refusal_names_the_whole_triple() {
    let router = emulator();
    let product_id = create_product(&router, "triple-product", "product").await;
    let artifact_id = first_provisioning_artifact_id(&router, &product_id).await;
    let other_product = create_product(&router, "triple-product-2", "product-2").await;
    let other_artifact = first_provisioning_artifact_id(&router, &other_product).await;
    let action_id = create_service_action(&router, "triple-action").await;
    let unassociated = create_service_action(&router, "triple-action-2").await;
    associate(&router, &product_id, &artifact_id, &action_id).await;

    // Rows differ along WHICH third of the triple the request got wrong: the action, and
    // the version it is asked about — including a version that really carries the action,
    // but of another product.
    let cases = [
        (
            "an action associated with no version",
            product_id.as_str(),
            artifact_id.as_str(),
            unassociated.as_str(),
        ),
        (
            "a version of another product",
            other_product.as_str(),
            other_artifact.as_str(),
            action_id.as_str(),
        ),
    ];

    for (case, product, artifact, action) in cases {
        let (status, refused) = call(
            &router,
            "DisassociateServiceActionFromProvisioningArtifact",
            &json!({
                "ProductId": product,
                "ProvisioningArtifactId": artifact,
                "ServiceActionId": action,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a pair the store does not hold is refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found, got {refused}"
        );
        assert_eq!(
            message(&refused),
            format!(
                "Service action {action} is not associated with product {product} and \
                 provisioningArtifact {artifact}"
            ),
            "case {case:?}: unexpected refusal sentence in {refused}"
        );
    }

    // The pair that IS stored states the same triple from the other side of the rule: a
    // second association of it is the duplicate.
    let (status, duplicate) = call(
        &router,
        "AssociateServiceActionWithProvisioningArtifact",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": artifact_id,
            "ServiceActionId": action_id,
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"the pair already stored\": a second association is refused, got {status} with \
         {duplicate}"
    );
    assert_eq!(
        error_code(&duplicate),
        "DuplicateResourceException",
        "case \"the pair already stored\": expected the modelled duplicate, got {duplicate}"
    );
    assert_eq!(
        message(&duplicate),
        format!(
            "Service action {action_id} is already associated with product {product_id} and \
             provisioningArtifact {artifact_id}"
        ),
        "case \"the pair already stored\": unexpected refusal sentence in {duplicate}"
    );

    // The association that IS stored is untouched by those refusals: it still disassociates.
    let (status, body) = call(
        &router,
        "DisassociateServiceActionFromProvisioningArtifact",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": artifact_id,
            "ServiceActionId": action_id,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the stored association\": expected it to be removed, got {status} with {body}"
    );
}

/// RULE: a request that addresses a provisioning artifact BY ITS ID and resolves none is
/// refused naming the modelled shape and that id.
#[tokio::test]
async fn an_artifact_addressed_by_an_id_nothing_carries_names_the_id_lookup() {
    let router = emulator();
    let product_id = create_product(&router, "artifact-product", "product").await;
    let action_id = create_service_action(&router, "artifact-action").await;

    // Rows differ along the shape of the absent id: a well-formed one nothing carries, one
    // at the modelled minimum length, and one made of the other characters the modelled
    // `Id` pattern `^[a-zA-Z0-9_\-]*$` admits.
    for unknown in ["pa-000000000000", "p", "pa_000-ZZ"] {
        let case = format!("ProvisioningArtifactId {unknown:?}");
        let (status, refused) = call(
            &router,
            "AssociateServiceActionWithProvisioningArtifact",
            &json!({
                "ProductId": product_id,
                "ProvisioningArtifactId": unknown,
                "ServiceActionId": action_id,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a version nothing carries is refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found, got {refused}"
        );
        assert_eq!(
            message(&refused),
            format!("ProvisioningArtifact not found for id: {unknown}"),
            "case {case:?}: unexpected refusal sentence in {refused}"
        );
    }
}
