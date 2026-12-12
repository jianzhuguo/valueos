# valueos-core

Core types and algorithms for the [ValueOS](https://github.com/valueos/valueos-scheduler) scheduling framework.

## Components

- `types` — TaskContext, ValueVector, Priority, ScheduleDecision
- `value` — ValueAssessor trait, RuleBasedAssessor, CompositeAssessor
- `density` — DensityCalculator (D = V / (R + ε))
- `priority` — PriorityScheduler (density → priority → time slice)

## Usage

```rust
use valueos_core::types::TaskContext;
use valueos_core::value::{RuleBasedAssessor, ValueAssessor};
use valueos_core::density::DensityCalculator;

let assessor = RuleBasedAssessor::new();
let task = TaskContext { /* ... */ };
let score = assessor.assess(&task);
```

License: Apache-2.0
