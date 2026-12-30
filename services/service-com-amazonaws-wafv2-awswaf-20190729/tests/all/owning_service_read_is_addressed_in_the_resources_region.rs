// SPDX-License-Identifier: CC0-1.0

//! WHERE the read of the service that owns a protected resource is addressed — end to end
//! over the wire.
//!
//! The rule under test: WAF retrieves a protected resource from the service that owns it,
//! and it asks that service AT THE ENDPOINT OF THE REGION THE RESOURCE'S OWN ARN CARRIES —
//! which is where the resource lives. So a resource the owning service really holds in a
//! Region is HELD when it is named by an ARN of that Region, and an identifier that service
//! holds nothing for in that same Region is the propagation-aware
//! `WAFUnavailableEntityException` WAF refuses an unretrievable target with
//! (`smithy_query(query="shape",shape="WAFUnavailableEntityException")`). Nothing about the
//! answer is this service's: the resource's existence is the OWNING service's, read through
//! its own operation.
//!
//! That read is put together from the owning service's own model rather than driven through
//! its generated client crate (`service::owning_service_reads`), so the host it is addressed
//! at and the Region it is signed for are composed per call — which is the dimension this
//! suite varies and no sibling suite does: `crate::association_side_refusal_classes` pins
//! both outcomes in the harness's one default Region, and `crate::web_acl_associations` pins
//! every resource FORM with no owning service mounted at all. The rows below are several
//! Regions, each with its own web ACL, its own really-held pool and its own identifier
//! nothing holds, so a read addressed at the wrong endpoint — or signed for the wrong Region
//! — cannot pass.
//!
//! An Amazon Cognito user pool is the form used because that owning service is the one this
//! crate mounts beside WAFv2 (`Waf::mounting_user_pools`); the test binary of a crate is not
//! the place to mount four more services, which is the very cost this read exists to avoid.

use serde_json::{json, Value};

use crate::web_acl_lifecycle::{visibility, Waf};

/// The `X-Amz-Target` prefix WAFv2's own API is addressed under, as every suite of this
/// crate spells it.
const WAF_TARGET_PREFIX: &str = "AWSWAF_20190729";

/// The `X-Amz-Target` prefix the service that owns a user pool is addressed under.
const COGNITO_TARGET_PREFIX: &str = "AWSCognitoIdentityProviderService";

/// The sentence WAF refuses an unretrievable association TARGET with.
const UNAVAILABLE_ENTITY: &str =
    "AWS WAF couldn’t retrieve the resource that you requested. Retry your request.";

/// The error code that refusal carries.
const UNAVAILABLE_ENTITY_CODE: &str = "WAFUnavailableEntityException";

/// The error code the reads of a BINDING report for an ARN this service holds none for.
const NONEXISTENT_ITEM_CODE: &str = "WAFNonexistentItemException";

/// RULE: the owning service is asked about a protected resource at the endpoint of the
/// Region that resource's own ARN names — so a pool it really holds there binds, and an
/// identifier it holds nothing for there is refused as unretrievable.
#[tokio::test]
async fn the_owning_service_is_asked_in_the_region_the_resources_arn_names() {
    let waf = Waf::mounting_user_pools();

    // The rows differ along the Region the whole exchange happens in: the harness's own
    // default, and two the harness never signs for by itself — one in another partition
    // half of the world, one in a third — so the endpoint and the credential scope of the
    // read are built from the ARN rather than taken from any default.
    for region in ["us-west-2", "eu-west-1", "ap-southeast-2"] {
        let web_acl_arn = web_acl_in(&waf, region, &format!("owner-read-acl-{region}")).await;

        // A pool the owning service really holds in this Region, created through that
        // service's own wire at that Region's endpoint.
        let pool = user_pool_in(&waf, region, &format!("owner-read-pool-{region}")).await;
        let case = format!("a user pool held in {region}");
        let (status, body) = associate(&waf, region, &pool, &web_acl_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the association to be served, got {status} with {body}"
        );
        let bound = web_acl_in_front_of(&waf, region, &pool)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the pool must report its web ACL"));
        assert_eq!(
            bound["ARN"].as_str(),
            Some(web_acl_arn.as_str()),
            "case {case:?}: expected the web ACL {web_acl_arn}, got {bound}"
        );

        // The same exchange in the same Region for an identifier that service holds nothing
        // for: the only difference from the row above is the resource, so what the refusal
        // reports is that resource and not the addressing.
        let ghost = format!(
            "arn:aws:cognito-idp:{region}:{}:userpool/{region}_zZyYxXwWv",
            ::engine::emulator_account_id()
        );
        let case = format!("an identifier nothing holds in {region}");
        let (status, body) = associate(&waf, region, &ghost, &web_acl_arn).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected an unretrievable target to be refused, got {status} with \
             {body}"
        );
        assert_eq!(
            error_code(&body).as_deref(),
            Some(UNAVAILABLE_ENTITY_CODE),
            "case {case:?}: expected the unretrievable-target class, got {body}"
        );
        assert_eq!(
            body["Message"].as_str(),
            Some(UNAVAILABLE_ENTITY),
            "case {case:?}: expected that class's own sentence, got {body}"
        );
        let unbound = web_acl_in_front_of(&waf, region, &ghost).await;
        assert!(
            unbound.is_none(),
            "case {case:?}: a refused association must bind nothing, got {unbound:?}"
        );
        // ... and the pool that really is in front of the web ACL is left as it was, so the
        // refusal above changed nothing in this Region.
        let still = web_acl_in_front_of(&waf, region, &pool).await;
        assert_eq!(
            still.as_ref().and_then(|held| held["ARN"].as_str()),
            Some(web_acl_arn.as_str()),
            "case {case:?}: the held pool must keep its web ACL, got {still:?}"
        );
    }
}

