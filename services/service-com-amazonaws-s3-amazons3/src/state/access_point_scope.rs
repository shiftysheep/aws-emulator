// SPDX-License-Identifier: CC0-1.0

//! The SCOPE an access point confines its data path to: the object prefixes a request made
//! through it may address, and the API operations it may ask for.
//!
//! "You can use the access point scope to restrict access to specific prefixes, API
//! operations, or a combination of both" (the `Scope` shape of S3 Control, which is what
//! `PutAccessPointScope` stores and `DeleteAccessPointScope` clears). So a scope is an
//! AUTHORIZATION BOUNDARY on the path and not a document: a request addressed through the
//! access point for a key outside the prefixes it names, or asking for an operation it does
//! not name, is refused — and an access point carrying no scope, or one whose scope names
//! neither, restricts nothing.
//!
//! The restriction is decided where the request is authorized
//! ([`crate::service::request_authorization::denial`] for the credentialed caller,
//! [`super::Bucket::anonymous_object_read_refusal`] for the one that presents no credential),
//! from the scope published onto the access point's own route
//! ([`super::access_points::AccessPointRoute::scope`]) — the same discipline as the VPC the
//! access point may be confined to, and for the same reason: neither is a policy, so no grant
//! in any document lifts either.
//!
//! WHICH operation a request asks for is read off the IAM action it is authorized under: an
//! action is `<service>:<operation>`, and every value the scope's permission list may carry
//! (`smithy_query(query="shape",shape="ScopePermission")`: `GetObject`,
//! `GetObjectAttributes`, `ListMultipartUploadParts`, `ListBucket`,
//! `ListBucketMultipartUploads`, `PutObject`, `DeleteObject`, `AbortMultipartUpload`) is the
//! operation half of the action that authorizes it — so the action every handler of this
//! service already states is what the permission list is held against, and no second table
//! from operation names to actions can drift from it.
//!
//! WHAT THE PREFIXES CONFINE is the OBJECTS reached through the access point: the scope's own
//! documentation states the restriction over "specific prefixes" and "API operations" and
//! states no rule about an ENUMERATION of the fronted bucket, so a request that reaches no
//! object of it — the listing of what the access point fronts, a HEAD of the bucket behind it
//! — is decided by the operation half alone. A scope that does not name the listing's own
//! operation refuses it outright, which is the restriction the scope DOES state about it; one
//! that names it serves the listing of the bucket, whatever prefixes the scope also names.
//! Nothing here filters a served answer: a refusal is the only thing a scope decides, so an
//! answer this emulator serves is the whole answer the operation computes.

use super::access_points::AccessPointRoute;

/// What ONE access point's scope restricts, as the data plane holds it: the object key
/// prefixes access through the access point is confined to, and the API operations it is
/// confined to.
///
/// Both lists are the ones the owning service stored, in the order it stored them, and an
/// EMPTY list restricts nothing of its kind — a scope naming prefixes alone leaves every
/// operation to the policies in force, and one naming permissions alone leaves every key to
/// them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccessPointScope {
    /// The object key prefixes access through the access point is confined to.
    pub prefixes: Vec<String>,
    /// The API operations access through the access point is confined to, each one of the
    /// values the owning service's `ScopePermission` publishes (see the module docs).
    pub permissions: Vec<String>,
}

impl AccessPointScope {
    /// Whether this scope admits `action` — the IAM action the request is authorized under —
    /// on `key`, the object key the request addresses, and `None` for a request that
    /// addresses the access point's bucket itself rather than one of its objects.
    ///
    /// Both halves have to admit it: the operation has to be among the ones the scope names,
    /// and the key under one of the prefixes it names. A request naming NO key is judged by
    /// the operation half alone — the prefixes confine which objects may be reached through
    /// the access point, and such a request reaches none.
    pub fn admits(&self, action: &str, key: Option<&str>) -> bool {
        self.admits_the_operation(action) && self.admits_the_key(key)
    }

    /// Whether the operation `action` authorizes is among the ones this scope names, which a
    /// scope naming none leaves entirely to the documents in force.
    fn admits_the_operation(&self, action: &str) -> bool {
        if self.permissions.is_empty() {
            return true;
        }
        let asked = operation_authorized_by(action);
        self.permissions
            .iter()
            .any(|permission| permission.eq_ignore_ascii_case(asked))
    }

    /// Whether `key` is under one of the prefixes this scope names, which a scope naming none
    /// leaves entirely to the documents in force.
    ///
    /// A request naming NO key reaches no object of the fronted bucket, so the prefixes have
    /// nothing to say about it (see the module docs) and it is left to the operation half.
    fn admits_the_key(&self, key: Option<&str>) -> bool {
        if self.prefixes.is_empty() {
            return true;
        }
        let Some(key) = key else {
            return true;
        };
        self.prefixes
            .iter()
            .any(|prefix| key.starts_with(prefix.as_str()))
    }
}

