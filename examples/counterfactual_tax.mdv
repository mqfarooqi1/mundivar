# A counterfactual: what if the tax rate rose, with demand responding to price?
world baseline:
    base_price = 50
    tax_rate = 10%
    price = base_price * (1 + tax_rate)
    demand = 1000 - 8 * price
    revenue = price * demand

# `with` derives a new world; `baseline` itself never changes.
higher_tax = baseline with tax_rate = 20%
compare revenue across baseline, higher_tax

# `do` pins a value (an intervention): demand is held at 560 whatever the price.
fixed_demand = higher_tax with do demand = 560
compare revenue across baseline, higher_tax, fixed_demand

show "baseline still has a tax rate of {baseline.tax_rate}"
