// SPDX-License-Identifier: CC0-1.0

//! What becomes of the web ACL in front of a STAGE when that stage is removed.
//!
//! `Stage$webAclArn` is "the ARN of the WebAcl associated with the Stage", and that
//! association is WAFv2's own record, keyed by the stage's own ARN — the ARN
//! `AssociateWebACL` bound ([`crate::state::stage_arn`]). A web ACL protects a resource
//! that EXISTS, so the binding does not outlive the stage it names: when the stage goes,
//! the binding goes with it, and WAF's own readers agree with this service — the web ACL
//! stops listing the stage among the resources it protects, reports no web ACL for its
//! ARN, and can be deleted again.
//!
//! The release lives here, beside the reclamation of the references this service's OWN
//! records hold on a stage ([`crate::state::ComAmazonawsApigatewayBackplanecontrolserviceState::forget_api_stage`]),
//! because it is a property of the association rather than of one delete handler: every
//! path that removes a stage keeps the invariant.

/// Release the web ACL WAF has in front of the stage `stage_name` of the api
/// `rest_api_id`, created in `region`, and answer the ARN of the web ACL that was in
/// front of it.
///
/// `None` when no web ACL was there to release — including an emulator this service is
/// mounted in without WAFv2, where no association can exist at all.
///
/// Call it with NO lock of this service's store held: it locks the wafv2 store, exactly
/// as the report of the binding does ([`crate::state::associated_web_acl_arn`]), and that
/// service holds no record of this one, so the two are never held at the same time.
pub fn release_web_acl_association<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    rest_api_id: &str,
    stage_name: &str,
) -> Option<String> {
    let arn = crate::state::stage_arn(region, rest_api_id, stage_name);
    ::service_com_amazonaws_wafv2_awswaf_20190729::state::forget_protected_resource(engine, &arn)
}
