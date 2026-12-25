// SPDX-License-Identifier: CC0-1.0

//! The INLINE `Subscription` list of an `AWS::SNS::Topic`: what a deployment does when a
//! revision of the template names other endpoints than the one in force.
//!
//! One file of [`super`]'s Amazon SNS arms, beside that type's create, in-place update and
//! delete, because it is a concern of its own: each entry of the list is a SUBSCRIPTION of
//! Amazon SNS's own — `Subscribe` makes one and `Unsubscribe` takes it off, both addressed by
//! the subscription ARN that service mints — while the record CloudFormation keeps for this
//! resource carries the topic's ARN and nothing about the subscriptions on it.
//!
//! The rule: `Subscription` is a MUTABLE property of the type, so a declaration that changes
//! its entries is deployed in place — the endpoints the new revision adds are subscribed to the
//! topic, the ones it no longer names are unsubscribed, and the entries both revisions name are
//! left exactly as they are. The identifiers the removals need are read back off the topic
//! itself (`ListSubscriptionsByTopic` reports every subscription of a topic with its protocol,
//! its endpoint and its own ARN), so the subscriber this deployment takes off is the one Amazon
//! SNS really holds rather than one the stack's record guessed at.

use super::*;

/// One entry of an inline `Subscription` list, as [`declared_subscriptions`] reads it: the
/// members `Subscribe` takes, each under the name both sides spell it with.
type DeclaredEntry = Vec<(String, String)>;

/// Entries selected OUT of one revision's list — the ones it adds, or the ones it dropped.
type SelectedEntries<'a> = Vec<&'a DeclaredEntry>;

/// The Amazon SNS call that reports the subscriptions of ONE topic, which is where the ARN of
/// a subscription a deployment has to remove is read from.
const SNS_LIST_SUBSCRIPTIONS_BY_TOPIC: &str = "ListSubscriptionsByTopic";

/// The Amazon SNS call that takes a subscription off its topic.
const SNS_UNSUBSCRIBE: &str = "Unsubscribe";

/// The Amazon SNS call that puts a subscriber on a topic.
const SNS_SUBSCRIBE: &str = "Subscribe";

/// How many pages of a topic's subscriptions one reconciliation reads: that listing is
/// `@paginated` ("each call returns a limited list of subscriptions, up to 100"), and a walk
/// over a service's pages is bounded so no answer can keep this deployment reading for ever.
const MAX_SUBSCRIPTION_PAGES: usize = 1_000;

/// Bring the subscriptions of the topic `topic_arn` names to the ones the new revision of the
/// declaration states.
///
/// `held` and `wanted` are the two revisions' `Subscription` entries as
/// [`declared_subscriptions`] reads them — each entry the `Protocol` and `Endpoint` members
/// `Subscribe` takes. They are compared as MULTISETS of those members, which is what makes an
/// entry the declaration merely MOVED in the list no change at all: one entry of `held` is
/// matched against one entry of `wanted`, so a list naming the same endpoint twice keeps two
/// subscriptions.
///
/// The endpoints `wanted` adds are subscribed FIRST, so a refusal of one of them leaves the
/// topic with the subscribers it had rather than with none, and the refusal fails the resource.
pub(crate) async fn reconcile_inline_subscriptions(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    topic_arn: &str,
    held: &[DeclaredEntry],
    wanted: &[DeclaredEntry],
) -> Result<(), Refusal> {
    let (added, removed) = added_and_removed(held, wanted);
    for entry in added {
        let mut parameters = vec![("TopicArn".to_string(), topic_arn.to_string())];
        parameters.extend(entry.iter().cloned());
        call_query(
            ctx,
            SNS_SIGNING_NAME,
            region,
            SNS_API_VERSION,
            SNS_SUBSCRIBE,
            &parameters,
        )
        .await?;
    }
    if removed.is_empty() {
        return Ok(());
    }
    let mut listed = topic_subscriptions(ctx, region, topic_arn).await?;
    for entry in removed {
        // The subscription this entry declared, as Amazon SNS holds it. One listed
        // subscription answers for one entry — it is taken out of the set here — so a list that
        // named one endpoint twice and now names it once leaves the other subscription alone.
        //
        // An entry the listing holds NO subscription for is already in the state the removal
        // asks for: SNS does not deliver to that endpoint, so there is nothing to unsubscribe —
        // the same reading [`unsubscribe`] gives that service's own not-found answer.
        let Some(index) = listed
            .iter()
            .position(|subscription| subscription.was_declared_as(entry))
        else {
            continue;
        };
        let subscription = listed.remove(index);
        // A subscription whose subscriber has still to confirm is reported under the `pending
        // confirmation` sentinel instead of an ARN, and nothing addresses a subscription by a
        // sentinel: there is no `Unsubscribe` to make for one, and it delivers nothing meanwhile.
        let Some(arn) = subscription.addressable_arn() else {
            continue;
        };
        call_query(
            ctx,
            SNS_SIGNING_NAME,
            region,
            SNS_API_VERSION,
            SNS_UNSUBSCRIBE,
            &[("SubscriptionArn".to_string(), arn.to_string())],
        )
        .await?;
    }
    Ok(())
}

