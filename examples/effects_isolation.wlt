# Worlds are isolated: effects need explicit permission inside them.
world scenario:
    rate = 3
    seed 7
    noise = random()

# Seeded randomness is allowed and reproducible.
show scenario.noise

# Writing a file from inside a world is refused unless the world says
# `allow fs_write`. This line fails with E0601.
world leaky from scenario:
    report = write_file("out.txt", "x")

show leaky.report
