// SPDX-License-Identifier: CC0-1.0

//! What every reader of a portal reports about its PUBLISH STATE and its PREVIEW, and what
//! an `UpdatePortal` writes — driven through the same router the emulator serves with.
//!
//! The rules under test, all stated by this service's own model:
//!
//! 1. A portal carries a publish state from the moment it is created: `publishStatus` is
//!    `DISABLED` — publishing is off for a portal nothing has published — and every reader
//!    of the portal (`CreatePortal`, `GetPortal`, `ListPortals`, `UpdatePortal`) reports
//!    that one record, so the state is reachable without a publish request.
//! 2. A portal carries a preview of its content from the moment it is created: the create
//!    starts the build `CreatePortalPreview` starts again, so `GetPortal`, `ListPortals` and
//!    `UpdatePortal` report a `Preview` — `PREVIEW_IN_PROGRESS` until the build falls ready
//!    and `PREVIEW_READY` from that instant, with `previewUrl` "present when `previewStatus`
//!    is `PREVIEW_READY`" and absent otherwise.
//! 3. A `previewUrl` is an address the caller FOLLOWS, so it leads back to the endpoint this
//!    emulator is reached at, and a fetch of it renders the portal's stored content.
//! 4. `UpdatePortal` changes "only the fields supplied in the request": a supplied member
//!    replaces the stored one and an absent one leaves it exactly as it was, so a later
//!    `GetPortal` answers what the update wrote.
//!
//! Each table spans the class rather than one request: the portals differ in the content,
//! logo, monitor, tags and included products they carry, and the updates differ in which
//! members they supply — the content, the logo, the included products, the monitor, the
//! authorization and the custom domain.
//!
//! Where a case is about a transition the CLOCK owes, the instant that transition falls due
//! is moved in the store rather than waited for ([`pin_the_preview_build`]), so what the
//! suite observes never depends on how fast the host runs it.

use serde_json::{json, Value};
use service_com_amazonaws_apiportal_apiportalcontrolservice::state::{
    portal_preview_path, ComAmazonawsApiportalApiportalcontrolserviceState,
};

use crate::product_harness::{
    no_custom_domain, portal_content, portal_create_request, Answer, Emulator, ACCOUNT_ID, REGION,
};

/// The publish state a portal that nothing has published reports, and the states a preview
/// build is in (`smithy_query(query="shape", shape="PublishStatus")` and
/// `smithy_query(query="shape", shape="PreviewStatus")`).
const PUBLISH_STATUS_DISABLED: &str = "DISABLED";
const PREVIEW_STATUS_IN_PROGRESS: &str = "PREVIEW_IN_PROGRESS";
const PREVIEW_STATUS_READY: &str = "PREVIEW_READY";

/// The media type a page served from this emulator's own origin announces.
const HTML_MEDIA_TYPE: &str = "text/html; charset=utf-8";

/// An instant no run of this suite reaches, for pinning a build that must still be
/// running, and the instant every build is already due at, for one that must be ready.
const NEVER_DUE_MILLIS: i64 = i64::MAX;
const ALREADY_DUE_MILLIS: i64 = 0;

/// A `CreatePortal` request carrying `portalContent` and nothing optional, over the
/// portal fixtures every suite of this crate shares
/// ([`crate::product_harness::portal_create_request`]).
fn create_request(display_name: &str, description: Option<&str>) -> Value {
    portal_create_request(display_name, description, no_custom_domain())
}

/// The ARN of a product of this emulator's account.
fn product_arn(product_id: &str) -> String {
    format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:products/{product_id}")
}

/// Create a portal from `request` and answer the create's answer and the `portalId`.
async fn portal_from(emulator: &Emulator, case: &str, request: &Value) -> (Answer, String) {
    let created = emulator.create_portal(request).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreatePortal must answer 201, got {} with {:?}",
        created.status, created.body
    );
    let portal_id = created.string("portalId").to_string();
    (created, portal_id)
}