/// The entries one revision of a `Subscription` list ADDS and the ones it no longer names,
/// compared as MULTISETS of the members `Subscribe` takes.
///
/// One entry of `held` is matched against one entry of `wanted`, so an entry the declaration
/// merely MOVED in the list is neither added nor removed, while a list that names the same
/// endpoint twice and now names it once removes exactly one of the two. Pure, so the rule can
/// be stated about the lists alone.
fn added_and_removed<'a>(
    held: &'a [DeclaredEntry],
    wanted: &'a [DeclaredEntry],
) -> (SelectedEntries<'a>, SelectedEntries<'a>) {
    let mut added: SelectedEntries<'a> = wanted.iter().collect();
    let mut removed: SelectedEntries<'a> = Vec::new();
    for entry in held {
        match added.iter().position(|kept| *kept == entry) {
            Some(index) => {
                added.remove(index);
            }
            None => removed.push(entry),
        }
    }
    (added, removed)
}

/// One subscription of a topic as `ListSubscriptionsByTopic` reports it: what it delivers and
/// where, and what that listing carries in the place of its ARN.
struct ListedSubscription {
    protocol: String,
    endpoint: String,
    /// What the listing reported as the subscription's ARN, which is the `pending confirmation`
    /// sentinel for a subscriber that has still to confirm
    /// ([`Self::addressable_arn`] is the reading of it).
    arn: String,
}

impl ListedSubscription {
    /// The ARN that addresses this subscription, or `None` where the listing carries no ARN for
    /// it at all.
    ///
    /// Amazon SNS reports a subscription whose subscriber has still to confirm under a SENTINEL
    /// rather than an ARN, and nothing addresses a subscription by a sentinel. Read as "is it an
    /// ARN", so any other value that is no ARN is treated the same way rather than sent to that
    /// service as one.
    fn addressable_arn(&self) -> Option<&str> {
        self.arn
            .starts_with(crate::state::template::ARN_PREFIX)
            .then_some(self.arn.as_str())
    }

    /// Whether this is the subscription one `Subscription` entry of a template declared: the
    /// protocol and the endpoint the entry states are the ones it delivers over and to.
    ///
    /// Each member is compared as the DECLARATION writes it, which is how every other arm of
    /// this crate compares a declared value with the one the owning service reports. An entry
    /// that states neither member matches nothing: it declared no subscription for Amazon SNS
    /// to have made.
    fn was_declared_as(&self, entry: &[(String, String)]) -> bool {
        !entry.is_empty()
            && entry.iter().all(|(member, value)| match member.as_str() {
                "Protocol" => &self.protocol == value,
                "Endpoint" => &self.endpoint == value,
                _ => false,
            })
    }
}

