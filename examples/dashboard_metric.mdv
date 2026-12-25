# Why did net revenue move? Data comes from a synthetic CSV; scenarios
# change one lever each, and attribution splits the total change.
world actual:
    allow fs_read
    rows = load_csv("examples/data/orders_synthetic.csv")
    orders = sum(rows.orders)
    avg_value = mean(rows.avg_value)
    return_rate = sum(rows.returns) / orders

metric net_revenue = round(orders * avg_value * (1 - return_rate), 2)

world promo from actual:
    orders = 4800
    avg_value = 37.5
    return_rate = 4%

bundle volume = [orders]
bundle basket = [avg_value, return_rate]

compare net_revenue across actual, promo
explain net_revenue from actual to promo by volume, basket
