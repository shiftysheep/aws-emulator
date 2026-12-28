// SPDX-License-Identifier: CC0-1.0

//! A WAF web ACL cannot be deleted while a distribution of THIS service still names it.
//!
//! RULE: `wafv2:DeleteWebACL` refuses a web ACL that is still in front of a protected resource —
//! "before deleting any web ACL, first disassociate it from all resources" — with the modelled
//! `WAFAssociatedItemException`, and a CloudFront distribution is in front of one exactly when
//! the distribution's own `DistributionConfig$WebACLId` names it: that association lives in the
//! distribution's configuration rather than in WAF's bindings ("for Amazon CloudFront, don't use
//! this call. Instead, use your CloudFront distribution configuration"), which is why
//! `DeleteWebACL`'s own documentation sends an operator to `ListDistributionsByWebACLId` for it.
//! The refusal deletes nothing: WAF still reports the web ACL and its lock token still lands a
//! later delete. Once NO distribution names it any more, however it stopped naming it, the same
//! delete is served — and a second delete then answers `WAFNonexistentItemException`, because the
//! web ACL really is gone.
//!
//! The suite needs this service beside WAFv2 on one engine — the association is this service's
//! record and the delete is WAF's decision — which is what [`emulator_with_waf`] mounts, exactly
//! as `core/router/src/lib.rs` mounts them; this crate's test target links both, so the suite is
//! read here rather than in the router's one target, which links every service crate of the
//! workspace and has to stay inside the link budget the merge gate enforces.
//!
//! The rows differ along what the rule generalises over: HOW the distribution came to name the
//! web ACL (stated in the configuration the create submitted, or set by a later
//! `AssociateDistributionWebACL`), HOW MANY distributions name it at once (so clearing one of two
//! still leaves the delete refused), and HOW the naming ends (the whole-configuration update
//! stating an empty `WebACLId`, the dedicated `DisassociateDistributionWebACL`, or deleting the
//! distribution outright).

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{
    awaited_deployment, delete_distribution, update_distribution, API_VERSION,
};
use crate::distribution_web_acl_association::disassociate_web_acl;
use crate::edge_web_acl::emulator_with_waf;
use crate::waf_control_plane::{create_web_acl, json_string, waf_call, SCOPE_CLOUDFRONT};
use crate::web_acl_association::{associate_web_acl, create, read_back};

/// The modelled error WAF answers for a web ACL that is still in front of something, and the
/// whole sentence it states — fixed text naming nothing of the request (AWS writes both
/// apostrophes as U+2019).
const ASSOCIATED_ITEM: &str = "WAFAssociatedItemException";
const ASSOCIATED_ITEM_MESSAGE: &str = "AWS WAF couldn’t perform the operation because your \
     resource is being used by another resource or it’s associated with another resource.";

/// The modelled error WAF answers for a web ACL it holds nothing of.
const NONEXISTENT_ITEM: &str = "WAFNonexistentItemException";

/// The `DistributionConfig` a row submits: a disabled distribution over one custom origin,
/// naming `web_acl_id` when the row states one.
///
/// `PriceClass` is stated because an update submits the configuration WHOLE. `Enabled` is `false`
/// so a row that ends the naming by deleting the distribution can: "the specified CloudFront
/// distribution is not disabled" is what a delete of an enabled one earns.
fn config_xml(caller_reference: &str, web_acl_id: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{caller_reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>origin.example.com</DomainName>\
         <CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
         <OriginProtocolPolicy>https-only</OriginProtocolPolicy></CustomOriginConfig>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <ForwardedValues><QueryString>false</QueryString>\
         <Cookies><Forward>none</Forward></Cookies></ForwardedValues>\
         <MinTTL>0</MinTTL>\
         </DefaultCacheBehavior>\
         <Comment>{caller_reference}</Comment><Enabled>false</Enabled>\
         <PriceClass>PriceClass_All</PriceClass>\
         <WebACLId>{web_acl_id}</WebACLId>\
         </DistributionConfig>"
    )
}

/// One web ACL WAFv2 minted, as its own answer reports it, with the version a delete has to
/// state read fresh for every attempt.
struct WebAcl {
    name: String,
    id: String,
    arn: String,
    lock_token: String,
}

/// Create one web ACL in CloudFront's own namespace, with no rules and an allowing default
/// action: what a distribution is put behind.
async fn web_acl(router: &MultiServiceRouter, name: &str) -> WebAcl {
    let created = create_web_acl(router, name, SCOPE_CLOUDFRONT, "{\"Allow\":{}}", "").await;
    WebAcl {
        name: created.name,
        id: created.id,
        arn: created.arn,
        lock_token: created.lock_token,
    }
}