/// The API operation an IAM `action` authorizes: the half after the service namespace, since
/// an action is written `<service>:<operation>` (IAM User Guide, *Actions*). Total over any
/// text — a value carrying no namespace at all is the operation it names — so no caller has
/// to decide what an action it cannot read asks for.
fn operation_authorized_by(action: &str) -> &str {
    action.split(':').next_back().unwrap_or(action)
}

/// The access point the request being served came THROUGH when the scope that access point
/// carries does not admit `action` on `resource` — the one state in which the access point
/// refuses the request whatever the documents in force say.
///
/// `resource` is the bucket-scoped ARN the operation asked about, which is what every
/// decision of this service is taken over, so the OBJECT KEY the prefixes confine is read off
/// it ([`AccessPointRoute::key_addressed`]) and nothing else has to be threaded through: a
/// decision taken over the bucket itself, or over a resource this access point opens no path
/// onto (the source a copy reads), names no key of the fronted bucket and is judged by the
/// operation half of the scope alone — which is the half that is a property of the REQUEST
/// rather than of any one resource it names.
///
/// ONE place, so the decision taken for a CREDENTIALED caller
/// (`crate::service::request_authorization::denial`) and the one taken for the ANONYMOUS
/// caller ([`super::Bucket::anonymous_object_read_refusal`]) answer it alike.
pub(crate) fn addressed_outside_its_scope(
    action: &str,
    resource: &str,
) -> Option<AccessPointRoute> {
    let route = super::access_points::addressed()?;
    let scope = route.scope.as_ref()?;
    let admitted = scope.admits(action, route.key_addressed(resource));
    (!admitted).then_some(route)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scope over `prefixes` and `permissions`, as the owning service publishes one.
    fn scope(prefixes: &[&str], permissions: &[&str]) -> AccessPointScope {
        AccessPointScope {
            prefixes: prefixes.iter().map(|value| value.to_string()).collect(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    #[test]
    fn a_scope_admits_exactly_the_prefixes_and_the_operations_it_names() {
        // (case, the scope, the IAM action the request is authorized under, the key it
        // addresses, whether the scope admits it). The rows span what the rule generalises
        // over: which half of the scope is stated, the number of entries in each, the form of
        // the key (bare, nested, deeper than the prefix, a sibling whose name only starts
        // like it), and a request that names no key at all.
        let rows: [(&str, AccessPointScope, &str, Option<&str>, bool); 18] = [
            (
                "a key under the one prefix",
                scope(&["inbox/"], &[]),
                "s3:PutObject",
                Some("inbox/kept.txt"),
                true,
            ),
            (
                "a key outside the one prefix",
                scope(&["inbox/"], &[]),
                "s3:PutObject",
                Some("elsewhere/blocked.txt"),
                false,
            ),
            (
                "a key nested deeper under the prefix",
                scope(&["inbox/"], &[]),
                "s3:GetObject",
                Some("inbox/2026/03/report.csv"),
                true,
            ),
            (
                "a key that only starts like the prefix",
                scope(&["inbox/"], &[]),
                "s3:GetObject",
                Some("inboxed.txt"),
                false,
            ),
            (
                "a prefix that is no directory at all",
                scope(&["report-"], &[]),
                "s3:GetObject",
                Some("report-2026.csv"),
                true,
            ),
            (
                "one of several prefixes",
                scope(&["inbox/", "outbox/", "archive/2026/"], &[]),
                "s3:DeleteObject",
                Some("archive/2026/old.txt"),
                true,
            ),
            (
                "a key under none of several prefixes",
                scope(&["inbox/", "outbox/", "archive/2026/"], &[]),
                "s3:DeleteObject",
                Some("archive/2025/old.txt"),
                false,
            ),
            (
                "a scope naming no prefix at all leaves every key",
                scope(&[], &["PutObject"]),
                "s3:PutObject",
                Some("anywhere/at/all.txt"),
                true,
            ),
            (
                "an operation the scope names",
                scope(&[], &["PutObject", "GetObject"]),
                "s3:GetObject",
                Some("inbox/kept.txt"),
                true,
            ),
            (
                "an operation the scope does not name",
                scope(&[], &["PutObject", "GetObject"]),
                "s3:DeleteObject",
                Some("inbox/kept.txt"),
                false,
            ),
            (
                "the listing of the bucket, named by the scope",
                scope(&[], &["ListBucket"]),
                "s3:ListBucket",
                None,
                true,
            ),
            (
                "the listing of the bucket, not named by the scope",
                scope(&[], &["GetObject"]),
                "s3:ListBucket",
                None,
                false,
            ),
            (
                "a bucket-level call under a prefix-only scope",
                scope(&["inbox/"], &[]),
                "s3:ListBucket",
                None,
                true,
            ),
            (
                "an action of another namespace naming an operation the scope holds",
                scope(&[], &["GetObject"]),
                "s3express:GetObject",
                Some("inbox/kept.txt"),
                true,
            ),
            (
                "an action carrying no namespace at all",
                scope(&[], &["AbortMultipartUpload"]),
                "AbortMultipartUpload",
                Some("inbox/kept.txt"),
                true,
            ),
            (
                "both halves satisfied",
                scope(&["inbox/"], &["PutObject", "GetObject"]),
                "s3:PutObject",
                Some("inbox/kept.txt"),
                true,
            ),
            (
                "the prefix satisfied and the operation not",
                scope(&["inbox/"], &["PutObject", "GetObject"]),
                "s3:DeleteObject",
                Some("inbox/kept.txt"),
                false,
            ),
            (
                "the operation satisfied and the prefix not",
                scope(&["inbox/"], &["PutObject", "GetObject"]),
                "s3:PutObject",
                Some("elsewhere/blocked.txt"),
                false,
            ),
        ];
        for (case, scope, action, key, expected) in rows {
            let admitted = scope.admits(action, key);
            assert_eq!(
                admitted, expected,
                "case {case:?}: expected {scope:?} to admit {action} on {key:?} = {expected}, \
                 got {admitted}"
            );
        }
    }

    #[test]
    fn a_scope_decides_only_the_requests_made_through_its_own_access_point() {
        use super::super::access_points::remember;
        let scoped = |scope: Option<AccessPointScope>| AccessPointRoute {
            arn: "arn:aws:s3express:us-east-1:000000000000:accesspoint/reports-ap".to_string(),
            name: "reports-ap".to_string(),
            account_id: "000000000000".to_string(),
            alias: "reports-ap".to_string(),
            bucket: "reports--use1-az4--x-s3".to_string(),
            vpc_id: None,
            policy: None,
            scope,
        };
        let fronted = |key: &str| {
            format!(
                "{}/{key}",
                super::super::bucket_arn("reports--use1-az4--x-s3")
            )
        };
        // (case, the access point the request came through, the action, the resource the
        // decision names, whether the scope refuses it).
        let rows: [(&str, Option<AccessPointRoute>, &str, String, bool); 7] = [
            (
                "no access point at all",
                None,
                "s3:PutObject",
                fronted("elsewhere/blocked.txt"),
                false,
            ),
            (
                "an access point carrying no scope",
                Some(scoped(None)),
                "s3:PutObject",
                fronted("elsewhere/blocked.txt"),
                false,
            ),
            (
                "a key outside the scoped prefix",
                Some(scoped(Some(scope(&["inbox/"], &["PutObject"])))),
                "s3:PutObject",
                fronted("elsewhere/blocked.txt"),
                true,
            ),
            (
                "a key inside the scoped prefix",
                Some(scoped(Some(scope(&["inbox/"], &["PutObject"])))),
                "s3:PutObject",
                fronted("inbox/kept.txt"),
                false,
            ),
            (
                "an operation the scope does not name",
                Some(scoped(Some(scope(&[], &["PutObject"])))),
                "s3:DeleteObject",
                fronted("inbox/kept.txt"),
                true,
            ),
            (
                "another bucket's object under an operation the scope names: no prefix of \
                 this access point confines a key it opens no path onto",
                Some(scoped(Some(scope(&["inbox/"], &["GetObject"])))),
                "s3:GetObject",
                format!("{}/anything.txt", super::super::bucket_arn("other-bucket")),
                false,
            ),
            (
                "the fronted bucket itself under an operation the scope names",
                Some(scoped(Some(scope(&["inbox/"], &["ListBucket"])))),
                "s3:ListBucket",
                super::super::bucket_arn("reports--use1-az4--x-s3"),
                false,
            ),
        ];
        for (case, through, action, resource, refused) in rows {
            remember(through);
            let answer = addressed_outside_its_scope(action, &resource);
            assert_eq!(
                answer.is_some(),
                refused,
                "case {case:?}: expected {action} on {resource:?} to be refused by the scope = \
                 {refused}, got {answer:?}"
            );
        }
        // The note is the request's own: nothing is left behind for the next decision.
        remember(None);
    }

    #[test]
    fn a_scope_naming_neither_half_restricts_nothing() {
        // Every entry of the published permission catalog, on a key no prefix could be
        // narrower about, and on the bucket itself: an empty scope leaves each of them
        // exactly as an access point carrying no scope leaves it (`ScopePermission`, see the
        // module docs).
        let empty = AccessPointScope::default();
        for permission in [
            "GetObject",
            "GetObjectAttributes",
            "ListMultipartUploadParts",
            "ListBucket",
            "ListBucketMultipartUploads",
            "PutObject",
            "DeleteObject",
            "AbortMultipartUpload",
        ] {
            let action = format!("s3:{permission}");
            for key in [Some("any/key.txt"), None] {
                assert!(
                    empty.admits(&action, key),
                    "case {permission:?}: an empty scope must admit {action} on {key:?}, and it \
                     did not"
                );
            }
        }
    }
}
