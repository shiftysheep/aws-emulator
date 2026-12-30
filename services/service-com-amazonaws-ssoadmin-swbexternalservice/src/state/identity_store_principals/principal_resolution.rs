// SPDX-License-Identifier: CC0-1.0

//! The PRINCIPAL an IAM Identity Center assignment names, resolved against the identity
//! store of the instance it is made under — driven end to end over the `awsJson1_1` wire,
//! across BOTH services, assembled by the production `MultiServiceRouter` the way
//! `core/router/src/lib.rs` assembles them.
//!
//! The rule under test: **an operation of this service whose subject is the PRINCIPAL —
//! granting one access to an application, or enumerating what one principal holds — resolves
//! that principal in the identity store connected to the instance, and is refused
//! `ResourceNotFoundException` when that store answers it holds no such user or group; an
//! operation whose subject is an assignment already stored resolves nothing, so a stored
//! grant keeps being listed and described until `DeleteApplicationAssignment` removes it.**
//!
//! The authority for a user or a group is the identity store's own API, which creates and
//! deletes every one of them, so only an assembly holding BOTH services can assert that this
//! service FOLLOWS it; the store is mounted here through this crate's dev-dependency on that
//! crate rather than in `core/router/tests/all/`, whose one test target links every service
//! crate and has to stay inside the link budget the x86-64 release can link.
//!
//! The rows differ along what the rule generalises over: both values of `PrincipalType`
//! (`USER | GROUP`, the model's whole enum), a principal the store HELD and then deleted
//! beside one it never held at all, and both surfaces that enumerate a principal (the
//! application assignments and the account assignments).

use std::sync::Arc;

use ::serde_json::{json, Value};
use ::smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix of the identity store's `awsJson1_1` wire (that crate's
/// OPERATIONS.md, "Wire protocol").
const IDENTITY_STORE_TARGET_PREFIX: &str = "AWSIdentityStore";

/// The `X-Amz-Target` prefix of this service's own wire.
const IDENTITY_CENTER_TARGET_PREFIX: &str = "SWBExternalService";

/// The signing names the two services authenticate under, which is what routes each request
/// to the service that serves it.
const IDENTITY_STORE: &str = "identitystore";
const IDENTITY_CENTER: &str = "sso";

/// The AWS-owned provider a customer managed application is created under, an entry of the
/// catalog this service publishes (reachable over the wire through
/// `ListApplicationProviders`).
const CUSTOM_PROVIDER_ARN: &str = "arn:aws:sso::aws:applicationProvider/custom";

/// The error shape every refusal below names.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// A `PrincipalId` the identity store never minted: a GUID inside the modelled
/// `PrincipalId` pattern
/// (`^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$`,
/// from `smithy_query(query="operation",operation="CreateApplicationAssignment")`), so the
/// only thing wrong with it is that no such principal exists.
const NEVER_MINTED_PRINCIPAL_ID: &str = "4f2c1b0a-9e8d-4c7b-8a69-5f4e3d2c1b0a";

/// The access key id these calls are signed with. Signatures are not what this suite is
/// about, but the credential scope is what routes a request to its service.
const AKID: &str = "AKIDASSIGNMENTPRINCIPAL";

/// The status this service answers every 4xx modelled error at
/// ([`crate::scaffolded::modeled_error_status`]).
const REFUSED_STATUS: u16 = 400;