/// `wafv2:DeleteWebACL` for `web_acl` under `lock_token`: `(status, the body, the error type it
/// named)`.
async fn delete_web_acl(
    router: &MultiServiceRouter,
    web_acl: &WebAcl,
    lock_token: &str,
) -> (u16, String, String) {
    let body = format!(
        "{{\"Name\":\"{}\",\"Scope\":\"{SCOPE_CLOUDFRONT}\",\"Id\":\"{}\",\"LockToken\":\"{}\"}}",
        web_acl.name, web_acl.id, lock_token
    );
    let (status, answered) = waf_call(router, "DeleteWebACL", &body).await;
    // `awsJson1_1` names the error shape in `__type`, which may carry a namespace prefix.
    let named = json_string(&answered, "__type")
        .unwrap_or_default()
        .split('/')
        .next()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    (status, answered, named)
}

/// The lock token WAF reports for `web_acl` now, or `None` when WAF holds it no longer.
async fn held_lock_token(router: &MultiServiceRouter, web_acl: &WebAcl) -> Option<String> {
    let body = format!("{{\"ARN\":\"{}\"}}", web_acl.arn);
    let (status, answered) = waf_call(router, "GetWebACL", &body).await;
    if status != 200 {
        return None;
    }
    json_string(&answered, "LockToken")
}

/// How a distribution came to name the web ACL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reached {
    /// Stated in the `DistributionConfig` the create submitted.
    ByCreate,
    /// Set by a later `AssociateDistributionWebACL`.
    ByAssociate,
}

/// How a distribution stops naming the web ACL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cleared {
    /// `UpdateDistribution` submitting the whole configuration with an empty `WebACLId`.
    UpdateConfig,
    /// `DisassociateDistributionWebACL`.
    Disassociate,
    /// `DeleteDistribution`: the distribution itself goes, so nothing names the web ACL.
    DeleteDistribution,
}

/// One row: how many distributions name the web ACL, how each came to, and how each stops.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    distributions: usize,
    reached: Reached,
    cleared: Cleared,
}

const ROWS: &[Row] = &[
    Row {
        case: "one distribution, named by its create, cleared by the configuration update",
        distributions: 1,
        reached: Reached::ByCreate,
        cleared: Cleared::UpdateConfig,
    },
    Row {
        case: "one distribution, named by an association, cleared by the disassociation",
        distributions: 1,
        reached: Reached::ByAssociate,
        cleared: Cleared::Disassociate,
    },
    Row {
        case: "one distribution, named by its create, cleared by deleting the distribution",
        distributions: 1,
        reached: Reached::ByCreate,
        cleared: Cleared::DeleteDistribution,
    },
    Row {
        case: "two distributions, named by their creates, cleared one at a time",
        distributions: 2,
        reached: Reached::ByCreate,
        cleared: Cleared::UpdateConfig,
    },
    Row {
        case: "two distributions, named by associations, cleared one at a time",
        distributions: 2,
        reached: Reached::ByAssociate,
        cleared: Cleared::Disassociate,
    },
];

/// Put the web ACL in front of one distribution the way `reached` says, answering its id.
async fn protected_distribution(
    router: &MultiServiceRouter,
    case: &str,
    reference: &str,
    web_acl: &WebAcl,
    reached: Reached,
) -> String {
    match reached {
        Reached::ByCreate => {
            let (id, _) = create(router, case, &config_xml(reference, &web_acl.arn)).await;
            awaited_deployment(router, case, &id).await;
            id
        }
        Reached::ByAssociate => {
            let (id, etag) = create(router, case, &config_xml(reference, "")).await;
            let associated = associate_web_acl(router, &id, &web_acl.arn, Some(&etag)).await;
            assert_eq!(
                associated.status, 200,
                "case {case:?}: AssociateDistributionWebACL must succeed, got {} with {}",
                associated.status, associated.raw
            );
            awaited_deployment(router, case, &id).await;
            id
        }
    }
}

/// Take the web ACL off one distribution the way `cleared` says.
async fn clear(
    router: &MultiServiceRouter,
    case: &str,
    reference: &str,
    id: &str,
    cleared: Cleared,
) {
    let (_, etag, _) = read_back(router, id, case).await;
    let answered = match cleared {
        Cleared::UpdateConfig => {
            update_distribution(router, id, &config_xml(reference, ""), Some(&etag)).await
        }
        Cleared::Disassociate => disassociate_web_acl(router, id, Some(&etag)).await,
        Cleared::DeleteDistribution => delete_distribution(router, id, Some(&etag)).await,
    };
    let expected = if cleared == Cleared::DeleteDistribution {
        204
    } else {
        200
    };
    assert_eq!(
        answered.status, expected,
        "case {case:?}: the write that ends the naming ({cleared:?}) must answer HTTP {expected}, \
         got {} with {}",
        answered.status, answered.raw
    );
    if cleared != Cleared::DeleteDistribution {
        let (named, _, _) = read_back(router, id, case).await;
        assert!(
            named.is_empty(),
            "case {case:?}: expected the distribution to name no web ACL after {cleared:?}, got \
             {named:?}"
        );
    }
}

