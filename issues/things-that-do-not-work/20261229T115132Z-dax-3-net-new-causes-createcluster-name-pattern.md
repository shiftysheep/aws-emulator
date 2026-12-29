Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dax.create-cluster-name-pattern-rejected dax.untag-response-and-deleting-cluster-describe dax.update-parameter-group-below-allowed-range-rejected
Issue-Shape-Id: com.amazonaws.dax#AmazonDAXV3
Issue-Key: dax.create-cluster-name-pattern-rejected|run#9|AssertionError|assert got == ("InvalidParameterValueException", _BAD_NAME), f"name {bad!r} was refused with {got!r}"
Issue-Key: dax.untag-response-and-deleting-cluster-describe|run#21|AssertionError|assert answered == remaining, f"UntagResource of stage and tier answered Tags {answered!r}"
Issue-Key: dax.update-parameter-group-below-allowed-range-rejected|run#13|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.dax#AmazonDAXV3
Issue-Trace-Services: com.amazonaws.dax#AmazonDAXV3
Issue-Commit: ae475343895a926b23f24f09b61ff58c4df3f742

# dax: 3 net-new causes — CreateCluster name-pattern refusal message, UntagResource returns removed tags instead of remaining, UpdateParameterGroup out-of-range message

> _Note: this issue was identified against the code base at commit `ae475343895a926b23f24f09b61ff58c4df3f742`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Three independent net-new defects in the DAX emulator, all in operations the emulator does answer (23/26 dax checks pass). Each must be closed before this issue is submitted.

Cause 1 of 3: CreateCluster refuses an illegal ClusterName with the wrong error message.
  Failing check: dax.create-cluster-name-pattern-rejected
  AWS: Smithy: CreateCluster.ClusterName (String, required); modeled error InvalidParameterValueException (client, httpError 400, awsQueryError code InvalidParameterValue). The model does not state the identifier rule, so the message is recorded behavior: for ANY name that breaks the identifier rule — begins with a non-letter, ends with a hyphen, or contains two consecutive hyphens — AWS answers HTTP 400, code InvalidParameterValueException, with the single fixed message "Cluster ID specified is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens." This message is entirely fixed text: it has NO variable parts and in particular does not echo the offending name.
  Emulator: the code is right (InvalidParameterValueException) but the message is a different, narrower text: "ClusterName must begin with a letter" — a per-rule message rather than AWS's one identifier-rule message. The check asserts the full AWS text and fails on the first bad name ('7sim2real<tail>'); the two other rejection classes in the same check (trailing hyphen, double hyphen) are the same cause and are reached once the first is fixed.
  Why: a client that matches on the refusal text (or surfaces it to an operator) to distinguish a naming violation from another InvalidParameterValueException — e.g. the role-not-yet-assumable refusal the same operation produces — sees an unrecognised string, and cannot learn from the message which of the three identifier rules it may have broken.
  Fix: the ClusterName validation on the CreateCluster handler — emit AWS's single identifier message for all three violation classes instead of a per-rule sentence.

Cause 2 of 3: UntagResource answers with the tags it removed instead of the tags still attached.
  Failing check: dax.untag-response-and-deleting-cluster-describe
  AWS: Smithy: UntagResource output member Tags (TagList); its documentation reads "The tag keys that have been removed from the cluster.", but the recorded behavior is the opposite and is what a client sees: the response lists the tags STILL attached to the resource after the removal, as full Key/Value pairs, and matches a ListTags read taken straight after. Where the model's prose and the recording disagree, the recording is the requirement.
  Emulator: UntagResource(ResourceName=<cluster arn>, TagKeys=["stage","tier"]) on a cluster tagged sim2real/stage/owner/tier answered Tags {'stage': 'alpha', 'tier': 'gold'} — exactly the removed pairs — where AWS answers the remaining pairs (here sim2real and owner). The emulator's own ListTags read afterwards is correct, so only the UntagResource response body diverges.
  Why: a client that refreshes its cached tag set from the UntagResource response (the documented reason that member exists) ends up with precisely the tags that no longer exist and loses the ones that do; code that treats an empty Tags list as "nothing left" inverts its meaning.
  Fix: the UntagResource handler's response construction in services/service-com-amazonaws-dax-amazondaxv3/src/ops/untag_resource.rs — return the resource's post-removal tag set, not the removed entries.

