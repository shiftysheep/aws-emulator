// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how many PATH VARIABLE children one resource may have.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client sees,
//! not what a handler returns. The emulator and the `CreateRestApi` / `CreateResource` /
//! `GetResources` helpers are this crate's existing harness, reused from
//! `rest_api_lifecycle`.
//!
//! The RULE under test: a resource's children are matched against ONE segment of the request
//! path and a path variable matches whatever that segment holds, so a parent admits at most
//! one path-variable child. A second one — whatever it is named, and whether it is greedy or
//! not — is refused with `BadRequestException`, naming the sibling that already holds that
//! place, and nothing is stored; a variable child under a DIFFERENT parent is accepted, which
//! is what makes the rule one about siblings.

use serde_json::{json, Value};

use service_com_amazonaws_apigateway_backplanecontrolservice::ops::create_resource::{
    sibling_clash_message, sibling_path_variable_clash,
};

use crate::rest_api_lifecycle::{
    assert_failure, create_api, page_items, resource_under, string_member, Answer, Gateway,
};

/// `CreateResource` of `path_part` under `parent`, as sent.
async fn create_resource(gateway: &Gateway, api: &str, parent: &str, path_part: &str) -> Answer {
    gateway
        .call(
            "POST",
            &format!("/restapis/{api}/resources/{parent}"),
            Some(json!({ "pathPart": path_part })),
        )
        .await
}

/// The resources `api` holds, as `GetResources` reports them.
async fn resources_of(gateway: &Gateway, api: &str, case: &str) -> Vec<Value> {
    let listed = gateway
        .call("GET", &format!("/restapis/{api}/resources?limit=500"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case} / GetResources: expected 200, got {} with {:?}",
        listed.status, listed.body
    );
    page_items(&listed.body, case)
}

#[tokio::test]
async fn a_parent_admits_one_path_variable_child_and_refuses_a_second() {
    // Rows differ along what the rule generalises over: the variable the parent already has
    // and the one the second call asks for — a plain variable, a greedy one, and names of
    // different length and case — so no row is refused for the spelling of its name.
    let rows: &[(&str, &str, &str)] = &[
        ("two plain variables", "{id}", "{title}"),
        ("a greedy variable beside a plain one", "{id}", "{proxy+}"),
        ("a plain variable beside a greedy one", "{proxy+}", "{id}"),
        ("two greedy variables", "{rest+}", "{proxy+}"),
        ("a mixed-case name", "{id}", "{ItemId2}"),
        ("a single-character name", "{i}", "{x}"),
    ];

    for (case, first, second) in rows {
        let gateway = Gateway::new();
        let (api, root) = create_api(&gateway, "sibling-path-variables").await;
        let shelf = resource_under(&gateway, &api, &root, "shelf").await;

        let accepted = create_resource(&gateway, &api, &shelf, first).await;
        assert_eq!(
            accepted.status, 201,
            "case {case}: expected the first variable child to be created, got {} with {:?}",
            accepted.status, accepted.body
        );
        let before = resources_of(&gateway, &api, case).await;

        let refused = create_resource(&gateway, &api, &shelf, second).await;
        assert_failure(&refused, 400, "BadRequestException", case);
        assert_eq!(
            refused.body["message"].as_str(),
            Some(sibling_path_variable_clash(first).as_str()),
            "case {case}: expected the sibling sentence naming {first}, got {:?}",
            refused.body["message"]
        );
        assert_eq!(
            resources_of(&gateway, &api, case).await,
            before,
            "case {case}: expected the refused call to store nothing"
        );

        // A variable child under ANOTHER parent is accepted: the rule bounds the siblings of
        // one parent, not the api.
        let aisle = resource_under(&gateway, &api, &root, "aisle").await;
        let elsewhere = create_resource(&gateway, &api, &aisle, second).await;
        assert_eq!(
            elsewhere.status, 201,
            "case {case}: expected a variable child under another parent, got {} with {:?}",
            elsewhere.status, elsewhere.body
        );
        assert_eq!(
            string_member(&elsewhere.body, "path", case),
            format!("/aisle/{second}"),
            "case {case}: expected the materialised path under the other parent"
        );
    }
}

#[tokio::test]
async fn the_same_variable_name_twice_is_the_sibling_name_clash_it_has_always_been() {
    // The adjacent rule: two children of one parent cannot share a path part, whatever that
    // part is, which is the CONFLICT a repeated name earns rather than the variable rule
    // above. Rows span a plain part and both variable forms.
    for part in ["pets", "{id}", "{proxy+}"] {
        let case = format!("CreateResource({part:?}) twice under one parent");
        let gateway = Gateway::new();
        let (api, root) = create_api(&gateway, "sibling-name-clash").await;
        let shelf = resource_under(&gateway, &api, &root, "shelf").await;

        let accepted = create_resource(&gateway, &api, &shelf, part).await;
        assert_eq!(
            accepted.status, 201,
            "case {case}: expected the first child to be created, got {} with {:?}",
            accepted.status, accepted.body
        );
        let refused = create_resource(&gateway, &api, &shelf, part).await;
        assert_failure(&refused, 409, "ConflictException", &case);
        assert_eq!(
            refused.body["message"].as_str(),
            Some(sibling_clash_message(part).as_str()),
            "case {case}: expected the name-clash sentence, got {:?}",
            refused.body["message"]
        );
    }
}
