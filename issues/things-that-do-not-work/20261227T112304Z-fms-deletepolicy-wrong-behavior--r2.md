Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: f8e009abcfc36b07031a901e1ea37f33d29934b1

# DeletePolicy's module doc claims the cleanup takes the Shield Advanced attack log with the policy, which its own state helper and a passing test both forbid

_Filed: 2026-12-27T11:23:04Z_
_Operation: DeletePolicy | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f8e009abcfc36b07031a901e1ea37f33d29934b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The DeletePolicy handler's module doc tells a reader that DeleteAllPolicyResources governs two kinds of record this store holds for the policy: the recorded violations AND 'the attacks recorded against the resources it protects', and that both are 'taken with it only when the cleanup is asked for'.

That is not what the operation does, and not what the crate intends. This store holds no attack log at all - GetProtectionStatus reads the Shield Advanced crate's store through the shared engine (crate::state::shield_attacks) and nothing is copied here - so ComAmazonawsFmsAwsfms20180101State::delete_policy removes only policy_violations and documents in so many words that the attacks are NOT such an object and that 'deleting a Firewall Manager policy removes nothing from it'. A test in this same crate asserts exactly that invariant for DeleteAllPolicyResources=true.

The defect is therefore the handler doc, not the code: the operation's own file states a cleanup rule that the state helper it names in the very next sentence ('[delete_policy] is both halves') contradicts, and that the crate's tests pin the other way. A maintainer reading delete_policy.rs is told the Shield log is cleaned up; a maintainer reading state.rs is told it must never be. The quoted test decides which side must change: the stale clause in the handler doc must be corrected to say the attack log belongs to Shield Advanced and is untouched by any Firewall Manager delete. No response and no test changes.

## Evidence

The handler doc, services/service-com-amazonaws-fms-awsfms-20180101/src/ops/delete_policy.rs:26-34:

    //! `DeleteAllPolicyResources` selects what becomes of the objects Firewall
    //! Manager holds BECAUSE of the policy, as opposed to the policy itself: the
    //! policy record and its tag-index entry go on every delete, and the policy's
    //! own protections - in this store, the violations an evaluation of this policy
    //! recorded and the attacks recorded against the resources it protects - are
    //! taken with it only when the cleanup is asked for, and otherwise left in
    //! place. [`crate::state::ComAmazonawsFmsAwsfms20180101State::delete_policy`] is
    //! both halves, so no other reader of the store can disagree about which of them
    //! a given delete did.

The helper it names, services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:2501-2506:

    /// The DDoS attacks Shield Advanced detected against the resources this
    /// policy protected are NOT such an object: that log belongs to Shield
    /// Advanced, which `GetProtectionStatus` only reports from
    /// ([`shield_attacks`]), so deleting a Firewall Manager policy removes
    /// nothing from it - a reader of the owning service must see the same log
    /// after the delete as before.

and its body, src/state.rs:2516-2523 - the cleanup touches policy_violations and nothing else:

        let removed = self.policies.remove(policy_id)?;
        self.refresh_tag_index(&removed.policy_arn);
        if delete_all_resources {
            self.policy_violations
                .retain(|_, violation| violation.policy_id != policy_id);
        }

There is no attack field in this crate's state to delete from: src/state/shield_attack_log.rs:9-15 - 'the page that operation serves is READ from Shield Advanced's store through the one shared engine ([`shield_attacks`]) ... and never a second copy kept here'.

Test coverage pinning the code side (so the doc is the wrong side): tests/all/policy_resource_cleanup.rs:406-415:

        // The attack log belongs to Shield Advanced, which Firewall Manager only
        let logged = logged_attack_ids(&seeded.engine);
        ...
            "case {name:?}: with DeleteAllPolicyResources={:?} the owning service's attack log \
             must still hold its {} attacks, got {logged:?}",

The same suite's module doc, tests/all/policy_resource_cleanup.rs:19-24, states the rule the handler doc breaks: 'The DDoS attacks Shield ... are NOT such an object: that log belongs to Shield'.

## Steps to Reproduce

1. Open services/service-com-amazonaws-fms-awsfms-20180101/src/ops/delete_policy.rs and read the module doc at lines 26-34: it lists 'the attacks recorded against the resources it protects' among the objects 'in this store' that a DeleteAllPolicyResources cleanup takes with the policy.
2. Open src/state.rs:2501-2506 and read the doc of the helper that doc names: the attacks 'are NOT such an object ... deleting a Firewall Manager policy removes nothing from it'.
3. Read the helper's body at src/state.rs:2516-2523: the delete_all_resources branch retains only policy_violations; the crate's state struct holds no attack log at all (src/state/shield_attack_log.rs:9-15).
4. Read tests/all/policy_resource_cleanup.rs:406-415, which asserts that after a delete with DeleteAllPolicyResources=true the owning service's attack log still holds every seeded attack - the behaviour the handler doc denies.
5. Correct the clause in delete_policy.rs:29-31 so the handler doc matches the rule state.rs states and the test pins.
