# Units are checked, and uncertain inputs carry their spread into results.
world baseline:
    price = 100 usd
    unit_cost = 55 usd
    demand = 20_000 +- 3_000          # a normal distribution, sampled
    fixed_cost = 600_000 usd
    profit = (price - unit_cost) * demand - fixed_cost

world discount from baseline:
    price = 90 usd
    demand = 24_000 +- 4_000

compare profit across baseline, discount

show "P(discount loses money) = {prob(discount.profit < 0 usd)}"

# Which input matters most? Move each by 10% and see how far profit swings.
sensitivity profit in baseline by 10%

# Units protect against mixing incompatible quantities:
speed = 120 [km/h]
time = 2.5 h
show speed * time

# Define a unit by its size in other units, then convert with `as`:
unit mile = 1.609344 km
show "{round(speed * time as mile, 1)} miles"

# Declare the units a function takes and returns; a mismatch is refused.
fn travel(v: [km/h], t: h) -> km = v * t
show travel(speed, time) in mile