/// Move the instant the preview build of `portal_id` falls ready to `due_millis`, so what
/// a reader reports about that build is decided by the store and not by the host's speed.
fn pin_the_preview_build(emulator: &Emulator, portal_id: &str, due_millis: i64) {
    let state = emulator
        .engine
        .state::<ComAmazonawsApiportalApiportalcontrolserviceState>();
    let mut store = state.lock();
    let portal = store
        .portals
        .get_mut(portal_id)
        .unwrap_or_else(|| panic!("the portal {portal_id:?} must be in the store"));
    portal.preview_ready_due_millis = due_millis;
}

/// The preview build the store holds for `portal_id`: the status it is in and the instant
/// it falls ready. Read WITHOUT going through an operation, so no transition is settled by
/// the reading and the two values are exactly what the last write left.
fn stored_preview_build(emulator: &Emulator, portal_id: &str) -> (Option<String>, i64) {
    let state = emulator
        .engine
        .state::<ComAmazonawsApiportalApiportalcontrolserviceState>();
    let store = state.lock();
    let portal = store
        .portals
        .get(portal_id)
        .unwrap_or_else(|| panic!("the portal {portal_id:?} must be in the store"));
    (
        portal.preview_status.clone(),
        portal.preview_ready_due_millis,
    )
}

/// One row of the reader table: what the portal carries, as a `CreatePortal` request.
struct PortalCase {
    case: &'static str,
    /// Whether the row's portal includes a product the emulator holds.
    includes_a_product: bool,
    request: fn() -> Value,
}

/// RULE 1 and 2: every reader of a portal reports the publish state it was created with and
/// the preview of its content, and the three readers report one record.
///
/// The rows span what a portal carries: the smallest content the model admits, a portal with
/// a description, a portal with a logo, a monitor and tags, and one that includes a product.
#[tokio::test]
async fn every_reader_of_a_portal_reports_its_publish_state_and_its_preview() {
    let rows = [
        PortalCase {
            case: "the smallest portal the model admits",
            includes_a_product: false,
            request: || create_request("abc", None),
        },
        PortalCase {
            case: "a portal with a description",
            includes_a_product: false,
            request: || create_request("documented portal", Some("what this portal publishes")),
        },
        PortalCase {
            case: "a portal with a logo, a monitor and tags",
            includes_a_product: false,
            request: || {
                let mut request = create_request("decorated portal", Some("themed"));
                request["logoUri"] = json!("s3://portal-assets/logo.png");
                request["rumAppMonitorName"] = json!("portal-monitor");
                request["tags"] = json!({"team": "docs"});
                request
            },
        },
        PortalCase {
            case: "a portal that includes a product",
            includes_a_product: true,
            request: || create_request("including portal", Some("includes one product")),
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let mut request = (row.request)();
        if row.includes_a_product {
            let product_id = emulator.product_with_name("included product").await;
            request["includedProductArns"] = json!([product_arn(&product_id)]);
        }
        let (created, portal_id) = portal_from(&emulator, case, &request).await;

        assert_eq!(
            created.body["publishStatus"],
            json!(PUBLISH_STATUS_DISABLED),
            "case {case:?}: CreatePortal must report publishStatus \
             {PUBLISH_STATUS_DISABLED:?}, got {:?}",
            created.body["publishStatus"]
        );

        // The create STARTED a build of the content it persisted: the store holds one, and
        // it is still running, so the portal has a preview from the moment it exists.
        let (status, due) = stored_preview_build(&emulator, &portal_id);
        assert_eq!(
            status.as_deref(),
            Some(PREVIEW_STATUS_IN_PROGRESS),
            "case {case:?}: the create must start a preview build, got {status:?}"
        );
        assert!(
            due > ALREADY_DUE_MILLIS,
            "case {case:?}: a started build must fall ready at an instant of its own, got \
             {due}"
        );
        // Pinned so every reader below answers about the same build, whatever the host's
        // speed between these calls.
        pin_the_preview_build(&emulator, &portal_id, NEVER_DUE_MILLIS);

        let read = emulator.get_portal(&portal_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetPortal must answer 200, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body["publishStatus"],
            json!(PUBLISH_STATUS_DISABLED),
            "case {case:?}: GetPortal must report publishStatus {PUBLISH_STATUS_DISABLED:?}, \
             got {:?}",
            read.body["publishStatus"]
        );
        assert_eq!(
            read.body["preview"]["previewStatus"],
            json!(PREVIEW_STATUS_IN_PROGRESS),
            "case {case:?}: a build that has not fallen ready must report \
             {PREVIEW_STATUS_IN_PROGRESS:?}, got {:?}",
            read.body["preview"]
        );
        assert!(
            read.body["preview"]["previewUrl"].is_null(),
            "case {case:?}: previewUrl is reported only for a finished build, got {:?}",
            read.body["preview"]["previewUrl"]
        );

        let listed = emulator.list_portals("").await;
        let summary = listed.items()[0].clone();
        for member in ["publishStatus", "preview"] {
            assert_eq!(
                summary[member], read.body[member],
                "case {case:?}: the ListPortals summary must report the {member} GetPortal \
                 reports, got {:?} against {:?}",
                summary[member], read.body[member]
            );
        }

        // And the update path reports the same two members, from the same record.
        let updated = emulator
            .update_portal(&portal_id, &json!({"rumAppMonitorName": "renamed-monitor"}))
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: UpdatePortal must answer 200, got {} with {:?}",
            updated.status, updated.body
        );
        for member in ["publishStatus", "preview"] {
            assert_eq!(
                updated.body[member], read.body[member],
                "case {case:?}: UpdatePortal must report the {member} every other reader \
                 reports, got {:?} against {:?}",
                updated.body[member], read.body[member]
            );
        }
    }
}

