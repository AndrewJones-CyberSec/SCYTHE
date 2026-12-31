# What Scythe can learn from Blood

This is a source review of [anomalyco/blood at ff0495d](https://github.com/anomalyco/blood/tree/ff0495dc3c1fca622eb82e8f1429506337dc5e13).
The original review studied the source. The [paired measurements](../benchmarks/RESULTS.md)
use the official Blood release and Scythe's independent implementation on
the same host. The [Player experiment](../benchmarks/PLAYER_UNROLL.md)
checks the effect of loop unrolling separately.

## Make an edit cheap

The [compiler map] separates parsing, name resolution, typing, ownership,
queries and code generation. The [ownership query] separates facts callers
depend on from the checked body. An internal edit can change generated code
without forcing all callers through ownership checking again.

For Scythe, give each definition a stable identity and preserve source spans.
Track dependencies as the compiler resolves calls. When a function changes,
distinguish changes to its signature, ownership obligations and implementation.
A change from subtraction to addition may preserve the type signature while
invalidating a caller's test. Check incremental results against a clean build.

The [test cache] reuses eligible passes only when the relevant inputs match.
These include reached code, compiler identity, run settings and applicable
native inputs. Failures do not become cached successes. Initially run all
Scythe tests. Add reuse only with tests for invalidation and an uncached mode.

## Keep costs understandable

The [language guide] describes ordinary borrowed parameters, exclusive
`mut` access and explicit ownership transfer with `move`. The [ownership tests]
include cases where a borrowed argument cannot be consumed. The [README]
also warns of ownership gaps. Scythe should specify allowed aliasing and
mutation before adding complex values. Verify each rule with accepted and
rejected programs before making safety claims.

## Help users repair code

Blood's [fix planner] checks source boundaries and deterministically selects
non-overlapping edits. Its [workflow] supports previewing fixes and running
tests that reach a changed definition. Its [agent instructions] and language
guide explain how to find relevant code and verify changes.

Use one source of diagnostic information for human messages, JSON and Reaper.
The [Scythe plan](../ROADMAP.md) adds isolated candidate verification and
regression tests. These are Scythe design goals. A lint rewrite alone gives
no guarantee that a change preserves intended behavior.

## Interpret timing claims carefully

Blood's README reports about 0.2 seconds to check a one-line change to a
compiler function in a 3.6 million line repository. This measures incremental
checking. The [test benchmarks] distinguish cold builds, cached runs with zero
tests executed and edits that execute a test. The [profiling guide] recommends
interleaving runs on the same machine and checking output parity.

The reported 7 seconds versus 0.81 seconds comparison remains unverified.
Identify the original workload, hardware, flags, cache state and output before
using it as a comparison. No Scythe speed target follows from those figures.

[compiler map]: https://github.com/anomalyco/blood/blob/ff0495dc3c1fca622eb82e8f1429506337dc5e13/compiler/README.md
[ownership query]: https://github.com/anomalyco/blood/blob/ff0495dc3c1fca622eb82e8f1429506337dc5e13/compiler/query/stage/body.blood
[test cache]: https://github.com/anomalyco/blood/blob/ff0495dc3c1fca622eb82e8f1429506337dc5e13/compiler/drive/test_run/verdicts.blood
[language guide]: https://github.com/anomalyco/blood/blob/ff0495dc3c1fca622eb82e8f1429506337dc5e13/skills/blood/SKILL.md
[ownership tests]: https://github.com/anomalyco/blood/blob/ff0495dc3c1fca622eb82e8f1429506337dc5e13/compiler/own/strict_tests.blood
[README]: https://github.com/anomalyco/blood/blob/ff0495dc3c1fca622eb82e8f1429506337dc5e13/README.md
[fix planner]: https://github.com/anomalyco/blood/blob/ff0495dc3c1fca622eb82e8f1429506337dc5e13/compiler/drive/lint/fix_plan.blood
[workflow]: https://github.com/anomalyco/blood/blob/ff0495dc3c1fca622eb82e8f1429506337dc5e13/docs/compiler-workflow.md
[agent instructions]: https://github.com/anomalyco/blood/blob/ff0495dc3c1fca622eb82e8f1429506337dc5e13/AGENTS.md
[test benchmarks]: https://github.com/anomalyco/blood/blob/ff0495dc3c1fca622eb82e8f1429506337dc5e13/bench/blood-test/README.md
[profiling guide]: https://github.com/anomalyco/blood/blob/ff0495dc3c1fca622eb82e8f1429506337dc5e13/docs/guide/perf.md

## Executed comparison against Blood 0.0.28

The [paired checks](../benchmarks/README.md) ran the official Linux x86-64
Blood 0.0.28 binary (de7e0ab5) and ScytheC 0.0.1-dev with Clang 19.1.7.
This release binary and the source checkout above are separate revisions.

| Same experiment | Scythe | Blood |
| --- | --- | --- |
| Paired language tests | 10 passed | 10 passed |
| Invalid syntax and types | 20 rejected | 20 rejected |
| Release arithmetic traps | 8 detected | 8 detected |
| Change a recursive helper | 1 test reran and failed, 4 cached | 1 test reran and failed, 4 cached |
| Empty test selection | Exit 2 | Exit 2 |
| Function, variable and field typos, missing parenthesis, transposed comparison | Reaper restored all five and verified execution | Lint refused the changes during loading or checking |
| Signed zero, NaN, infinity, scalar `f32` inference, `f64` motion | Passed in both modes | Passed in both modes |
| Convert −3.75 to an integer | −3 | −3 |
| Convert NaN or infinity to an integer | Stops with a line number | Zero for NaN, signed limit for infinity |
| Redundant integer clone | No clone operation in this subset | Lint removed the clone and tests passed |

With Clang 23.1.8 the paired checks also exercised a new unreachable
function case. `scythe lint` and `blood lint --dead` identified only the
added `unused_bonus` helper, leaving both files intact. Blood 0.0.28
reported that formatting was unimplemented. See the [Clang 23 Player
study](../benchmarks/PLAYER_UNROLL.md) for the change in loop shape.

The repair experiments target different capabilities. Blood also supports
ownership checking, packages, property testing, richer data types and service
substitution that Scythe has yet to implement.
