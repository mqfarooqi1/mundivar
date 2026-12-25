# Reporting security issues

Please do not open a public issue for a vulnerability. Report it privately
through GitHub: on the repository page, open **Security**, then **Report a
vulnerability**. Include a minimal `.mdv` program that reproduces the
problem.

Mundivar is a research prototype; see SECURITY_MODEL.md for what it does and
does not protect against. Crashes (panics, stack overflows) on any input are
treated as bugs worth reporting. To look for them,
`cargo run --release -p mundivar-runtime --example fuzz -- 20000 1` feeds
damaged versions of every example and website sample to each command
(see the comments at the top of that file).