/// RULE 2 and 3: once the build falls ready the portal reports `PREVIEW_READY` with a
/// `previewUrl`, that URL is an address this emulator serves, and a fetch of it renders the
/// portal's stored content.
///
/// The rows span the content a page renders: a portal with a description and an included
/// product, one with neither, and one whose display name and description carry characters
/// that would otherwise open an element of the page they are written into.
#[tokio::test]
async fn a_ready_preview_is_served_at_the_url_the_portal_reports() {
    // (case, display name, description, whether the portal includes a product)
    let rows: &[(&str, &str, Option<&str>, bool)] = &[
        (
            "a portal with a description and a product",
            "orders portal",
            Some("the orders documentation"),
            true,
        ),
        ("a portal with neither", "bare portal", None, false),
        (
            "content carrying markup characters",
            "a & b <c>",
            Some("<script>alert(1)</script>"),
            false,
        ),
    ];

    for (case, display_name, description, includes_a_product) in rows {
        let emulator = Emulator::new();
        let mut request = create_request(display_name, *description);
        let mut included = Vec::new();
        if *includes_a_product {
            let product_id = emulator.product_with_name("included product").await;
            included.push(product_arn(&product_id));
            request["includedProductArns"] = json!(included);
        }
        let (_, portal_id) = portal_from(&emulator, case, &request).await;
        let path = portal_preview_path(&portal_id);

        // While the build is still running the preview has no page to show, and the address
        // it will be served at answers that rather than a page of its own.
        pin_the_preview_build(&emulator, &portal_id, NEVER_DUE_MILLIS);
        let early = emulator.call_raw("GET", &path).await;
        assert_eq!(
            early.status, 202,
            "case {case:?}: a preview still being built must serve no page, got {} with {:?}",
            early.status, early.body
        );

        pin_the_preview_build(&emulator, &portal_id, ALREADY_DUE_MILLIS);
        let read = emulator.get_portal(&portal_id).await;
        assert_eq!(
            read.body["preview"]["previewStatus"],
            json!(PREVIEW_STATUS_READY),
            "case {case:?}: a build whose completion came due must report \
             {PREVIEW_STATUS_READY:?}, got {:?}",
            read.body["preview"]
        );
        let preview_url = read.body["preview"]["previewUrl"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            preview_url.ends_with(&path) && preview_url.starts_with("https://"),
            "case {case:?}: previewUrl must address this emulator's own preview path \
             {path:?}, got {preview_url:?}"
        );

        // The page a fetch of that address renders is the portal's stored content.
        let page = emulator.call_raw("GET", &path).await;
        assert_eq!(
            page.status, 200,
            "case {case:?}: a ready preview must serve its page, got {} with {:?}",
            page.status, page.body
        );
        assert_eq!(
            page.content_type, HTML_MEDIA_TYPE,
            "case {case:?}: the preview page must be announced as a web page, got {:?}",
            page.content_type
        );
        let escaped_name = html_escape::encode_safe(display_name).into_owned();
        assert!(
            page.body.contains(&escaped_name),
            "case {case:?}: the preview page must render the portal's display name \
             {escaped_name:?}, got {:?}",
            page.body
        );
        if let Some(description) = description {
            let escaped = html_escape::encode_safe(description).into_owned();
            assert!(
                page.body.contains(&escaped),
                "case {case:?}: the preview page must render the portal's description \
                 {escaped:?}, got {:?}",
                page.body
            );
        }
        for arn in &included {
            let escaped = html_escape::encode_safe(arn).into_owned();
            assert!(
                page.body.contains(&escaped),
                "case {case:?}: the preview page must render the products the portal \
                 includes, got {:?}",
                page.body
            );
        }
        // Nothing a caller supplied may open an element of the page it is written into.
        assert!(
            !page.body.contains("<script>"),
            "case {case:?}: a stored value must be escaped into the page, got {:?}",
            page.body
        );

        // A NEW build is what `CreatePortalPreview` starts, so the portal carries a running
        // build again and the ready page is withheld until that one falls due.
        let started = emulator.create_portal_preview(&portal_id).await;
        assert_eq!(
            started.status, 202,
            "case {case:?}: CreatePortalPreview must answer 202, got {} with {:?}",
            started.status, started.body
        );
        let (status, due) = stored_preview_build(&emulator, &portal_id);
        assert_eq!(
            status.as_deref(),
            Some(PREVIEW_STATUS_IN_PROGRESS),
            "case {case:?}: a restarted build must be running again, got {status:?}"
        );
        assert!(
            due > ALREADY_DUE_MILLIS,
            "case {case:?}: a restarted build must fall ready at an instant of its own, got \
             {due}"
        );

        // And an address naming a portal this emulator holds none of serves no page at all,
        // whether it was never created or has since been deleted.
        let unknown = emulator
            .call_raw("GET", &portal_preview_path("zzzzzzzzzz"))
            .await;
        assert_eq!(
            unknown.status, 404,
            "case {case:?}: a preview address naming no portal must answer 404, got {}",
            unknown.status
        );
        assert_eq!(
            emulator.delete_portal(&portal_id).await.status,
            204,
            "case {case:?}: DeletePortal must remove the portal"
        );
        let deleted = emulator.call_raw("GET", &path).await;
        assert_eq!(
            deleted.status, 404,
            "case {case:?}: the preview of a deleted portal must answer 404, got {}",
            deleted.status
        );
    }
}