/// Assert `answered` is WAF's refusal for a web ACL that is still in front of something.
fn assert_refused(status: u16, answered: &str, named: &str, case: &str, context: &str) {
    assert_eq!(
        status, 400,
        "case {case:?} ({context}): expected HTTP 400 while a distribution names the web ACL, got \
         {status} with {answered}"
    );
    assert_eq!(
        named, ASSOCIATED_ITEM,
        "case {case:?} ({context}): expected {ASSOCIATED_ITEM}, got {named:?} with {answered}"
    );
    let message = json_string(answered, "message")
        .or_else(|| json_string(answered, "Message"))
        .unwrap_or_default();
    assert_eq!(
        message, ASSOCIATED_ITEM_MESSAGE,
        "case {case:?} ({context}): expected the message {ASSOCIATED_ITEM_MESSAGE:?}, got \
         {message:?}"
    );
}

/// The delete is refused while any distribution names the web ACL, writes nothing while it is,
/// is served once none does, and answers `WAFNonexistentItemException` the second time.
#[tokio::test]
async fn deleting_a_web_acl_a_distribution_names_is_refused_until_nothing_names_it() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = emulator_with_waf();
        let held = web_acl(&router, &format!("delete-guard-{index}")).await;

        // Each distribution reaches the web ACL the row's way, and is fully deployed before the
        // delete is tried — the condition the rule is stated about.
        let mut ids = Vec::new();
        for position in 0..row.distributions {
            let reference = format!("ref-delete-guard-{index}-{position}");
            ids.push((
                reference.clone(),
                protected_distribution(&router, case, &reference, &held, row.reached).await,
            ));
        }
        for (_, id) in &ids {
            let (named, _, _) = read_back(&router, id, case).await;
            assert_eq!(
                named, held.arn,
                "case {case:?}: expected the distribution to name {:?} before the delete, got \
                 {named:?}",
                held.arn
            );
        }

        // Clearing the distributions ONE at a time: every delete tried while any of them still
        // names the web ACL is refused, and leaves WAF holding it at its own version.
        for cleared_so_far in 0..ids.len() {
            let lock_token = held_lock_token(&router, &held).await.unwrap_or_else(|| {
                panic!("case {case:?}: WAF no longer holds the web ACL it was asked to delete")
            });
            let (status, answered, named) = delete_web_acl(&router, &held, &lock_token).await;
            assert_refused(
                status,
                &answered,
                &named,
                case,
                &format!("{} of {} cleared", cleared_so_far, ids.len()),
            );
            assert_eq!(
                held_lock_token(&router, &held).await.as_deref(),
                Some(lock_token.as_str()),
                "case {case:?}: expected the refused delete to leave WAF holding the web ACL at \
                 {lock_token:?}"
            );

            let (reference, id) = &ids[cleared_so_far];
            clear(&router, case, reference, id, row.cleared).await;
        }

        // Nothing names it any more, so the very same delete lands.
        let lock_token = held_lock_token(&router, &held).await.unwrap_or_else(|| {
            panic!("case {case:?}: WAF no longer holds the web ACL before the served delete")
        });
        let (status, answered, _) = delete_web_acl(&router, &held, &lock_token).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to be served once no distribution names the web \
             ACL, got {status} with {answered}"
        );
        assert_eq!(
            held_lock_token(&router, &held).await,
            None,
            "case {case:?}: expected WAF to hold the web ACL no longer"
        );

        // And the second delete is about a web ACL that is really gone.
        let (status, answered, named) = delete_web_acl(&router, &held, &lock_token).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from the second delete, got {status} with {answered}"
        );
        assert_eq!(
            named, NONEXISTENT_ITEM,
            "case {case:?}: expected {NONEXISTENT_ITEM} from the second delete, got {named:?} with \
             {answered}"
        );
    }
}

/// The guard reads this service's state and nothing else: a web ACL no distribution ever named is
/// deleted at once, and one a distribution names only after the delete would have been served is
/// unaffected by that other distribution.
#[tokio::test]
async fn a_web_acl_no_distribution_names_is_deleted_at_once() {
    let case = "named-by-nothing";
    let router = emulator_with_waf();
    let unnamed = web_acl(&router, "delete-guard-unnamed").await;
    let named = web_acl(&router, "delete-guard-named").await;

    // One distribution, in front of the OTHER web ACL: the account holds a protected
    // distribution, so what decides each delete is which web ACL that distribution names.
    let (id, _) = create(
        &router,
        case,
        &config_xml("ref-delete-guard-unnamed", &named.arn),
    )
    .await;
    awaited_deployment(&router, case, &id).await;

    let (status, answered, _) = delete_web_acl(&router, &unnamed, &unnamed.lock_token).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the web ACL no distribution names to be deleted, got {status} \
         with {answered}"
    );
    assert_eq!(
        held_lock_token(&router, &unnamed).await,
        None,
        "case {case:?}: expected WAF to hold the deleted web ACL no longer"
    );

    // While the one the distribution DOES name is refused.
    let lock_token = held_lock_token(&router, &named).await.unwrap_or_else(|| {
        panic!("case {case:?}: WAF no longer holds the web ACL the distribution names")
    });
    let (status, answered, error) = delete_web_acl(&router, &named, &lock_token).await;
    assert_refused(status, &answered, &error, case, "the named web ACL");
}