/// Both services on ONE engine, as `core/router/src/lib.rs` mounts them: the identity store
/// this service asks over its in-process callback is this very identity store.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These rows exercise handler behaviour, not request signing.
    router.set_request_authentication(false);
    router.register_service(
        ::service_com_amazonaws_identitystore_awsidentitystore::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// One answer, reduced to what the rows assert on.
#[derive(Debug)]
struct Answer {
    status: u16,
    error_code: String,
    body: Value,
}

impl Answer {
    /// The detail text the refusal carries, in either spelling a JSON error envelope uses
    /// for it, or the empty string when it carries none.
    fn message(&self) -> String {
        for member in ["Message", "message"] {
            if let Some(text) = self.body.get(member).and_then(Value::as_str) {
                return text.to_string();
            }
        }
        String::new()
    }

    /// The list the answer carries at `member`, or an empty one.
    fn list(&self, member: &str) -> Vec<Value> {
        self.body
            .get(member)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }
}

/// One `awsJson1_1` call on the service `signing_name` routes to.
async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
) -> Answer {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("host", format!("{signing_name}.us-east-1.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AKID}/20260101/us-east-1\
                 /{signing_name}/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(::bytes::Bytes::from(
            ::serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let payload = response.into_body();
    let body: Value = if payload.is_empty() {
        json!({})
    } else {
        ::serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    let error_code = if header_code.is_empty() {
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    } else {
        header_code
    };
    Answer {
        status,
        error_code,
        body,
    }
}

/// One identity-store call.
async fn identity_store(router: &MultiServiceRouter, operation: &str, body: Value) -> Answer {
    call(
        router,
        IDENTITY_STORE,
        IDENTITY_STORE_TARGET_PREFIX,
        operation,
        body,
    )
    .await
}

/// One call on this service that must be SERVED, as its answer.
async fn served(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Answer {
    let answer = call(
        router,
        IDENTITY_CENTER,
        IDENTITY_CENTER_TARGET_PREFIX,
        operation,
        body,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected {operation} to answer 200, got {} {} with {}",
        answer.status, answer.error_code, answer.body
    );
    answer
}

/// One call on this service that must be REFUSED with `ResourceNotFoundException`.
///
/// The STATUS is this service's own for every 4xx modelled error — it serves them all at
/// HTTP 400, decided once in [`crate::scaffolded::modeled_error_status`] from its recorded
/// responses — so the pair asserted here is that status and the modelled code.
async fn refused(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Answer {
    let answer = call(
        router,
        IDENTITY_CENTER,
        IDENTITY_CENTER_TARGET_PREFIX,
        operation,
        body,
    )
    .await;
    assert_eq!(
        answer.status, REFUSED_STATUS,
        "case {case:?}: expected {operation} to be refused, got {} {} with {}",
        answer.status, answer.error_code, answer.body
    );
    assert!(
        answer.error_code.ends_with(RESOURCE_NOT_FOUND),
        "case {case:?}: expected {operation} to answer {RESOURCE_NOT_FOUND}, got {:?} with {}",
        answer.error_code,
        answer.body
    );
    answer
}

/// The instance this account holds and the identity store connected to it, read the way a
/// client reads them: this service's own listing of its instances.
async fn instance_and_store(router: &MultiServiceRouter) -> (String, String) {
    let answer = served(router, "ListInstances", json!({}), "the account's instance").await;
    let instances = answer.list("Instances");
    let instance = instances
        .first()
        .unwrap_or_else(|| panic!("expected the account's instance, got {}", answer.body));
    let instance_arn = instance["InstanceArn"]
        .as_str()
        .unwrap_or_else(|| panic!("expected an InstanceArn, got {instance}"))
        .to_string();
    let identity_store_id = instance["IdentityStoreId"]
        .as_str()
        .unwrap_or_else(|| panic!("expected an IdentityStoreId, got {instance}"))
        .to_string();
    (instance_arn, identity_store_id)
}

/// One application of that instance, under the ARN its create minted.
async fn minted_application(router: &MultiServiceRouter, instance_arn: &str, name: &str) -> String {
    let answer = served(
        router,
        "CreateApplication",
        json!({
            "InstanceArn": instance_arn,
            "ApplicationProviderArn": CUSTOM_PROVIDER_ARN,
            "Name": name,
        }),
        name,
    )
    .await;
    answer.body["ApplicationArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "CreateApplication minted no ApplicationArn: {}",
                answer.body
            )
        })
        .to_string()
}

/// One kind of principal, as the identity store creates, reads and deletes it.
struct PrincipalKind {
    /// The `PrincipalType` an assignment names it by.
    principal_type: &'static str,
    /// The identity store's create for this kind.
    create: &'static str,
    /// The member that create answers the minted identifier in.
    id_member: &'static str,
    /// That store's reader and deleter for this kind.
    describe: &'static str,
    delete: &'static str,
    /// The word a refusal names this kind by, and the member it names the identifier by.
    noun: &'static str,
    identifier: &'static str,
}

/// Both values the model's `PrincipalType` enum carries
/// ([`crate::ops::types::PRINCIPAL_TYPE_VALUES`]), each with the identity-store operations
/// that own that kind of record.
const PRINCIPAL_KINDS: &[PrincipalKind] = &[
    PrincipalKind {
        principal_type: "USER",
        create: "CreateUser",
        id_member: "UserId",
        describe: "DescribeUser",
        delete: "DeleteUser",
        noun: "user",
        identifier: "userId",
    },
    PrincipalKind {
        principal_type: "GROUP",
        create: "CreateGroup",
        id_member: "GroupId",
        describe: "DescribeGroup",
        delete: "DeleteGroup",
        noun: "group",
        identifier: "groupId",
    },
];

impl PrincipalKind {
    /// Mint one principal of this kind in `identity_store_id`, and answer the id that store
    /// minted for it.
    async fn mint(&self, router: &MultiServiceRouter, identity_store_id: &str) -> String {
        let body = if self.principal_type == "USER" {
            json!({
                "IdentityStoreId": identity_store_id,
                "UserName": "assignment-principal",
            })
        } else {
            json!({
                "IdentityStoreId": identity_store_id,
                "DisplayName": "assignment-principals",
            })
        };
        let answer = identity_store(router, self.create, body).await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected {} to answer 200, got {} {} with {}",
            self.principal_type, self.create, answer.status, answer.error_code, answer.body
        );
        answer.body[self.id_member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "{} minted no {}: {}",
                    self.create, self.id_member, answer.body
                )
            })
            .to_string()
    }

    /// Delete that principal and confirm the store ANSWERS that it holds no such record, so
    /// every refusal below rests on the store's own answer rather than on a delete this
    /// suite assumed took effect.
    async fn delete_and_confirm_gone(
        &self,
        router: &MultiServiceRouter,
        identity_store_id: &str,
        principal_id: &str,
    ) {
        let deleted = identity_store(
            router,
            self.delete,
            json!({ "IdentityStoreId": identity_store_id, self.id_member: principal_id }),
        )
        .await;
        assert_eq!(
            deleted.status, 200,
            "case {:?}: expected {} to answer 200, got {} {} with {}",
            self.principal_type, self.delete, deleted.status, deleted.error_code, deleted.body
        );
        let described = identity_store(
            router,
            self.describe,
            json!({ "IdentityStoreId": identity_store_id, self.id_member: principal_id }),
        )
        .await;
        assert!(
            described.error_code.ends_with(RESOURCE_NOT_FOUND),
            "case {:?}: expected {} to answer {RESOURCE_NOT_FOUND} for the deleted principal, \
             got {} {} with {}",
            self.principal_type,
            self.describe,
            described.status,
            described.error_code,
            described.body
        );
    }

    /// The sentence a reader of this kind of principal is refused with.
    fn not_found_sentence(&self, principal_id: &str, identity_store_id: &str) -> String {
        format!(
            "Unable to find the {} with {} {principal_id} in identity store {identity_store_id}.",
            self.noun, self.identifier
        )
    }
}

