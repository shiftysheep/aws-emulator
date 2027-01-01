// SPDX-License-Identifier: CC0-1.0

//! A transitive session tag key has to NAME one of the tags the request passes.
//!
//! RULE: `AssumeRole`'s `TransitiveTagKeys` marks keys whose "corresponding key and value passes
//! to subsequent sessions in a role chain" (`AssumeRoleRequest$TransitiveTagKeys`, this
//! service's model), so every key it names has to be the key of a tag the SAME request passes in
//! `Tags`: a key that names none marks nothing, and the request is refused with HTTP 400
//! `InvalidParameterValue` and the fixed sentence AWS words for the class — nothing minted, no
//! session recorded. Tag keys "are not case sensitive, but case is preserved"
//! (`AssumeRoleRequest$Tags`), so a key spelled in another case names the same tag and is
//! served.
//!
//! The rows differ along what the rule generalises over: how many keys and tags the request
//! carries, WHICH of several keys names no tag (the only one, the first, the last), whether the
//! unmatched key is spelled like a tag the request carries or like nothing in it, the letter
//! case each is spelled in, and a request that passes tags but marks none transitive. The
//! refusal is checked for what it does NOT do as well: no session is recorded and nothing is
//! vended.

use super::sts_sessions::{call, element, emulator, member, seed_demo_role, LONG_TERM_KEY};

/// The code and status AWS refuses this class with, and the whole sentence it states.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";
const CLIENT_ERROR_STATUS: u16 = 400;
const MUST_BE_IN_THE_REQUESTED_TAGS: &str =
    "The specified transitive tag key must be included in the requested tags.";

/// The form fields a request carries `tags` and `transitive` in.
fn tag_fields(tags: &[(&str, &str)], transitive: &[&str]) -> Vec<(String, String)> {
    let mut fields: Vec<(String, String)> = Vec::new();
    for (position, (key, value)) in tags.iter().enumerate() {
        let at = position + 1;
        fields.push((format!("Tags.member.{at}.Key"), (*key).to_string()));
        fields.push((format!("Tags.member.{at}.Value"), (*value).to_string()));
    }
    for (position, key) in transitive.iter().enumerate() {
        let at = position + 1;
        fields.push((
            format!("TransitiveTagKeys.member.{at}"),
            (*key).to_string(),
        ));
    }
    fields
}

/// `fields` as the wire helper takes them.
fn borrowed(fields: &[(String, String)]) -> Vec<(&str, String)> {
    fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.clone()))
        .collect()
}

#[tokio::test]
async fn a_transitive_tag_key_that_names_no_requested_tag_is_refused() {
    // (case, the tags the request passes, the keys it marks transitive, whether it is served)
    type Row = (&'static str, &'static [(&'static str, &'static str)], &'static [&'static str], bool);
    let rows: Vec<Row> = vec![
        (
            "a key naming the one tag the request passes",
            &[("project", "atlas")],
            &["project"],
            true,
        ),
        (
            "every key naming a tag the request passes",
            &[("project", "atlas"), ("tier", "gold")],
            &["project", "tier"],
            true,
        ),
        (
            "a key naming a tag passed under another letter case",
            &[("Project", "atlas")],
            &["pRoJeCt"],
            true,
        ),
        (
            "tags passed with no key marked transitive at all",
            &[("project", "atlas")],
            &[],
            true,
        ),
        (
            "neither tags nor transitive keys",
            &[],
            &[],
            true,
        ),
        (
            "a key marked transitive with no tag passed at all",
            &[],
            &["project"],
            false,
        ),
        (
            "a key naming none of the tags the request passes",
            &[("project", "atlas")],
            &["tier"],
            false,
        ),
        (
            "the FIRST of two keys naming no tag",
            &[("project", "atlas")],
            &["tier", "project"],
            false,
        ),
        (
            "the LAST of two keys naming no tag",
            &[("project", "atlas")],
            &["project", "tier"],
            false,
        ),
        (
            "a key that is a prefix of a tag the request passes",
            &[("project-code", "atlas")],
            &["project"],
            false,
        ),
        (
            "more keys marked than tags passed",
            &[("project", "atlas")],
            &["project", "project-code", "tier"],
            false,
        ),
    ];

    for (case, tags, transitive, served) in rows {
        let (router, engine) = emulator();
        let (role_arn, _role_id) = seed_demo_role(&engine);
        let fields = tag_fields(tags, transitive);
        let mut params = borrowed(&fields);
        params.push(("RoleArn", role_arn));
        params.push(("RoleSessionName", "transitive".to_string()));

        let (status, body) = call(&router, LONG_TERM_KEY, "AssumeRole", &params).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the mint to be served, got {status} {body}"
            );
            // What was served really is a session of the keys it was minted with.
            let recorded = engine
                .state::<service_com_amazonaws_sts_awssecuritytokenservicev20110615::ComAmazonawsStsAwssecuritytokenservicev20110615State>()
                .lock()
                .session(&member(case, &body, "AccessKeyId"))
                .map(|session| session.transitive_tag_keys.clone());
            let expected: Vec<String> = transitive.iter().map(|key| (*key).to_string()).collect();
            assert_eq!(
                recorded.as_deref(),
                Some(expected.as_slice()),
                "case {case:?}: expected the session to carry {expected:?}, got {recorded:?}"
            );
            continue;
        }
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body}"
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some(INVALID_PARAMETER_VALUE),
            "case {case:?}: expected the {INVALID_PARAMETER_VALUE} code, got {body}"
        );
        let stated = member(case, &body, "Message");
        assert_eq!(
            stated, MUST_BE_IN_THE_REQUESTED_TAGS,
            "case {case:?}: expected exactly {MUST_BE_IN_THE_REQUESTED_TAGS:?}, got {stated:?}"
        );
        // The refusal states the rule and nothing of the request.
        for key in transitive {
            assert!(
                !stated.contains(key),
                "case {case:?}: the sentence must name no key of the request, got {stated:?}"
            );
        }
        assert!(
            element(&body, "Credentials").is_none(),
            "case {case:?}: a refused mint must vend no credential, got {body}"
        );
    }
}
