// SPDX-License-Identifier: CC0-1.0

//! The PRINCIPAL an assignment request names, resolved in the identity store connected to
//! the IAM Identity Center instance the request is made under.
//!
//! # The rule
//!
//! A `PrincipalId` is "an identifier for an object in IAM Identity Center, such as a user or
//! group" and a `PrincipalType` says which of the two
//! (`smithy_query(query="operation",operation="CreateApplicationAssignment")`). Neither
//! record belongs to this service: a user or a group lives in the identity store of the
//! instance — the store this service reports as `InstanceMetadata$IdentityStoreId` — and
//! only that store's own API creates and deletes one. So an operation whose SUBJECT is the
//! principal (granting it access to an application, or enumerating what one principal has)
//! RESOLVES it there, and is refused when that store answers it holds no such record; an
//! operation whose subject is an assignment already stored resolves nothing, which is why a
//! stored grant outlives the principal it was written for until it is deleted.
//!
//! # What establishes what
//!
//! The question is put to the component that HOLDS the answer, over the emulator's
//! in-process callback (which opens no socket and reaches nothing outside this process),
//! through the readers that store's model binds for the two kinds of principal —
//! `DescribeUser` and `DescribeGroup`. Three outcomes, and only one of them refuses:
//!
//! * that store HOLDS the principal ([`PrincipalRecord::Held`]);
//! * it ANSWERED that it holds no such record ([`PrincipalRecord::Absent`]) — its modelled
//!   `ResourceNotFoundException`, which is the one grounded refusal;
//! * it answered NOTHING ([`PrincipalRecord::Unanswered`]) — the request could not be built
//!   or signed, the answer could not be read, it answered something else about the
//!   principal, or no identity store is mounted in this assembly to ask at all. That is a
//!   fact about this process rather than about the record, so it grounds nothing and the
//!   call is served: refusing on evidence this emulator does not have would deny a grant AWS
//!   permits.
//!
//! The CHANNEL and the wording are each caller's own: every operation that resolves a
//! principal answers its modelled `ResourceNotFoundException`, and the sentence it carries is
//! stated at [`principal_not_found_message`] for the readers that name the principal they
//! could not find.

use ::aws_smithy_runtime_api::client::http::HttpConnector;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::OperationContext;

use crate::state::ComAmazonawsSsoadminSwbexternalserviceState;

/// The rule this module serves, driven end to end across BOTH services over the
/// `awsJson1_1` wire: the identity store is mounted beside this service on one engine, so a
/// principal it creates and deletes is the principal these operations resolve. A test
/// module of this crate rather than a suite of `core/router/tests/all/`, whose one test
/// target links every service crate and has to stay inside the link budget.
#[cfg(test)]
mod principal_resolution;

/// The signing name the identity store's own API authenticates a request under, which is
/// also its endpoint prefix (that model's `aws.api#service`:
/// `smithy_query(query="service_info")` — `sigv4Name`/`endpointPrefix` `identitystore`).
const IDENTITY_STORE: &str = "identitystore";

/// The `X-Amz-Target` prefix that model's `awsJson1_1` wire names its operations under (its
/// service shape, `AWSIdentityStore`).
const TARGET_PREFIX: &str = "AWSIdentityStore";

/// The media type an `awsJson1_1` request and its answer carry.
const AMZ_JSON_1_1: &str = "application/x-amz-json-1.1";

/// The error SHAPE that store answers for a record it holds none of, which is what separates
/// its answer from any other failure the in-process hop may produce — the front door's own
/// refusal for an assembly with no identity store mounted among them.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// What the identity store ANSWERS about one principal, as [`principal_record`] reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrincipalRecord {
    /// That store holds the user or group the request names.
    Held,
    /// That store answered that it holds no such record (its modelled
    /// `ResourceNotFoundException`).
    Absent,
    /// Nothing was answered, so nothing is established about the record.
    Unanswered,
}

/// The reader that store's model binds for a principal of `principal_type`, and the member
/// that reader addresses the principal by: `DescribeUser$UserId` for a `USER` and
/// `DescribeGroup$GroupId` for a `GROUP`
/// (`smithy_query(query="operation",operation="DescribeUser,DescribeGroup",
/// model_path="services/service-com-amazonaws-identitystore-awsidentitystore/smithy-model/com-amazonaws-identitystore-awsidentitystore.json")`).
///
/// `None` for a value that is neither modelled principal type: no reader of that store
/// addresses such a principal, so the question cannot be put at all.
fn principal_reader(principal_type: &str) -> Option<(&'static str, &'static str)> {
    match principal_type {
        "USER" => Some(("DescribeUser", "UserId")),
        "GROUP" => Some(("DescribeGroup", "GroupId")),
        _ => None,
    }
}

