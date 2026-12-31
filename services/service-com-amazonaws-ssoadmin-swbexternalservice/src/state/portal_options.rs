// SPDX-License-Identifier: CC0-1.0

//! The access portal options an application's record holds.
//!
//! An application's portal options say whether it is visible in the IAM Identity Center
//! access portal, and a reported application carries that answer TWICE: as the
//! `ApplicationVisibility` enum the model declares, and as a boolean beside it.
//! [`portal_options_record`] is the one place either is decided, so the two can never
//! disagree about one application.

use super::*;

/// The portal options to STORE for an application created with `options`: the caller's
/// sign-in options and visibility, with the boolean form of that visibility beside it.
///
/// `Visible` is the same statement as `Visibility` — the application is visible in the
/// access portal exactly when its visibility is
/// [`APPLICATION_VISIBILITY_ENABLED`] — so it is derived here rather than taken from the
/// request: a caller cannot store an application that is visible and not visible at once.
pub fn portal_options_record(options: PortalOptions) -> PortalOptions {
    PortalOptions {
        visible: Some(options.visibility == APPLICATION_VISIBILITY_ENABLED),
        ..options
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::APPLICATION_VISIBILITY_VALUES;

    /// The boolean form of every value the model's `ApplicationVisibility` enum admits
    /// (`crate::ops::types::APPLICATION_VISIBILITY_VALUES`), and of a value it does not:
    /// the application is visible exactly when its visibility is `ENABLED`.
    #[test]
    fn the_stored_visible_flag_is_the_boolean_form_of_the_visibility() {
        for visibility in APPLICATION_VISIBILITY_VALUES
            .iter()
            .copied()
            .chain(["", "enabled"])
        {
            let stored = portal_options_record(PortalOptions {
                sign_in_options: None,
                visibility: visibility.to_string(),
                visible: None,
            });
            assert_eq!(
                stored.visible,
                Some(visibility == APPLICATION_VISIBILITY_ENABLED),
                "case {visibility:?}: Visible is the boolean form of Visibility, got {:?}",
                stored.visible
            );
        }
    }

    /// A caller's own `Visible` cannot contradict the visibility it is stored beside.
    #[test]
    fn a_requested_visible_flag_does_not_survive_the_visibility_it_contradicts() {
        for requested in [None, Some(true), Some(false)] {
            let stored = portal_options_record(PortalOptions {
                sign_in_options: None,
                visibility: "DISABLED".to_string(),
                visible: requested,
            });
            assert_eq!(
                stored.visible,
                Some(false),
                "case {requested:?}: a DISABLED application is not visible, got {:?}",
                stored.visible
            );
        }
    }
}
