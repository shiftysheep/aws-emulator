// SPDX-License-Identifier: CC0-1.0

//! Whether Amazon SES tracks what a recipient DOES with a message — opens it, or clicks a link
//! in it — which is settled per MESSAGE, from three statements of the same preference.
//!
//! "Without an override, engagement tracking is determined by your account-level
//! `EngagementMetrics` setting, which you configure using the `PutAccountVdmAttributes`
//! operation, by the `EngagementMetrics` setting of the configuration set that the message uses,
//! which you configure using the `PutConfigurationSetVdmOptions` operation"
//! (`TrackingConfigurationOverrides`) — and WITH one, by the override the sending request states:
//! "an override applies only to the message or messages in the request that contains it. It
//! doesn't change your account-level settings, and it doesn't change the configuration set that
//! the request uses" (`ConfigurationOverrides`).
//!
//! So the preference is resolved from the narrowest statement outwards — the request's own
//! override, else the set the message is sent with, else the account — and NOTHING of it is
//! written back: the setting a later `GetConfigurationSet` or `GetAccount` reports is the one
//! those surfaces stored, whatever a send overrode for its own messages. What each accepted
//! message was accepted under is recorded on that message
//! ([`super::SentMessage::engagement_tracking`]), which is where the scope of an override is
//! visible: the messages of the request that carried it, and no other.
//!
//! One module, because both sends of this surface take the member — a single send and a bulk
//! send resolve the same preference the same way, and neither writes it anywhere the other
//! would read it as a setting.
//!
//! Split out of the state module root so this one concern lives in its own file; every item is
//! re-exported from [`crate::state`], so a caller still reaches it as `crate::state::…`.

use super::*;

/// The engagement tracking ONE accepted message was accepted under.
///
/// Both members are decided ([`request_engagement_tracking`]) rather than carried as the
/// `FeatureStatus` strings the request and the stored settings state them in: the question a
/// message's record answers is whether SES tracks that event for it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EngagementTracking {
    /// Whether Amazon SES tracks when a recipient opens this message
    /// (`TrackingConfigurationOverrides$OpenTrackingEnabled`).
    pub open: bool,
    /// Whether Amazon SES tracks when a recipient clicks a link in this message
    /// (`TrackingConfigurationOverrides$ClickTrackingEnabled`).
    pub click: bool,
}

/// The engagement tracking every message of ONE sending request is accepted under: what the
/// request's own `ConfigurationOverrides` states for them, and otherwise the setting that
/// "would otherwise apply to the message" — the configuration set's, else the account's.
///
/// Each of the two events is resolved on its own, because an override states them separately
/// and "if you don't specify this value, Amazon SES uses the open tracking setting that would
/// otherwise apply to the message".
#[must_use]
pub fn request_engagement_tracking(
    store: &ComAmazonawsSesv2SimpleemailserviceV2State,
    configuration_set_name: Option<&str>,
    overrides: Option<&crate::ops::types::ConfigurationOverrides>,
) -> EngagementTracking {
    let otherwise = settled_engagement_metrics(store, configuration_set_name);
    let tracking = overrides.and_then(|overrides| overrides.tracking.as_ref());
    EngagementTracking {
        open: feature_status(tracking.and_then(|tracking| tracking.open_tracking_enabled.as_deref()))
            .unwrap_or(otherwise),
        click: feature_status(
            tracking.and_then(|tracking| tracking.click_tracking_enabled.as_deref()),
        )
        .unwrap_or(otherwise),
    }
}

/// The engagement-metrics setting that applies to a message sent with `configuration_set_name`
/// when the request overrides nothing: the SET's own setting where it states one, and otherwise
/// the account's.
///
/// A set that states nothing does not turn the account's setting off — it states no preference of
/// its own — so the account's is what remains to apply.
fn settled_engagement_metrics(
    store: &ComAmazonawsSesv2SimpleemailserviceV2State,
    configuration_set_name: Option<&str>,
) -> bool {
    let of_the_set = configuration_set_name
        .and_then(|set_name| store.configuration_sets.get(set_name))
        .and_then(|set| set.vdm_options.as_ref())
        .and_then(|options| options.dashboard_options.as_ref())
        .and_then(|dashboard| dashboard.engagement_metrics.as_deref());
    let of_the_account = store
        .account
        .vdm_dashboard_attributes
        .as_ref()
        .and_then(|dashboard| dashboard.engagement_metrics.as_deref());
    feature_status(of_the_set)
        .or_else(|| feature_status(of_the_account))
        .unwrap_or(false)
}