/// Whether the application `application_arn` lists an assignment for this principal.
async fn application_lists_assignment(
    router: &MultiServiceRouter,
    application_arn: &str,
    principal_type: &str,
    principal_id: &str,
    case: &str,
) -> bool {
    let answer = served(
        router,
        "ListApplicationAssignments",
        json!({ "ApplicationArn": application_arn }),
        case,
    )
    .await;
    answer.list("ApplicationAssignments").iter().any(|row| {
        row["PrincipalId"].as_str() == Some(principal_id)
            && row["PrincipalType"].as_str() == Some(principal_type)
    })
}

/// A grant is stored only for a principal the identity store holds, and the reader that
/// enumerates one principal's application assignments refuses one it does not — while the
/// assignment already stored keeps being listed and described until it is deleted.
#[tokio::test]
async fn application_assignments_resolve_their_principal_in_the_instances_identity_store() {
    let router = build_router();
    let (instance_arn, identity_store_id) = instance_and_store(&router).await;
    let granted_application =
        minted_application(&router, &instance_arn, "AssignedApplication").await;
    let later_application = minted_application(&router, &instance_arn, "LaterApplication").await;

    for kind in PRINCIPAL_KINDS {
        let case = kind.principal_type;
        let principal_id = kind.mint(&router, &identity_store_id).await;

        // A principal that store HOLDS is granted access, and the reader reports the grant.
        served(
            &router,
            "CreateApplicationAssignment",
            json!({
                "ApplicationArn": granted_application,
                "PrincipalId": principal_id,
                "PrincipalType": kind.principal_type,
            }),
            case,
        )
        .await;
        let listed = served(
            &router,
            "ListApplicationAssignmentsForPrincipal",
            json!({
                "InstanceArn": instance_arn,
                "PrincipalId": principal_id,
                "PrincipalType": kind.principal_type,
            }),
            case,
        )
        .await;
        let reported: Vec<String> = listed
            .list("ApplicationAssignments")
            .iter()
            .filter_map(|row| row["ApplicationArn"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            reported,
            vec![granted_application.clone()],
            "case {case:?}: expected the one application the principal was granted, got {}",
            listed.body
        );

        // The store is then the only thing that changes: the principal is deleted there.
        kind.delete_and_confirm_gone(&router, &identity_store_id, &principal_id)
            .await;

        // The grant of a principal that store no longer holds is refused, and nothing is
        // stored for it.
        let refused_grant = refused(
            &router,
            "CreateApplicationAssignment",
            json!({
                "ApplicationArn": later_application,
                "PrincipalId": principal_id,
                "PrincipalType": kind.principal_type,
            }),
            case,
        )
        .await;
        assert!(
            refused_grant.message().is_empty(),
            "case {case:?}: expected the grant's refusal to carry no detail text, got {:?}",
            refused_grant.message()
        );
        assert!(
            !application_lists_assignment(
                &router,
                &later_application,
                kind.principal_type,
                &principal_id,
                case,
            )
            .await,
            "case {case:?}: a refused grant must store no assignment"
        );

        // The reader of that one principal refuses too, naming the principal and the store
        // it was looked for in.
        let refused_listing = refused(
            &router,
            "ListApplicationAssignmentsForPrincipal",
            json!({
                "InstanceArn": instance_arn,
                "PrincipalId": principal_id,
                "PrincipalType": kind.principal_type,
            }),
            case,
        )
        .await;
        assert_eq!(
            refused_listing.message(),
            kind.not_found_sentence(&principal_id, &identity_store_id),
            "case {case:?}: expected the refusal to name the principal and its store, got {}",
            refused_listing.body
        );

        // The assignment already stored is UNTOUCHED: it is still listed and still
        // described, and only its delete removes it.
        assert!(
            application_lists_assignment(
                &router,
                &granted_application,
                kind.principal_type,
                &principal_id,
                case,
            )
            .await,
            "case {case:?}: the stored assignment must outlive the principal it was written \
             for"
        );
        served(
            &router,
            "DescribeApplicationAssignment",
            json!({
                "ApplicationArn": granted_application,
                "PrincipalId": principal_id,
                "PrincipalType": kind.principal_type,
            }),
            case,
        )
        .await;
        served(
            &router,
            "DeleteApplicationAssignment",
            json!({
                "ApplicationArn": granted_application,
                "PrincipalId": principal_id,
                "PrincipalType": kind.principal_type,
            }),
            case,
        )
        .await;
        assert!(
            !application_lists_assignment(
                &router,
                &granted_application,
                kind.principal_type,
                &principal_id,
                case,
            )
            .await,
            "case {case:?}: the delete must remove the stored assignment"
        );

        // A principal that store NEVER held is refused exactly the same way, so the refusal
        // rests on what the store answers rather than on this suite's own delete.
        let never_granted = refused(
            &router,
            "CreateApplicationAssignment",
            json!({
                "ApplicationArn": granted_application,
                "PrincipalId": NEVER_MINTED_PRINCIPAL_ID,
                "PrincipalType": kind.principal_type,
            }),
            case,
        )
        .await;
        assert!(
            never_granted.message().is_empty(),
            "case {case:?}: expected the grant's refusal to carry no detail text, got {:?}",
            never_granted.message()
        );
        let never_listed = refused(
            &router,
            "ListApplicationAssignmentsForPrincipal",
            json!({
                "InstanceArn": instance_arn,
                "PrincipalId": NEVER_MINTED_PRINCIPAL_ID,
                "PrincipalType": kind.principal_type,
            }),
            case,
        )
        .await;
        assert_eq!(
            never_listed.message(),
            kind.not_found_sentence(NEVER_MINTED_PRINCIPAL_ID, &identity_store_id),
            "case {case:?}: expected the refusal to name the principal and its store, got {}",
            never_listed.body
        );
    }
}

/// The same resolution on the account-assignment surface: the reader that enumerates one
/// principal's account assignments serves a principal the identity store holds and refuses
/// one it answers it holds none of.
#[tokio::test]
async fn account_assignment_enumeration_resolves_its_principal() {
    let router = build_router();
    let (instance_arn, identity_store_id) = instance_and_store(&router).await;
    // The account's ambient instance is an ACCOUNT instance, on which the whole
    // permission-set / account-assignment surface is withdrawn until this update opens it.
    served(
        &router,
        "UpdateInstance",
        json!({ "InstanceArn": instance_arn, "PermissionSetsEnabled": true }),
        "the account-assignment surface",
    )
    .await;

    for kind in PRINCIPAL_KINDS {
        let case = kind.principal_type;
        let principal_id = kind.mint(&router, &identity_store_id).await;

        let listed = served(
            &router,
            "ListAccountAssignmentsForPrincipal",
            json!({
                "InstanceArn": instance_arn,
                "PrincipalId": principal_id,
                "PrincipalType": kind.principal_type,
            }),
            case,
        )
        .await;
        assert!(
            listed.list("AccountAssignments").is_empty(),
            "case {case:?}: expected a held principal with no account assignment to read as an \
             empty list, got {}",
            listed.body
        );

        kind.delete_and_confirm_gone(&router, &identity_store_id, &principal_id)
            .await;

        let refused_listing = refused(
            &router,
            "ListAccountAssignmentsForPrincipal",
            json!({
                "InstanceArn": instance_arn,
                "PrincipalId": principal_id,
                "PrincipalType": kind.principal_type,
            }),
            case,
        )
        .await;
        assert_eq!(
            refused_listing.message(),
            kind.not_found_sentence(&principal_id, &identity_store_id),
            "case {case:?}: expected the refusal to name the principal and its store, got {}",
            refused_listing.body
        );
    }
}