/// The sentence a reader that could not resolve the principal is refused with: the kind of
/// record, the identifier the request named it by, and the identity store it was looked for
/// in.
///
/// The fixed text is AWS's for this class and the variable parts come from the request and
/// from the instance this emulator holds — the principal id as the caller spelled it and the
/// store of the instance the call was made under.
#[must_use]
pub fn principal_not_found_message(
    principal_type: &str,
    principal_id: &str,
    identity_store_id: &str,
) -> String {
    // The identity store names a user by its `userId` and a group by its `groupId`, which is
    // the member each of its readers addresses the record by.
    let (kind, identifier) = match principal_type {
        "USER" => ("user", "userId"),
        _ => ("group", "groupId"),
    };
    format!(
        "Unable to find the {kind} with {identifier} {principal_id} in identity store \
         {identity_store_id}."
    )
}

/// The identity store connected to the instance `instance_arn` names, or `None` when this
/// account holds no such instance.
///
/// Read under this store's lock and carried OUT of it: the principal question below is put
/// to another service, and no guard of this store is held while it is asked.
#[must_use]
pub fn instance_identity_store_id(
    store: &ComAmazonawsSsoadminSwbexternalserviceState,
    instance_arn: &str,
) -> Option<String> {
    store
        .instance(instance_arn)
        .map(|instance| instance.identity_store_id.clone())
}

/// The identity store connected to the instance the application `application_arn` is held
/// under, or `None` when this account holds no such application or its instance has gone.
#[must_use]
pub fn application_identity_store_id(
    store: &ComAmazonawsSsoadminSwbexternalserviceState,
    application_arn: &str,
) -> Option<String> {
    let instance_arn = store.application(application_arn)?.instance_arn.clone();
    instance_identity_store_id(store, &instance_arn)
}

/// Whether the identity store `identity_store_id` names ANSWERED that it holds no principal
/// of `principal_type` under `principal_id` — the one outcome that grounds a refusal.
///
/// `false` for a principal that store holds and for every non-answer, as the module header
/// states. Call it with NO store guard held — it awaits.
pub async fn principal_is_absent(
    ctx: &OperationContext<'_>,
    region: &str,
    identity_store_id: &str,
    principal_type: &str,
    principal_id: &str,
) -> bool {
    principal_record(ctx, region, identity_store_id, principal_type, principal_id).await
        == PrincipalRecord::Absent
}

/// What the identity store `identity_store_id` names answers about the principal
/// `principal_id` of `principal_type`, read through the reader that store's model binds for
/// that kind of record.
///
/// Call it with NO store guard held — it awaits.
pub async fn principal_record(
    ctx: &OperationContext<'_>,
    region: &str,
    identity_store_id: &str,
    principal_type: &str,
    principal_id: &str,
) -> PrincipalRecord {
    let Some((operation, member)) = principal_reader(principal_type) else {
        return PrincipalRecord::Unanswered;
    };
    // The Region lands in the authority the question is addressed to, so it is held to the
    // Region-label form first; a request that named none is read in this service's default.
    let region =
        ::service_common::arn::region_label(region).unwrap_or(crate::state::DEFAULT_REGION);
    let body = ::serde_json::json!({
        "IdentityStoreId": identity_store_id,
        member: principal_id,
    });
    let Some(answer) = signed_call(ctx, region, operation, &body).await else {
        return PrincipalRecord::Unanswered;
    };
    if ::service_common::error_type_locator::answered_error_shape(&answer).as_deref()
        == Some(RESOURCE_NOT_FOUND)
    {
        // That store ANSWERED that it holds no such record. The STATUS its wire reports the
        // class at is its own business — a caller branches on the error code, which is what
        // names the failure — so the code alone is what this reads.
        return PrincipalRecord::Absent;
    }
    if answer.status().is_success() {
        PrincipalRecord::Held
    } else {
        // Another answer ABOUT the principal (a throttle, a fault, another plane's refusal):
        // it says nothing about whether the record is there.
        PrincipalRecord::Unanswered
    }
}

