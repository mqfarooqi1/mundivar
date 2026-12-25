# Queries read like SQL and run inside worlds like any other definition.
world regions:
    allow fs_read
    rows = load_csv("examples/data/orders_synthetic.csv")
    net = from rows
        select region, revenue = orders * avg_value, return_rate = returns / orders
        order by revenue desc
    best = from net where return_rate < 3% select region, revenue limit 2

show regions.best

# Group, aggregate, then filter on the aggregate.
sizes = [{team: "a", size: 3}, {team: "b", size: 5}, {team: "a", size: 4}]
totals = from sizes group by team select team, people = sum(size), n = len(rows)

for t in totals:
    show "team {t.team}: {t.people} people in {t.n} squads"
