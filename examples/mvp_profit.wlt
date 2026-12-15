# The MVP acceptance example: two worlds, one function, one comparison.
world baseline:
    price = 100
    quantity = 20
    cost = 1200

world expansion from baseline:
    quantity = 30

fn profit(price, quantity, cost) = price * quantity - cost

compare profit across baseline, expansion
