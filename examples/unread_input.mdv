# Three inputs change, but profit reads only two of them.
# `compare` lists `staff` apart, as changed but not used by this result.

world base:
    price = 10 usd
    volume = 100
    unit_cost = 6 usd
    rent = 200 usd
    staff = 5
    profit = (price - unit_cost) * volume - rent
    output_per_person = volume / staff

world plan from base:
    price = 12 usd
    volume = 90
    staff = 6

compare profit across base, plan
explain profit from base to plan