/// One row of the update table: the request, and what the stored portal must report
/// afterwards, by JSON pointer into a `GetPortal` body.
struct UpdateCase {
    case: &'static str,
    /// Built from the id of the product the row's emulator holds besides the seeded one.
    request: fn(&str) -> Value,
    expected: fn(&str) -> Vec<(&'static str, Value)>,
}

/// RULE 4: `UpdatePortal` persists every member the request supplied and leaves every
/// member it did not, so the read-back answers what the update wrote.
///
/// The rows span the members the operation accepts: the content (renamed, and with its
/// description dropped), a logo brought and a logo removed, the included products replaced
/// and emptied, the monitor, the authorization and a custom domain.
#[tokio::test]
async fn an_update_persists_the_members_it_supplies_and_leaves_the_rest() {
    let rows = [
        UpdateCase {
            case: "the content is renamed",
            request: |_| {
                json!({"portalContent": portal_content("renamed portal", Some("renamed description"))})
            },
            expected: |_| {
                vec![
                    ("/portalContent/displayName", json!("renamed portal")),
                    ("/portalContent/description", json!("renamed description")),
                ]
            },
        },
        UpdateCase {
            case: "the content drops its description",
            request: |_| json!({"portalContent": portal_content("still named", None)}),
            expected: |_| {
                vec![
                    ("/portalContent/displayName", json!("still named")),
                    ("/portalContent/description", Value::Null),
                ]
            },
        },
        UpdateCase {
            case: "a logo is brought",
            request: |_| json!({"logoUri": "s3://portal-assets/new-logo.png"}),
            expected: |_| {
                vec![
                    // The content the create stored stands, and the portal still reports an
                    // upload instant for the logo it now carries.
                    ("/portalContent/displayName", json!("seeded portal")),
                ]
            },
        },
        UpdateCase {
            case: "the logo is removed",
            request: |_| json!({"logoUri": ""}),
            expected: |_| vec![("/portalContent/theme/logoUploadedAt", Value::Null)],
        },
        UpdateCase {
            case: "the included products are replaced",
            request: |product_id| json!({"includedProductArns": [product_arn(product_id)]}),
            expected: |product_id| {
                vec![("/includedProductArns", json!([product_arn(product_id)]))]
            },
        },
        UpdateCase {
            case: "the included products are emptied",
            request: |_| json!({"includedProductArns": []}),
            expected: |_| vec![("/includedProductArns", json!([]))],
        },
        UpdateCase {
            case: "the monitor is named",
            request: |_| json!({"rumAppMonitorName": "portal-monitor"}),
            expected: |_| vec![("/rumAppMonitorName", json!("portal-monitor"))],
        },
        UpdateCase {
            case: "fine-grained access control is turned on",
            request: |_| {
                json!({"authorization": {
                    "authorizationConfig": {"none": {}},
                    "fineGrainedAccessControl": "ENABLED",
                }})
            },
            expected: |_| vec![("/authorization/fineGrainedAccessControl", json!("ENABLED"))],
        },
        UpdateCase {
            case: "a custom domain is brought",
            request: |_| {
                json!({"endpointConfiguration": {"acmManaged": {
                    "domainName": "portal.example.test",
                    "certificateArn": format!(
                        "arn:aws:acm:{REGION}:{ACCOUNT_ID}:certificate/0c1b2a3d-4e5f-6071-8293-a4b5c6d7e8f9"
                    ),
                }}})
            },
            expected: |_| {
                vec![(
                    "/endpointConfiguration/domainName",
                    json!("portal.example.test"),
                )]
            },
        },
    ];

    for row in rows {
        let emulator = Emulator::new();
        let seeded = emulator.product_with_name("seeded product").await;
        let replacement = emulator.product_with_name("replacement product").await;
        let mut request = create_request("seeded portal", Some("seeded description"));
        request["includedProductArns"] = json!([product_arn(&seeded)]);
        request["logoUri"] = json!("s3://portal-assets/logo.png");
        let (created, portal_id) = portal_from(&emulator, row.case, &request).await;
        // One build, pinned, so the two answers compared below report the same preview
        // whatever the host's speed between them.
        pin_the_preview_build(&emulator, &portal_id, NEVER_DUE_MILLIS);

        let updated = emulator
            .update_portal(&portal_id, &(row.request)(&replacement))
            .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: UpdatePortal must answer 200, got {} with {:?}",
            row.case, updated.status, updated.body
        );

        // What the update answered and what the portal now reports are one record.
        let read = emulator.get_portal(&portal_id).await;
        for (pointer, expected) in (row.expected)(&replacement) {
            let actual = read.body.pointer(pointer).cloned().unwrap_or(Value::Null);
            assert_eq!(
                actual, expected,
                "case {:?}: GetPortal must report {expected:?} at {pointer} after the \
                 update, got {actual:?}",
                row.case
            );
            let answered = updated.body.pointer(pointer).cloned().unwrap_or(Value::Null);
            assert_eq!(
                answered, expected,
                "case {:?}: UpdatePortal must answer {expected:?} at {pointer}, got \
                 {answered:?}",
                row.case
            );
        }

        // Every member the update did not name is left exactly as the create stored it.
        let supplied = (row.request)(&replacement);
        if supplied.get("portalContent").is_none() {
            assert_eq!(
                read.body["portalContent"]["displayName"],
                created.body["portalContent"]["displayName"],
                "case {:?}: an update that names no content must leave the display name, \
                 got {:?}",
                row.case,
                read.body["portalContent"]["displayName"]
            );
            assert_eq!(
                read.body["portalContent"]["description"],
                created.body["portalContent"]["description"],
                "case {:?}: an update that names no content must leave the description, \
                 got {:?}",
                row.case,
                read.body["portalContent"]["description"]
            );
        }
        if supplied.get("includedProductArns").is_none() {
            assert_eq!(
                read.body["includedProductArns"], created.body["includedProductArns"],
                "case {:?}: an update that names no products must leave the list, got {:?}",
                row.case, read.body["includedProductArns"]
            );
        }
        if supplied.get("authorization").is_none() {
            assert_eq!(
                read.body["authorization"], created.body["authorization"],
                "case {:?}: an update that names no authorization must leave it, got {:?}",
                row.case, read.body["authorization"]
            );
        }
        if supplied.get("logoUri").is_none() {
            assert_eq!(
                read.body["portalContent"]["theme"]["logoUploadedAt"],
                created.body["portalContent"]["theme"]["logoUploadedAt"],
                "case {:?}: an update that names no logo must leave the upload instant, got \
                 {:?}",
                row.case,
                read.body["portalContent"]["theme"]["logoUploadedAt"]
            );
        }

        // The identity of the portal and the domain the create assigned never move, the
        // publish state and the preview are the ones every reader reports, and `updatedAt`
        // is the instant of the write.
        for member in ["portalId", "portalArn", "publishStatus"] {
            assert_eq!(
                read.body[member], created.body[member],
                "case {:?}: an update must not move the portal's {member}, got {:?}",
                row.case, read.body[member]
            );
        }
        assert_eq!(
            read.body["preview"], updated.body["preview"],
            "case {:?}: the update and the read must report one preview, got {:?} against \
             {:?}",
            row.case, updated.body["preview"], read.body["preview"]
        );
        assert_eq!(
            read.body["endpointConfiguration"]["portalDefaultDomainName"],
            created.body["endpointConfiguration"]["portalDefaultDomainName"],
            "case {:?}: the domain the create assigned must stand, got {:?}",
            row.case,
            read.body["endpointConfiguration"]["portalDefaultDomainName"]
        );
        assert!(
            read.updated_at() >= created.updated_at(),
            "case {:?}: updatedAt must be the instant of the update, got {} after {}",
            row.case,
            read.updated_at(),
            created.updated_at()
        );
    }
}

