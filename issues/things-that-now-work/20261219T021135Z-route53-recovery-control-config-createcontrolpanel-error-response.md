Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: a556869ddbb84e9286fa217a84b23640f52699bb

# Creates skip the ARN KIND gate their own sibling applies to a referenced cluster, so a wrong-kind ARN is reported as an absent resource

_Filed: 2026-12-19T02:11:35Z_
_Operation: CreateControlPanel | Class: error-response_

> _Note: this issue was identified against the code base at commit `a556869ddbb84e9286fa217a84b23640f52699bb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` states one rule for a caller-supplied ARN whose resource path names a KIND the operation cannot act on: it is refused as malformed INPUT (`Malformed Arn <arn>`) and NEVER as an absent resource, because "absent" is a statement about what the account holds and such an ARN could not name the resource however the account looks. The crate also enumerates the only operations that omit that kind stage: "the tagging surface and the resource-policy read".

The three creates that reference exactly one kind of parent break both halves. `CreateControlPanel` (ClusterArn -> a cluster), `CreateRoutingControl` (ClusterArn -> a cluster, ControlPanelArn -> a control panel) and `CreateSafetyRule` (ControlPanelArn -> a control panel, plus each referenced routing control) all call the kind-less `read_resource_arn`, so an ARN whose path names another kind of this service's resources falls through to the store lookup and is answered with `does_not_exist_message(...)` -- "Cluster <control-panel ARN> does not exist." -- i.e. exactly the absent-resource statement the rule reserves for a well-formed ARN of the right kind.

`ListControlPanels` is the proof that this is an inconsistency and not the creates' own convention: its `ClusterArn` is an optional SCOPING reference, not an addressed resource, and it applies `read_resource_arn_naming(..., &[ResourceKind::Cluster])` with the comment "this list is scoped by a cluster, so an ARN naming anything else is malformed input". Two handlers in this crate take a referencing `ClusterArn` and answer a wrong-kind ARN with two different sentences.

## Evidence

Rule stated by the crate, services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs:1411-1416:
```
/// The stage between [`read_arn_format`] and the lookup, for an operation that addresses a
/// resource of a particular KIND: an ARN whose resource path names another kind of resource
/// — or no resource of this service at all — addresses nothing such an operation could act
/// on however the account's state looks, so it is refused as malformed INPUT
/// ([`malformed_arn_message`], `ValidationException`/400) rather than as an absent
/// resource.
```
and the exhaustive list of who omits it, state.rs:1420-1424:
```
/// An operation that addresses a resource of ANY kind this service holds — the tagging
/// surface and the resource-policy read, whose `ResourceArn` is documented as "the resource
/// that's tagged" rather than as one kind of resource — names no kind here: it resolves the
/// ARN whatever path it carries, so an ARN that resolves to nothing is the not-found it has
/// always been ([`read_resource_arn`]).
```

The side that applies the gate for a REFERENCING ClusterArn -- src/ops/list_control_panels.rs:158-174:
```
        // The ARN gate this service's ARN-addressed operations share, for the cluster this
        // list is scoped to when the request names one: the value's FORM, the KIND of
        // resource it names — this list is scoped by a cluster, so an ARN naming anything
        // else is malformed input — then whose account it names ...
        if let Some(cluster_arn) = input.cluster_arn.as_deref() {
            crate::state::read_resource_arn_naming(
                Self::NAME,
                cluster_arn,
                &[crate::state::ResourceKind::Cluster],
            )
```

The side that skips it -- src/ops/create_control_panel.rs:176:
```
        crate::state::read_resource_arn(Self::NAME, &input.cluster_arn).map_err(|refused| {
```
and then answers the absent-resource sentence for whatever path the ARN carried, src/ops/create_control_panel.rs:244-253:
```
        if !guard.clusters.contains_key(&input.cluster_arn) {
            return Err(CreateControlPanelErrorModeled::ValidationException(
                ValidationException {
                    message: crate::state::does_not_exist_message(
                        crate::state::CLUSTER_RESOURCE,
                        &input.cluster_arn,
                    ),
```
The same skip in the two siblings: src/ops/create_routing_control.rs:179 (`read_resource_arn(Self::NAME, &input.cluster_arn)`) and :186 (`read_resource_arn(Self::NAME, control_panel_arn)`); src/ops/create_safety_rule.rs:265-268 (`read_resource_arn(Self::NAME, &panel_arn)` and the loop over `controls.referenced()`).

The sentence the rule reserves for an absent resource, state.rs:1530-1537:
```
/// The `ValidationException$Message` for a create request that names a resource it would
/// attach to and that this service does not hold.
...
pub fn does_not_exist_message(resource: &str, arn: &str) -> String {
    format!("{resource} {arn} does not exist.")
```

Test coverage: tests/all/rejection_error_classes.rs:1193-1208 pins the creates only for an unstored but RIGHT-kind cluster ARN ("A create only REFERENCES the parent it attaches to, so an unstored parent is still the input refusal that names the kind of resource and the ARN the request sent"), and tests/all/rejection_error_classes.rs:1285-1398 pins the `Malformed Arn ` sentence for wrong-kind ARNs only on the ARN-addressed operations. No test pins a create's answer to a wrong-KIND parent ARN, so nothing justifies the divergence.

## Steps to Reproduce

1. CreateCluster {"ClusterName": "kind-gate"} -> note the returned Cluster.ClusterArn.
2. CreateControlPanel {"ClusterArn": <cluster arn>, "ControlPanelName": "p1"} -> note the returned ControlPanel.ControlPanelArn (an `...:controlpanel/<id>` ARN, a kind that can never be a cluster).
3. CreateControlPanel {"ClusterArn": <panel arn>, "ControlPanelName": "p2"} -> 400 ValidationException with message "Cluster arn:aws:route53-recovery-control::<acct>:controlpanel/<id> does not exist.", an absent-resource statement about an ARN whose path names a control panel.
4. GET /controlpanels?ClusterArn=<same panel arn> (ListControlPanels) -> 400 ValidationException with message "Malformed Arn arn:aws:route53-recovery-control::<acct>:controlpanel/<id>" -- the same crate, the same referencing ClusterArn, the other sentence.
5. Repeat step 3 against CreateRoutingControl (ControlPanelArn = <cluster arn>) and CreateSafetyRule (AssertionRule.ControlPanelArn = <cluster arn>) for the same divergence on their referenced parents.
