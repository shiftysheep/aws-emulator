// SPDX-License-Identifier: CC0-1.0

//! The AFFECTED RESOURCES of the record of a REFUSED call: which resources an event names in
//! its `Resources`, for a call stopped at the permission check and for one the operation
//! itself refused.
//!
//! RULE: the record of a call the serving API stopped BEFORE it was dispatched names NO
//! resource at all — the event's `Resources` is empty — because such a call reached no
//! operation and so referenced, read and changed nothing; it is the same condition that
//! leaves the record's `requestParameters` and `responseElements` null, and a record that
//! named a resource while reporting no parameters would claim an identifier only those
//! parameters could carry. Every call that WAS dispatched names each resource its request
//! identified, whatever the operation then answered: a success, and a refusal the operation
//! reached of its own (an entity that is not there, a name the account already holds, a
//! document this API will not take) alike.
//!
//! The rows span what the rule generalises over rather than the one call that motivated it:
//! which operation was refused (a create, a read, a membership write, an attachment, a
//! listing), which kind of resource its request identified (user, role, group, virtual MFA
//! device, managed policy), the form the request identified it in (friendly name, ARN), how
//! many resources one request identifies (none, one, two) and — on the other side of the
//! rule — four dispatched calls, two of them refused by the operation itself.
//!
//! Every call goes over the wire as a real awsQuery form POST through the shared harness, and
//! the records are read back out of the SHARED management-event log in the engine the service
//! was built from: the one store CloudTrail's `LookupEvents` reports, whose `resources` are
//! exactly the `Resources` it answers an event with.

use std::sync::Arc;

use service_common::management_events::ManagementEventLog;
use smithy_server_runtime::MultiServiceRouter;

use crate::identity_policy_enforcement::{principal, statement};
use crate::role_lifecycle::borrowed;
use crate::user_lifecycle::{call, call_signed_by, router_with_engine};

/// The user the rows that address one existing user are refused or served on, created with
/// the account's own credentials: no row's decision is about this user's permissions.
const TARGET: &str = "audited-resource-subject";

/// The group the membership rows address.
const TARGET_GROUP: &str = "audited-resource-group";

/// A user name the account holds no user for, for the dispatched read the operation itself
/// refuses.
const ABSENT: &str = "audited-resource-nobody";

/// A managed policy name the account holds no policy for: the refused attachment addresses it
/// by ARN, so a record built from the request would name a policy that was never created.
const ABSENT_POLICY: &str = "audited-resource-absent-policy";

/// A trust policy that is no policy document at all, for the dispatched create the operation
/// refuses for the document it carried.
const MALFORMED_TRUST_POLICY: &str = "not a policy";

/// One row: how the calling user is set up, the call it makes, what the caller must see, and
/// the resources the record of that call must name.
struct Case {
    case: &'static str,
    /// `(PolicyName, PolicyDocument)` pairs put on the calling user, in this order.
    policies: Vec<(String, String)>,
    /// The awsQuery `Action` and its form parameters.
    action: &'static str,
    params: Vec<(String, String)>,
    /// The HTTP status the caller must see.
    status: u16,
    /// The error code the caller must be answered with, and `None` for a served call.
    error_code: Option<&'static str>,
    /// Whether the call reached the operation at all. A call that did NOT is the one whose
    /// record names no resource.
    dispatched: bool,
    /// The `(ResourceType, ResourceName)` pairs the record must name, in order.
    named: Vec<(&'static str, &'static str)>,
}