/// The error shape a refusal names, read off the `awsJson` envelope's discriminator the way
/// a client reads it.
fn error_code(body: &Value) -> Option<String> {
    let named = body["__type"].as_str()?;
    Some(named.rsplit('#').next().unwrap_or(named).to_string())
}

/// Create a REGIONAL web ACL at `region`'s endpoint and answer its ARN.
async fn web_acl_in(waf: &Waf, region: &str, name: &str) -> String {
    let (status, created) = waf
        .call_service(
            region,
            "wafv2",
            WAF_TARGET_PREFIX,
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": "REGIONAL",
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "Rules": [],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "the setup CreateWebACL in {region} must succeed, got status {status} and body {created}"
    );
    created["Summary"]["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateWebACL must answer the web ACL's ARN, got {created}"))
        .to_string()
}

/// Create the user pool `name` at `region`'s endpoint, through the wire of the service that
/// owns it, and answer its ARN.
async fn user_pool_in(waf: &Waf, region: &str, name: &str) -> String {
    let (status, created) = waf
        .call_service(
            region,
            "cognito-idp",
            COGNITO_TARGET_PREFIX,
            "CreateUserPool",
            json!({ "PoolName": name }),
        )
        .await;
    assert_eq!(
        status, 200,
        "the setup CreateUserPool in {region} must succeed, got status {status} and body {created}"
    );
    created["UserPool"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must answer the pool's ARN, got {created}"))
        .to_string()
}

/// `AssociateWebACL` at `region`'s endpoint.
async fn associate(waf: &Waf, region: &str, resource_arn: &str, web_acl_arn: &str) -> (u16, Value) {
    waf.call_service(
        region,
        "wafv2",
        WAF_TARGET_PREFIX,
        "AssociateWebACL",
        json!({ "ResourceArn": resource_arn, "WebACLArn": web_acl_arn }),
    )
    .await
}

/// The web ACL in front of `resource_arn`, reported by WAF at `region`'s endpoint, or `None`
/// where nothing is — which this service reports either as a null member or, for an ARN it
/// holds no binding for at all, as the terminal `WAFNonexistentItemException`.
///
/// The Region-addressed sibling of `crate::web_acl_associations::web_acl_for_resource`,
/// which reads at the harness's own default endpoint.
async fn web_acl_in_front_of(waf: &Waf, region: &str, resource_arn: &str) -> Option<Value> {
    let (status, reported) = waf
        .call_service(
            region,
            "wafv2",
            WAF_TARGET_PREFIX,
            "GetWebACLForResource",
            json!({ "ResourceArn": resource_arn }),
        )
        .await;
    if status == 400 && error_code(&reported).as_deref() == Some(NONEXISTENT_ITEM_CODE) {
        return None;
    }
    assert_eq!(
        status, 200,
        "GetWebACLForResource in {region} must be served or report no binding, got status \
         {status} and body {reported}"
    );
    reported
        .get("WebACL")
        .filter(|held| !held.is_null())
        .cloned()
}