/// RULE 4, refused: an update naming an `includedProductArns` entry of this account that it
/// holds no product under is refused and writes nothing, and an update of a portal this
/// emulator does not hold is the modelled not-found refusal.
///
/// The rows span what fails to resolve: an id nothing minted, one unresolved entry among
/// held ones, and the portal itself.
#[tokio::test]
async fn an_update_naming_a_resource_the_account_does_not_hold_is_refused() {
    let emulator = Emulator::new();
    let held = emulator.product_with_name("held product").await;
    let mut request = create_request("refusal portal", Some("unchanged description"));
    request["includedProductArns"] = json!([product_arn(&held)]);
    let (created, portal_id) = portal_from(&emulator, "the refusal fixture", &request).await;

    for (case, arns) in [
        ("an id nothing minted", vec![product_arn("zzzzzzzzzz")]),
        (
            "one unresolved entry among held ones",
            vec![product_arn(&held), product_arn("zzzzzzzzzz")],
        ),
    ] {
        let refused = emulator
            .update_portal(&portal_id, &json!({"includedProductArns": arns}))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: an update naming a product the account does not hold must be \
             refused, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "BadRequestException",
            "case {case:?}: the refusal must be the modelled BadRequestException, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.message(),
            "Product not found",
            "case {case:?}: the refusal must name the resource it could not resolve, got \
             {:?}",
            refused.message()
        );
        // Nothing was written: the portal still reports what the create stored.
        let read = emulator.get_portal(&portal_id).await;
        assert_eq!(
            read.body["includedProductArns"], created.body["includedProductArns"],
            "case {case:?}: a refused update must write nothing, got {:?}",
            read.body["includedProductArns"]
        );
    }

    let missing = emulator
        .update_portal("zzzzzzzzzz", &json!({"rumAppMonitorName": "monitor"}))
        .await;
    assert_eq!(
        missing.status, 404,
        "case \"the portal itself\": an update of a portal the service does not hold must \
         answer 404, got {} with {:?}",
        missing.status, missing.body
    );
    assert_eq!(
        missing.message(),
        "Portal not found",
        "case \"the portal itself\": the refusal must name the portal, got {:?}",
        missing.message()
    );
}