Cause 3 of 3: UpdateParameterGroup's out-of-range refusal message does not match AWS's wording.
  Failing check: dax.update-parameter-group-below-allowed-range-rejected
  AWS: Smithy: UpdateParameterGroup.ParameterNameValues (required); modeled error InvalidParameterValueException (client, httpError 400, code InvalidParameterValue). The message is recorded behavior: a parameter value outside the AllowedValues range DescribeParameters publishes for that parameter is refused with HTTP 400 and message "value:<value> is outside of range:<allowedValues>". Fixed text: "value:", " is outside of range:". Variable parts: <value> is the rejected ParameterValue from the request, <allowedValues> is that parameter's AllowedValues string exactly as DescribeParameters reports it.
  Emulator: the same request answered code InvalidParameterValueException with message "Invalid value for parameter record-ttl-millis: -1 is outside the allowed values 0-" — different fixed text, a different field order, and it names the parameter, which AWS's message does not. (record-ttl-millis = -1, one below the published lower bound, is only the example; the template applies to any parameter and any out-of-range value.)
  Why: a client matching the refusal text to tell an out-of-range value apart from another InvalidParameterValueException on the same call, or parsing the allowed range back out of the message to retry at the bound, fails against the emulator.
  Fix: the range validation on the UpdateParameterGroup handler in services/service-com-amazonaws-dax-amazondaxv3/src/ops/update_parameter_group.rs — format the refusal as AWS does.

Traces: dax.create-cluster-name-pattern-rejected (cause 1), dax.untag-response-and-deleting-cluster-describe (cause 2), dax.update-parameter-group-below-allowed-range-rejected (cause 3).

## Evidence
Cause 1 — dax.create-cluster-name-pattern-rejected:
  expected: ('InvalidParameterValueException', 'Cluster ID specified is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens.')
  actual:   ('InvalidParameterValueException', 'ClusterName must begin with a letter')
  AssertionError: name '7sim2real1e873be3' was refused with ('InvalidParameterValueException', 'ClusterName must begin with a letter')

Cause 2 — dax.untag-response-and-deleting-cluster-describe:
  expected UntagResource(TagKeys=[stage,tier]).Tags == the tags still attached, i.e. {'sim2real': <check>, 'owner': 'cache-team'}
  actual:   {'stage': 'alpha', 'tier': 'gold'} (the removed pairs)
  AssertionError: UntagResource of stage and tier answered Tags {'stage': 'alpha', 'tier': 'gold'}

Cause 3 — dax.update-parameter-group-below-allowed-range-rejected:
  expected: ('InvalidParameterValueException', 'value:<rejected value> is outside of range:<AllowedValues>')
  actual:   ('InvalidParameterValueException', 'Invalid value for parameter record-ttl-millis: -1 is outside the allowed values 0-')
  AssertionError: UpdateParameterGroup with record-ttl-millis=-1 answered ('InvalidParameterValueException', 'Invalid value for parameter record-ttl-millis: -1 is outside the allowed values 0-')

Status code and error code match AWS in all three; what diverges is the message text (causes 1 and 3) and the response body content (cause 2).

## Steps to Reproduce
Cause 1: create an IAM role DAX can assume and a DAX subnet group, then call CreateCluster with NodeType=dax.t3.small, ReplicationFactor=1 and a ClusterName that breaks the identifier rule — one beginning with a digit ('7abc'), one ending with a hyphen ('abc-'), one with two consecutive hyphens ('ab--c'). Each is refused with InvalidParameterValueException; compare the Message to AWS's identifier message.

Cause 2: CreateCluster a one-node cluster with Tags sim2real/stage/owner/tier, wait for Status 'available', then call UntagResource(ResourceName=<ClusterArn>, TagKeys=['stage','tier']) and inspect the response's Tags member: it should list the two remaining tags (sim2real, owner), matching a ListTags on the same ARN.

Cause 3: CreateParameterGroup a new group, read record-ttl-millis via DescribeParameters to get its AllowedValues ('0-') and lower bound, then call UpdateParameterGroup with ParameterNameValues=[{ParameterName: 'record-ttl-millis', ParameterValue: '-1'}] (one below the bound) and compare the refusal Message to 'value:-1 is outside of range:0-'.