/// Every subscription Amazon SNS holds on the topic `topic_arn` names, as that service reports
/// it.
///
/// Reported as it stands, the subscriptions still awaiting confirmation included: which of them
/// a deployment can address is [`ListedSubscription::addressable_arn`]'s reading, and a
/// subscription left out here would read as one SNS does not hold at all.
async fn topic_subscriptions(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    topic_arn: &str,
) -> Result<Vec<ListedSubscription>, Refusal> {
    let mut subscriptions: Vec<ListedSubscription> = Vec::new();
    let mut next_token: Option<String> = None;
    for _ in 0..MAX_SUBSCRIPTION_PAGES {
        let mut parameters = vec![("TopicArn".to_string(), topic_arn.to_string())];
        if let Some(token) = &next_token {
            parameters.push(("NextToken".to_string(), token.clone()));
        }
        let answered = call_query(
            ctx,
            SNS_SIGNING_NAME,
            region,
            SNS_API_VERSION,
            SNS_LIST_SUBSCRIPTIONS_BY_TOPIC,
            &parameters,
        )
        .await?;
        for reported in xml_member_structures(&answered, "Subscriptions") {
            let member = |name: &str| {
                reported
                    .get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            subscriptions.push(ListedSubscription {
                protocol: member("Protocol"),
                endpoint: member("Endpoint"),
                arn: member("SubscriptionArn"),
            });
        }
        next_token = xml_element(&answered, "NextToken").filter(|token| !token.is_empty());
        if next_token.is_none() {
            break;
        }
    }
    Ok(subscriptions)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `Subscription` entry as [`declared_subscriptions`] reads it.
    fn entry(protocol: &str, endpoint: &str) -> DeclaredEntry {
        vec![
            ("Protocol".to_string(), protocol.to_string()),
            ("Endpoint".to_string(), endpoint.to_string()),
        ]
    }

    /// The endpoints a set of entries names, for comparing a result.
    fn endpoints(entries: &[&DeclaredEntry]) -> Vec<String> {
        entries
            .iter()
            .filter_map(|entry| {
                entry
                    .iter()
                    .find(|(member, _)| member == "Endpoint")
                    .map(|(_, endpoint)| endpoint.clone())
            })
            .collect()
    }

    /// One row of the table below: the two revisions of a list, and what moving from one to the
    /// other subscribes and unsubscribes.
    struct Move {
        case: &'static str,
        held: Vec<DeclaredEntry>,
        wanted: Vec<DeclaredEntry>,
        adds: Vec<&'static str>,
        removes: Vec<&'static str>,
    }

    /// RULE: a revision of a topic's inline `Subscription` list adds the entries it names that
    /// the revision in force did not, and removes the ones it no longer names — the two lists
    /// compared as multisets of the members `Subscribe` takes, so an entry merely moved in the
    /// list is neither.
    ///
    /// The rows span what the rule generalises over: one entry exchanged for another, an entry
    /// added, an entry removed, the same entries in another order, a list emptied, a list filled
    /// from empty, a repeated entry partly removed, and an entry whose PROTOCOL alone moved.
    #[test]
    fn a_revision_adds_what_it_names_and_removes_what_it_dropped() {
        let (a, b) = ("arn:aws:sqs:us-east-1:000000000000:a", "arn:aws:sqs:us-east-1:000000000000:b");
        let rows: Vec<Move> = vec![
            Move {
                case: "one endpoint for another",
                held: vec![entry("sqs", a)],
                wanted: vec![entry("sqs", b)],
                adds: vec![b],
                removes: vec![a],
            },
            Move {
                case: "an endpoint added",
                held: vec![entry("sqs", a)],
                wanted: vec![entry("sqs", a), entry("sqs", b)],
                adds: vec![b],
                removes: vec![],
            },
            Move {
                case: "an endpoint removed",
                held: vec![entry("sqs", a), entry("sqs", b)],
                wanted: vec![entry("sqs", b)],
                adds: vec![],
                removes: vec![a],
            },
            Move {
                case: "the same endpoints in another order",
                held: vec![entry("sqs", a), entry("sqs", b)],
                wanted: vec![entry("sqs", b), entry("sqs", a)],
                adds: vec![],
                removes: vec![],
            },
            Move {
                case: "the list emptied",
                held: vec![entry("sqs", a)],
                wanted: vec![],
                adds: vec![],
                removes: vec![a],
            },
            Move {
                case: "a list filled from empty",
                held: vec![],
                wanted: vec![entry("sqs", a)],
                adds: vec![a],
                removes: vec![],
            },
            Move {
                case: "one of two identical entries removed",
                held: vec![entry("sqs", a), entry("sqs", a)],
                wanted: vec![entry("sqs", a)],
                adds: vec![],
                removes: vec![a],
            },
            Move {
                case: "the protocol of an entry moved",
                held: vec![entry("sqs", a)],
                wanted: vec![entry("https", a)],
                adds: vec![a],
                removes: vec![a],
            },
        ];
        for Move {
            case,
            held,
            wanted,
            adds,
            removes,
        } in &rows
        {
            let (added, removed) = added_and_removed(held, wanted);
            assert_eq!(
                endpoints(&added),
                *adds,
                "case {case:?}: expected the endpoints {adds:?} to be subscribed, got {:?}",
                endpoints(&added)
            );
            assert_eq!(
                endpoints(&removed),
                *removes,
                "case {case:?}: expected the endpoints {removes:?} to be unsubscribed, got {:?}",
                endpoints(&removed)
            );
        }
    }

    /// RULE: a listed subscription answers for one declared entry where the protocol and the
    /// endpoint the entry states are the ones it delivers over and to.
    ///
    /// The rows span what the rule generalises over: a match, each member differing on its own,
    /// an entry stating only one member, and an entry stating none.
    #[test]
    fn a_listed_subscription_answers_for_the_entry_that_declared_it() {
        let listed = ListedSubscription {
            protocol: "sqs".to_string(),
            endpoint: "arn:aws:sqs:us-east-1:000000000000:a".to_string(),
            arn: "arn:aws:sns:us-east-1:000000000000:a-topic:an-id".to_string(),
        };
        // (case, the entry, whether the listed subscription is the one it declared).
        let rows: &[(&str, DeclaredEntry, bool)] = &[
            (
                "the entry that declared it",
                entry("sqs", "arn:aws:sqs:us-east-1:000000000000:a"),
                true,
            ),
            (
                "another endpoint over the same protocol",
                entry("sqs", "arn:aws:sqs:us-east-1:000000000000:b"),
                false,
            ),
            (
                "the same endpoint over another protocol",
                entry("https", "arn:aws:sqs:us-east-1:000000000000:a"),
                false,
            ),
            (
                "an entry stating the endpoint alone",
                vec![(
                    "Endpoint".to_string(),
                    "arn:aws:sqs:us-east-1:000000000000:a".to_string(),
                )],
                true,
            ),
            ("an entry stating nothing at all", Vec::new(), false),
        ];
        for (case, entry, declared_it) in rows {
            let actual = listed.was_declared_as(entry);
            assert_eq!(
                actual, *declared_it,
                "case {case:?}: expected declared-it={declared_it}, got {actual}"
            );
        }
    }

    /// RULE: a subscription is addressable by the ARN its listing carries, and by nothing else —
    /// the sentinel Amazon SNS reports for a subscriber that has still to confirm addresses
    /// nothing.
    ///
    /// The rows span what the rule generalises over: a minted ARN, the sentinel that listing
    /// carries, the sentinel `Subscribe` words instead, and no value at all.
    #[test]
    fn only_an_arn_addresses_a_listed_subscription() {
        // (case, what the listing carried in the ARN's place, the ARN it addresses).
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "the ARN Amazon SNS minted for the subscription",
                "arn:aws:sns:us-east-1:000000000000:a-topic:an-id",
                Some("arn:aws:sns:us-east-1:000000000000:a-topic:an-id"),
            ),
            (
                "the sentinel a listing carries for a subscriber that has still to confirm",
                "PendingConfirmation",
                None,
            ),
            (
                "the sentinel the subscribe answers in its place",
                "pending confirmation",
                None,
            ),
            ("no value at all", "", None),
        ];
        for (case, reported, addressed) in rows {
            let listed = ListedSubscription {
                protocol: "email".to_string(),
                endpoint: "someone@example.com".to_string(),
                arn: (*reported).to_string(),
            };
            let actual = listed.addressable_arn();
            assert_eq!(
                actual, *addressed,
                "case {case:?}: expected {addressed:?} to address it, got {actual:?}"
            );
        }
    }
}
