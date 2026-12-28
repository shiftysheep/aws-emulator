// SPDX-License-Identifier: CC0-1.0

//! A probe at the FRONT DOOR: a request path whose relative segments climb above the root
//! addresses nothing, in either address form.
//!
//! The rule under test: a path's `..` segment "removes the preceding segment and the `/`" when
//! the reference is resolved (RFC 3986, *Remove Dot Segments*), so a path carrying more parent
//! segments than there are segments in front of them names no resource under the root it was
//! sent to. Such a request is refused for its ADDRESS, before anything about a bucket, a key or
//! a credential is read — a bare HTTP 400 with no error document, because there is no caller to
//! word one for.
//!
//! The other half of that rule — a path whose segments stay under the root addresses the key
//! exactly as written — is pinned by [`super::relative_path_segment_keys`].

use super::bucket_lifecycle::{router, send_bytes, send_bytes_to_host, Answer};
use super::object_and_tagging_roundtrip::{bucket, text};

/// RULE: the depth a path reaches decides whether it addresses anything — a walk that meets a
/// parent segment with nothing in front of it is refused at the front door, and one that does
/// not is served as the key it spells.
///
/// The rows differ along how many parent segments the path carries, where they sit, and what
/// stands between them: enough to reach the bucket segment, enough to pass it, a leading one,
/// and ones separated by a current-directory segment.
#[tokio::test]
async fn a_path_that_climbs_above_the_root_is_refused_at_the_front_door() {
    let router = router();
    let name = "above-the-root";
    bucket(&router, name).await;

    // (case, the path-style address, whether it climbs above the root)
    let rows: [(&str, String, bool); 6] = [
        (
            "parent segments that walk back inside the key",
            format!("/{name}/videos/2014/../../video1.wmv"),
            false,
        ),
        (
            "a parent segment that reaches the bucket segment",
            format!("/{name}/videos/../video1.wmv"),
            false,
        ),
        (
            "parent segments that pass the bucket segment",
            format!("/{name}/videos/../../../video1.wmv"),
            true,
        ),
        (
            "a parent segment with nothing in front of it",
            "/../video1.wmv".to_string(),
            true,
        ),
        (
            "parent segments with a current-directory segment between them",
            format!("/{name}/videos/.././../../video1.wmv"),
            true,
        ),
        (
            "a current-directory segment alone",
            format!("/{name}/./video1.wmv"),
            false,
        ),
    ];

    for (case, path, climbs) in rows {
        let written = send_bytes(&router, "PUT", &path, &[], b"payload").await;
        match climbs {
            true => {
                assert_eq!(
                    written.status,
                    400,
                    "case {case:?} ({path:?}): a path above the root must be refused, got {} \
                     with body {:?}",
                    written.status,
                    text(&written)
                );
                assert!(
                    written.body.is_empty(),
                    "case {case:?}: that refusal carries no error document, got {:?}",
                    text(&written)
                );
            }
            false => assert_eq!(
                written.status,
                200,
                "case {case:?} ({path:?}): a path under the root addresses the key it spells, \
                 got {} with body {:?}",
                written.status,
                text(&written)
            ),
        }
    }
}

/// RULE, over the ADDRESS FORM: the depth is read in the path-style form every route of this
/// service is bound in, so a virtual-hosted address whose path climbs above the root is refused
/// the same way — the bucket is one segment whichever half of the address carries it.
#[tokio::test]
async fn the_same_depth_decides_a_virtual_hosted_address() {
    let router = router();
    let name = "above-the-root-hosted";
    bucket(&router, name).await;

    for (case, path, climbs) in [
        ("a key whose segments stay inside it", "/videos/../clip.wmv", false),
        ("a key whose segments pass the root", "/../../clip.wmv", true),
    ] {
        let answered: Answer = send_bytes_to_host(
            &router,
            "PUT",
            &format!("{name}.s3.us-east-1.amazonaws.com"),
            path,
            &[],
            b"payload",
        )
        .await;
        let expected = match climbs {
            true => 400,
            false => 200,
        };
        assert_eq!(
            answered.status,
            expected,
            "case {case:?} ({path:?}): expected {expected}, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
    }
}