/// What a `FeatureStatus` says, and `None` for a setting that states nothing at all — a member
/// the request or the record does not carry, and a value outside the modelled set, which states
/// no preference this can read.
fn feature_status(status: Option<&str>) -> Option<bool> {
    match status? {
        FEATURE_ENABLED => Some(true),
        FEATURE_DISABLED => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        ConfigurationOverrides, DashboardAttributes, DashboardOptions,
        TrackingConfigurationOverrides, VdmOptions,
    };

    /// The configuration set the rows below send with.
    const SET: &str = "engagement";

    /// A store whose account states `account` for its engagement metrics and whose
    /// configuration set [`SET`] states `set`.
    fn store(
        account: Option<&str>,
        set: Option<&str>,
    ) -> ComAmazonawsSesv2SimpleemailserviceV2State {
        let mut store = ComAmazonawsSesv2SimpleemailserviceV2State::default();
        store.account.vdm_dashboard_attributes = account.map(|status| DashboardAttributes {
            engagement_metrics: Some(status.to_string()),
        });
        let mut record = ConfigurationSetRecord::new(SET, SystemTime::UNIX_EPOCH);
        record.vdm_options = set.map(|status| VdmOptions {
            dashboard_options: Some(DashboardOptions {
                engagement_metrics: Some(status.to_string()),
            }),
            guardian_options: None,
        });
        store.configuration_sets.insert(SET.to_string(), record);
        store
    }

    /// The `ConfigurationOverrides` stating `open` and `click`.
    fn overrides(open: Option<&str>, click: Option<&str>) -> ConfigurationOverrides {
        ConfigurationOverrides {
            tracking: Some(TrackingConfigurationOverrides {
                open_tracking_enabled: open.map(str::to_string),
                click_tracking_enabled: click.map(str::to_string),
            }),
        }
    }

    /// RULE: the engagement tracking a message is accepted under is the request's own override
    /// where it states one, else the configuration set's engagement-metrics setting, else the
    /// account's — each of the two events decided on its own, and nothing stated at all meaning
    /// no tracking.
    ///
    /// The rows span what the rule generalises over: which of the three statements carries the
    /// preference, each of the two values a statement may carry, a request that overrides one
    /// event and not the other, a send that names no configuration set at all, and a status
    /// outside the modelled value set, which states nothing.
    #[test]
    fn a_messages_engagement_tracking_comes_from_the_narrowest_statement_of_it() {
        // (case, the account's setting, the set's setting, the set the send names, the
        // override's open and click statements, the tracking the messages are accepted under)
        type Row = (
            &'static str,
            Option<&'static str>,
            Option<&'static str>,
            Option<&'static str>,
            Option<(Option<&'static str>, Option<&'static str>)>,
            EngagementTracking,
        );
        let rows: [Row; 10] = [
            (
                "nothing states a preference at all",
                None,
                None,
                Some(SET),
                None,
                EngagementTracking {
                    open: false,
                    click: false,
                },
            ),
            (
                "the account enables it and nothing narrower states anything",
                Some(FEATURE_ENABLED),
                None,
                Some(SET),
                None,
                EngagementTracking {
                    open: true,
                    click: true,
                },
            ),
            (
                "the account enables it and the send names no set",
                Some(FEATURE_ENABLED),
                None,
                None,
                None,
                EngagementTracking {
                    open: true,
                    click: true,
                },
            ),
            (
                "the set disables what the account enabled",
                Some(FEATURE_ENABLED),
                Some(FEATURE_DISABLED),
                Some(SET),
                None,
                EngagementTracking {
                    open: false,
                    click: false,
                },
            ),
            (
                "the set enables what the account disabled",
                Some(FEATURE_DISABLED),
                Some(FEATURE_ENABLED),
                Some(SET),
                None,
                EngagementTracking {
                    open: true,
                    click: true,
                },
            ),
            (
                "the request enables both events the set disabled",
                Some(FEATURE_DISABLED),
                Some(FEATURE_DISABLED),
                Some(SET),
                Some((Some(FEATURE_ENABLED), Some(FEATURE_ENABLED))),
                EngagementTracking {
                    open: true,
                    click: true,
                },
            ),
            (
                "the request disables both events the set enabled",
                Some(FEATURE_ENABLED),
                Some(FEATURE_ENABLED),
                Some(SET),
                Some((Some(FEATURE_DISABLED), Some(FEATURE_DISABLED))),
                EngagementTracking {
                    open: false,
                    click: false,
                },
            ),
            (
                "the request overrides clicks only, over an enabled set",
                None,
                Some(FEATURE_ENABLED),
                Some(SET),
                Some((None, Some(FEATURE_DISABLED))),
                EngagementTracking {
                    open: true,
                    click: false,
                },
            ),
            (
                "the request overrides opens only, over a set that states nothing",
                None,
                None,
                Some(SET),
                Some((Some(FEATURE_ENABLED), None)),
                EngagementTracking {
                    open: true,
                    click: false,
                },
            ),
            (
                "a status outside the modelled value set states nothing",
                Some(FEATURE_ENABLED),
                Some("SOMETIMES"),
                Some(SET),
                Some((Some("MAYBE"), None)),
                EngagementTracking {
                    open: true,
                    click: true,
                },
            ),
        ];
        for (case, account, set, named, stated, expected) in rows {
            let store = store(account, set);
            let stated = stated.map(|(open, click)| overrides(open, click));
            let actual = request_engagement_tracking(&store, named, stated.as_ref());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: resolving a request's engagement tracking reads the account and the configuration
    /// set and writes NEITHER — an override "doesn't change your account-level settings, and it
    /// doesn't change the configuration set that the request uses".
    #[test]
    fn an_override_changes_no_setting_it_was_resolved_against() {
        let case = "an override of both events over an enabled set";
        let store = store(Some(FEATURE_ENABLED), Some(FEATURE_ENABLED));
        let stated = overrides(Some(FEATURE_DISABLED), Some(FEATURE_DISABLED));
        let before = format!("{:?}", (&store.account.vdm_dashboard_attributes, &store.configuration_sets));
        let tracking = request_engagement_tracking(&store, Some(SET), Some(&stated));
        let after = format!("{:?}", (&store.account.vdm_dashboard_attributes, &store.configuration_sets));
        assert_eq!(
            tracking,
            EngagementTracking {
                open: false,
                click: false
            },
            "case {case:?}: expected the override to decide the messages' tracking, got \
             {tracking:?}"
        );
        assert_eq!(
            after, before,
            "case {case:?}: expected the account's and the set's own settings to be left exactly \
             as they were, got {after}"
        );
    }
}
