# `track` keeps a record of how a value was computed.
world q1:
    visitors = 12_000
    conversion = 3.1%
    order_value = 42 usd

world q2 from q1:
    conversion = 2.7%

metric revenue = visitors * conversion * order_value

r = track q2.revenue
explain r

# Decompose the change into contributions (Shapley values over definitions).
world q3 from q1:
    visitors = 15_000
    conversion = 2.6%
    order_value = 45 usd

explain revenue from q1 to q3
