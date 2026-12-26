// SPDX-License-Identifier: CC0-1.0

//! Unit tests for the parts of this store that decide something on their own, rather than
//! through a handler: how a DataZone user is NAMED by the profile the domain holds for it.

use super::{user_profile_display_name, UserProfile, USER_PROFILE_TYPE_IAM};
use crate::ops::types::{IamUserProfileDetails, SsoUserProfileDetails, UserProfileDetails};

/// A stored profile carrying `details` — the only part of a profile a display name is
/// resolved from.
fn profile(details: UserProfileDetails) -> UserProfile {
    UserProfile {
        id: "e398d0a2-f1b6-4c5d-8e7a-0b9c1d2e3f40".to_string(),
        domain_id: "dzd_named".to_string(),
        user_identifier: "whatever".to_string(),
        session_name: None,
        profile_type: USER_PROFILE_TYPE_IAM.to_string(),
        status: super::USER_PROFILE_STATUS_ACTIVATED.to_string(),
        details,
    }
}

/// An identity centre profile carrying the names given.
fn sso(
    username: Option<&str>,
    first_name: Option<&str>,
    last_name: Option<&str>,
) -> UserProfile {
    profile(UserProfileDetails::Sso(SsoUserProfileDetails {
        username: username.map(str::to_string),
        first_name: first_name.map(str::to_string),
        last_name: last_name.map(str::to_string),
    }))
}

/// An IAM profile for `arn`, with the session name given.
fn iam(arn: Option<&str>, session_name: Option<&str>) -> UserProfile {
    profile(UserProfileDetails::Iam(IamUserProfileDetails {
        arn: arn.map(str::to_string),
        principal_id: None,
        session_name: session_name.map(str::to_string),
        group_profile_id: None,
    }))
}

/// RULE over every arm of the modelled `UserProfileDetails`: a DataZone user is named
/// by its profile's own record — an identity centre user by its first and last name,
/// else by whichever single name it carries, else by its username; an IAM principal by
/// the NAME in its ARN's resource, which is neither the account, nor the entity type,
/// nor the path, plus the session it was assumed under where one is named — and by
/// NOTHING at all when the profile carries nothing to name it by.
#[test]
fn a_user_is_named_by_what_its_own_profile_records() {
    // (case, the profile, the name it must be reported with)
    let rows: Vec<(&str, UserProfile, Option<&str>)> = vec![
        (
            "an identity centre user with both names",
            sso(Some("ada@example.com"), Some("Ada"), Some("Lovelace")),
            Some("Ada Lovelace"),
        ),
        (
            "an identity centre user with a first name only",
            sso(Some("ada@example.com"), Some("Ada"), None),
            Some("Ada"),
        ),
        (
            "an identity centre user with a last name only",
            sso(Some("ada@example.com"), None, Some("Lovelace")),
            Some("Lovelace"),
        ),
        (
            "an identity centre user with neither, so its username",
            sso(Some("ada@example.com"), None, None),
            Some("ada@example.com"),
        ),
        (
            "an identity centre user this store can name at all",
            sso(None, None, None),
            None,
        ),
        (
            "an IAM user",
            iam(Some("arn:aws:iam::000000000000:user/ada"), None),
            Some("ada"),
        ),
        (
            "an IAM user under a path",
            iam(
                Some("arn:aws:iam::000000000000:user/engineering/data/ada"),
                None,
            ),
            Some("ada"),
        ),
        (
            "an IAM role",
            iam(
                Some("arn:aws:iam::000000000000:role/service-role/Reader"),
                None,
            ),
            Some("Reader"),
        ),
        (
            "an IAM role assumed under a session",
            iam(Some("arn:aws:iam::000000000000:role/Reader"), Some("ada")),
            Some("Reader/ada"),
        ),
        (
            "a role SESSION, which names the role and the session itself",
            iam(
                Some("arn:aws:sts::000000000000:assumed-role/Reader/ada"),
                Some("ada"),
            ),
            Some("Reader/ada"),
        ),
        (
            "the account's root principal, whose resource is the whole name",
            iam(Some("arn:aws:iam::000000000000:root"), None),
            Some("root"),
        ),
        (
            "a partition of its own",
            iam(Some("arn:aws-us-gov:iam::000000000000:user/ada"), None),
            Some("ada"),
        ),
        (
            "an IAM profile carrying no ARN at all",
            iam(None, Some("ada")),
            None,
        ),
        (
            "an IAM profile whose ARN names no resource",
            iam(Some("arn:aws:iam::000000000000:"), None),
            None,
        ),
        (
            "an IAM profile whose ARN is no ARN",
            iam(Some("not-an-arn"), None),
            None,
        ),
    ];

    for (case, profile, expected) in rows {
        let named = user_profile_display_name(&profile);
        assert_eq!(
            named.as_deref(),
            expected,
            "case {case:?}: expected {expected:?}, got {named:?}"
        );
    }
}