/// The rows. Each runs against its own fresh calling user, so the documents a row puts are
/// the only ones in force when it calls.
fn cases(absent_policy_arn: &str) -> Vec<Case> {
    vec![
        // The class the finding was filed on: a create refused for want of permission, whose
        // record named the user the request asked for — a user that was never created.
        Case {
            case: "a create stopped at authorization",
            policies: Vec::new(),
            action: "CreateUser",
            params: vec![(
                "UserName".to_string(),
                "audited-resource-refused-user".to_string(),
            )],
            status: 403,
            error_code: Some("AccessDenied"),
            dispatched: false,
            named: Vec::new(),
        },
        // The OTHER refusal at the permission check: a statement that explicitly denies the
        // request, over a grant for everything. The record names nothing either.
        Case {
            case: "a create an explicit deny refused",
            policies: vec![
                (
                    "allow-everything".to_string(),
                    statement("Allow", "iam:*", "*"),
                ),
                (
                    "deny-createuser".to_string(),
                    statement("Deny", "iam:CreateUser", "*"),
                ),
            ],
            action: "CreateUser",
            params: vec![(
                "UserName".to_string(),
                "audited-resource-denied-user".to_string(),
            )],
            status: 403,
            error_code: Some("AccessDenied"),
            dispatched: false,
            named: Vec::new(),
        },
        // A READ of a resource that DOES exist, stopped at the same check: the resource is
        // there, and the refused call still did not touch it.
        Case {
            case: "a read of an existing user stopped at authorization",
            policies: Vec::new(),
            action: "GetUser",
            params: vec![("UserName".to_string(), TARGET.to_string())],
            status: 403,
            error_code: Some("AccessDenied"),
            dispatched: false,
            named: Vec::new(),
        },
        // A request identifying TWO resources of two kinds: neither is named.
        Case {
            case: "a membership write stopped at authorization",
            policies: Vec::new(),
            action: "AddUserToGroup",
            params: vec![
                ("UserName".to_string(), TARGET.to_string()),
                ("GroupName".to_string(), TARGET_GROUP.to_string()),
            ],
            status: 403,
            error_code: Some("AccessDenied"),
            dispatched: false,
            named: Vec::new(),
        },
        // A request identifying a resource by ARN rather than by name, the other reading a
        // record takes off a request: that reading contributes nothing either.
        Case {
            case: "an attachment by ARN stopped at authorization",
            policies: Vec::new(),
            action: "AttachUserPolicy",
            params: vec![
                ("UserName".to_string(), TARGET.to_string()),
                ("PolicyArn".to_string(), absent_policy_arn.to_string()),
            ],
            status: 403,
            error_code: Some("AccessDenied"),
            dispatched: false,
            named: Vec::new(),
        },
        // Another kind of resource again, on the create that mints it.
        Case {
            case: "an MFA device create stopped at authorization",
            policies: Vec::new(),
            action: "CreateVirtualMFADevice",
            params: vec![(
                "VirtualMFADeviceName".to_string(),
                "audited-resource-device".to_string(),
            )],
            status: 403,
            error_code: Some("AccessDenied"),
            dispatched: false,
            named: Vec::new(),
        },
        // A request that identifies no resource at all is on the same side of the rule, and
        // for the same reason.
        Case {
            case: "a listing stopped at authorization",
            policies: Vec::new(),
            action: "ListUsers",
            params: Vec::new(),
            status: 403,
            error_code: Some("AccessDenied"),
            dispatched: false,
            named: Vec::new(),
        },
        // The other side of the rule: a call that was authorized and dispatched names the
        // resource its request identified.
        Case {
            case: "an authorized read",
            policies: vec![(
                "allow-getuser".to_string(),
                statement("Allow", "iam:GetUser", "*"),
            )],
            action: "GetUser",
            params: vec![("UserName".to_string(), TARGET.to_string())],
            status: 200,
            error_code: None,
            dispatched: true,
            named: vec![("AWS::IAM::User", TARGET)],
        },
        // A dispatched call identifying two resources names both.
        Case {
            case: "an authorized membership write",
            policies: vec![(
                "allow-addusertogroup".to_string(),
                statement("Allow", "iam:AddUserToGroup", "*"),
            )],
            action: "AddUserToGroup",
            params: vec![
                ("UserName".to_string(), TARGET.to_string()),
                ("GroupName".to_string(), TARGET_GROUP.to_string()),
            ],
            status: 200,
            error_code: None,
            dispatched: true,
            named: vec![
                ("AWS::IAM::User", TARGET),
                ("AWS::IAM::Group", TARGET_GROUP),
            ],
        },
        // A call the OPERATION refused, for an entity nothing created: the request reached
        // the service, so the record names what it addressed.
        Case {
            case: "an authorized read of an entity nothing created",
            policies: vec![(
                "allow-getuser".to_string(),
                statement("Allow", "iam:GetUser", "*"),
            )],
            action: "GetUser",
            params: vec![("UserName".to_string(), ABSENT.to_string())],
            status: 404,
            error_code: Some("NoSuchEntity"),
            dispatched: true,
            named: vec![("AWS::IAM::User", ABSENT)],
        },
        // A dispatched WRITE the operation refused for the document it carried: the same
        // side of the rule, on a resource the create never minted.
        Case {
            case: "an authorized create refused for its trust policy",
            policies: vec![(
                "allow-createrole".to_string(),
                statement("Allow", "iam:CreateRole", "*"),
            )],
            action: "CreateRole",
            params: vec![
                (
                    "RoleName".to_string(),
                    "audited-resource-refused-role".to_string(),
                ),
                (
                    "AssumeRolePolicyDocument".to_string(),
                    MALFORMED_TRUST_POLICY.to_string(),
                ),
            ],
            status: 400,
            error_code: Some("MalformedPolicyDocument"),
            dispatched: true,
            named: vec![("AWS::IAM::Role", "audited-resource-refused-role")],
        },
    ]
}

