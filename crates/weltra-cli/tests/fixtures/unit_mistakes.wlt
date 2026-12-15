# Deliberate mistakes for the `weltra check` golden test.
unit km = 1000 m

fn net(price, cost):
    gross = price - cost
    return gross * 0.8

world home:
    price = 100 usd
    cost = 55 usd
    distance = 12 km

world abroad from home:
    cost = 50 eur

margin = 0.2
compare net across home, abroad, margin
show home.distance in km
show home.distance in usd
