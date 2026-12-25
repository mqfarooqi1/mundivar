# Two teams change different things; `merge` combines them, and refuses
# if they changed the same definition differently.
world plan:
    hires = 4
    salary = 90_000
    tools = 20_000
    budget = hires * salary + tools

engineering = plan with hires = 6
it_team = plan with tools = 35_000

combined = merge(engineering, it_team)
compare budget across plan, engineering, it_team, combined