/// The emulator one run drives: the router every call goes through, and the engine holding
/// the shared management-event log those calls are recorded in.
struct Audited {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Audited {
    /// A router carrying only this service over one shared engine.
    fn new() -> Self {
        let (router, engine) = router_with_engine();
        Self { router, engine }
    }

    /// The resources the most recent record in the shared log names, as
    /// `(ResourceType, ResourceName)` pairs in the order the record carries them, with the
    /// `eventName` that record was written under.
    fn last_resources(&self, case: &str) -> (String, Vec<(String, String)>) {
        let log = self.engine.state::<ManagementEventLog>();
        let held = log.lock();
        let latest = held.iter().next_back().unwrap_or_else(|| {
            panic!("case {case:?}: expected the call to be recorded, got an empty log")
        });
        let named = latest
            .call
            .resources
            .iter()
            .map(|resource| {
                (
                    resource.resource_type.clone(),
                    resource.resource_name.clone(),
                )
            })
            .collect();
        (latest.call.event_name.clone(), named)
    }
}

/// The resources the rows address, created with the account's own credentials so that a row
/// refused on one of them is refused on a resource the account really holds.
async fn fixtures(router: &MultiServiceRouter) {
    for (action, params) in [
        ("CreateUser", vec![("UserName", TARGET)]),
        ("CreateGroup", vec![("GroupName", TARGET_GROUP)]),
    ] {
        let (status, body) = call(router, action, &params).await;
        assert_eq!(
            status, 200,
            "setup: {action} must be served, got {status}: {body}"
        );
    }
}

/// RULE: the record of a call stopped at AUTHORIZATION names no resource, and the record of a
/// call that was authorized and DISPATCHED names each resource its request identified —
/// whether the operation then served it or refused it itself.
#[tokio::test]
async fn a_call_stopped_at_authorization_is_recorded_naming_no_resource() {
    let audited = Audited::new();
    fixtures(&audited.router).await;
    let absent_policy_arn = format!(
        "arn:aws:iam::{}:policy/{ABSENT_POLICY}",
        engine::emulator_account_id()
    );

    for (row, case) in cases(&absent_policy_arn).into_iter().enumerate() {
        let user_name = format!("auditedresources{row}");
        let access_key_id = principal(&audited.router, case.case, &user_name, &case.policies).await;
        let params = borrowed(&case.params);
        let (status, body) =
            call_signed_by(&audited.router, Some(&access_key_id), case.action, &params).await;
        assert_eq!(
            status, case.status,
            "case {:?}: expected HTTP {}, got {status}: {body}",
            case.case, case.status
        );
        if let Some(expected) = case.error_code {
            assert!(
                body.contains(expected),
                "case {:?}: expected the refusal {expected}, got {body}",
                case.case
            );
        }

        let (event_name, named) = audited.last_resources(case.case);
        assert_eq!(
            event_name, case.action,
            "case {:?}: the record under test must be this call's, got a {event_name} record",
            case.case
        );
        let expected: Vec<(String, String)> = case
            .named
            .iter()
            .map(|(resource_type, name)| (resource_type.to_string(), name.to_string()))
            .collect();
        assert_eq!(
            named, expected,
            "case {:?} (dispatched: {}): expected the record to name {expected:?}, got {named:?}",
            case.case, case.dispatched
        );
        // The resource a refused request asked for reaches no part of the record: not the
        // identifier member, and not a resource entry built from it.
        if !case.dispatched {
            assert!(
                named.is_empty(),
                "case {:?}: a call that reached no operation referenced no resource, got \
                 {named:?}",
                case.case
            );
        }
    }
}
