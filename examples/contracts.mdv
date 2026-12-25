# Assumptions are checked whenever a world is used; failures are explicit.
world plan:
    budget = 5000
    spend = 4200
    assume spend <= budget

world overrun from plan:
    spend = 6100

fn headroom(budget, spend) = budget - spend

compare headroom across plan

verify headroom(10, 4) == 6
require:
    plan.budget > 0
    plan.spend > 0

# This line fails: `overrun` violates the assumption it inherits from `plan`.
compare headroom across plan, overrun
