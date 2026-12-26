Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 222f654cb267f6ee7bee2602815d7f2a3b57a2ef

# The deletion-window write table says it covers "the two tagging calls in both ARN forms" but holds the tag REMOVAL in only one form, leaving UntagResource's resource-inside-the-instance path unexercised

_Filed: 2026-12-26T06:32:08Z_
_Operation: UntagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `222f654cb267f6ee7bee2602815d7f2a3b57a2ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/deletion_window_writes.rs` is the suite that pins this crate's single rule for the `Deleting` window: every write addressed to an instance whose deletion was accepted is refused `ValidationException` and touches nothing. Its `writes()` table documents its own contents, and claims it holds "the two tagging calls in both ARN forms" — `TagResource` and `UntagResource`, each against an instance ARN and against an ARN naming a resource inside the instance.

The table does not. `TagResource` appears in both forms ("a tag write on the instance", "a tag write on a resource inside the instance"), but `UntagResource` appears only once, as "a tag removal on the instance". There is no removal row against a resource-inside-the-instance ARN, so the table holds thirteen rows where its own census describes fourteen.

The missing form is a distinct code path: `untag_resource.rs` reaches the state gate through `arn_instance_mutation_refusal`, which for an instance ARN takes the `TaggedResource::Instance` arm and for a namespace/dataset/flow ARN takes the other arm and resolves the instance out of the resource's key. Only the first arm is exercised for the removal, although the suite's own doc says both are.

## Evidence

The census, services/service-com-amazonaws-supplychain-galaxypublicapigateway/tests/all/deletion_window_writes.rs:385-391:
```
/// Every write of this service's instance-scoped surface, addressed to `instance_id`.
///
/// Each one either adds, changes or removes state addressed by the instance: the create, the
/// update and the delete of a namespace, of a dataset and of a flow, the event send, and the
/// two tagging calls in both ARN forms. Ordered so that the control case — the same rows
/// against an `Active` instance — can run them one after another: a row's delete follows the
/// create of what it removes.
```

The table it documents — both forms for the write, deletion_window_writes.rs:463-474:
```
        Write {
            case: "a tag write on the instance",
            method: "POST",
            path: tags_path(&instance_arn(instance_id)),
            body: Some(json!({ "tags": { TAG_KEY: WINDOW_TAG } })),
        },
        Write {
            case: "a tag write on a resource inside the instance",
            method: "POST",
            path: tags_path(&namespace_arn(instance_id, SEEDED_NAMESPACE)),
            body: Some(json!({ "tags": { TAG_KEY: WINDOW_TAG } })),
        },
```
and one form only for the removal, deletion_window_writes.rs:475-480 — the last row of the table:
```
        Write {
            case: "a tag removal on the instance",
            method: "DELETE",
            path: format!("{}?tagKeys={TAG_KEY}", tags_path(&instance_arn(instance_id))),
            body: None,
        },
    ]
}
```

The path left unexercised — src/ops/untag_resource.rs:210-220 reaches the gate for every ARN form:
```
        if let Some(message) = crate::service::instance_authorization::arn_instance_mutation_refusal(
            &store,
            input.resource_arn.as_str(),
        ) {
            return Err(UntagResourceErrorModeled::ValidationException(
```
and that helper branches on the ARN kind — src/service/instance_authorization.rs:224-229:
```
    let instance_id = match crate::state::tagged_resource(resource_arn)? {
        crate::state::TaggedResource::Instance(instance_id) => instance_id,
        crate::state::TaggedResource::Namespace((instance_id, _))
        | crate::state::TaggedResource::Dataset((instance_id, _, _))
        | crate::state::TaggedResource::Flow((instance_id, _)) => instance_id,
    };
```

## Steps to Reproduce

1. Open services/service-com-amazonaws-supplychain-galaxypublicapigateway/tests/all/deletion_window_writes.rs and read the `writes()` doc at lines 385-391: it says the table holds "the two tagging calls in both ARN forms".
2. Count the tagging rows in the table that follows (lines 463-480): "a tag write on the instance", "a tag write on a resource inside the instance", "a tag removal on the instance" — three, not four.
3. Confirm no fourth tagging row exists: the table ends at line 481 and no row addresses `UntagResource` at `tags_path(&namespace_arn(..))`.
4. Read src/ops/untag_resource.rs:210-220 and src/service/instance_authorization.rs:224-229: the removal reaches `arn_instance_mutation_refusal`, whose resource-inside-the-instance arm is the one the table never drives.