/// One `awsJson1_1` call on the identity store in `region`, put in-process and answered as
/// that service answered it.
///
/// `None` means the question could not be PUT: the request could not be built or signed, or
/// the transport did not answer — a fact about this process rather than about the record.
async fn signed_call(
    ctx: &OperationContext<'_>,
    region: &str,
    operation: &str,
    body: &::serde_json::Value,
) -> Option<::aws_smithy_runtime_api::http::Response> {
    let host = format!("{IDENTITY_STORE}.{region}.amazonaws.com");
    let payload = ::serde_json::to_vec(body).ok()?;
    let mut request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", AMZ_JSON_1_1)
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .body(payload)
        .ok()?;
    // The emulator verifies every request signature, so this call carries one too: the
    // credential the framework hands the calling service, signed through the tree's one
    // in-process signer, under the signing name the addressed service authenticates.
    ::service_common::in_process_sigv4::sign_in_process_request(
        &mut request,
        IDENTITY_STORE,
        region,
        ctx,
    )
    .await
    .ok()?;
    let (parts, body) = request.into_parts();
    let request = ::http::Request::from_parts(parts, SdkBody::from(::bytes::Bytes::from(body)));
    let request = ::aws_smithy_runtime_api::http::Request::try_from(request).ok()?;
    let connector = ctx.callback().http_connector();
    HttpConnector::call(&connector, request).await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a reader that could not resolve the principal names the KIND of record, the
    /// member that kind is addressed by, the identifier the request spelled and the identity
    /// store it was looked for in.
    ///
    /// The rows differ along what the rule generalises over: both values of `PrincipalType`
    /// (`USER | GROUP`, the model's whole enum), both forms the `PrincipalId` pattern admits
    /// (a bare GUID and the `[0-9a-f]{10}-` prefixed one), and both forms of an identity
    /// store id this service hands out (the seeded store and a minted one).
    #[test]
    fn the_refusal_names_the_principal_and_the_store_it_was_looked_for_in() {
        let cases: [(&str, &str, &str, &str); 4] = [
            (
                "GROUP",
                "bfe05d00-cd00-4791-8e10-713539f3ebb5",
                "d-9067f3a1c2",
                "Unable to find the group with groupId bfe05d00-cd00-4791-8e10-713539f3ebb5 \
                 in identity store d-9067f3a1c2.",
            ),
            (
                "USER",
                "0F1E2D3C-4B5A-4697-8869-7A6B5C4D3E2F",
                "d-9067f3a1c2",
                "Unable to find the user with userId 0F1E2D3C-4B5A-4697-8869-7A6B5C4D3E2F \
                 in identity store d-9067f3a1c2.",
            ),
            (
                "USER",
                "13579bdf02-fedc1234-5678-4abc-8def-0123456789ab",
                "d-3c2b1a0998",
                "Unable to find the user with userId \
                 13579bdf02-fedc1234-5678-4abc-8def-0123456789ab in identity store \
                 d-3c2b1a0998.",
            ),
            (
                "GROUP",
                "13579bdf02-fedc1234-5678-4abc-8def-0123456789ab",
                "d-3c2b1a0998",
                "Unable to find the group with groupId \
                 13579bdf02-fedc1234-5678-4abc-8def-0123456789ab in identity store \
                 d-3c2b1a0998.",
            ),
        ];
        for (principal_type, principal_id, identity_store_id, expected) in cases {
            let worded =
                principal_not_found_message(principal_type, principal_id, identity_store_id);
            assert_eq!(
                worded, expected,
                "case {principal_type:?}/{principal_id:?}: expected {expected:?}, got {worded:?}"
            );
        }
    }

    /// RULE: a principal is resolved through the reader its own `PrincipalType` binds, and a
    /// value that is neither modelled type addresses no reader of that store at all.
    ///
    /// The rows are every value the model's `PrincipalType` enum carries
    /// (`crate::ops::types::PRINCIPAL_TYPE_VALUES`), plus values outside it — including the
    /// lowercase spelling, which is not the enum's.
    #[test]
    fn each_principal_type_is_resolved_through_its_own_reader() {
        for principal_type in crate::ops::types::PRINCIPAL_TYPE_VALUES {
            assert!(
                principal_reader(principal_type).is_some(),
                "case {principal_type:?}: every modelled principal type names a reader"
            );
        }
        for outside in ["user", "group", "ROLE", ""] {
            assert_eq!(
                principal_reader(outside),
                None,
                "case {outside:?}: a value outside the modelled enum names no reader"
            );
        }
    }
}
