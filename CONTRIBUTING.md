# Contributing

## Report a bug

Open an issue with the steps to reproduce it. Use made-up data only. Report security problems privately
(see [SECURITY.md](SECURITY.md)).

## Set up

Follow the install steps in the [README](README.md). Daybook builds against a checkout of
[Earwitness](https://github.com/chandraprvkvsh/earwitness) next to it.

## Check before a pull request

    cargo test
    cargo test -p daybook-app -p daybook-speech -p daybook-voice
    cargo clippy --all-targets -- -D warnings
    (cd app/ui && npm run lint && npm run typecheck && npm test)

## Rules

- Keep pull requests small: one change, with a test.
- Tests are silent: no windows, sounds, notifications or real microphone.
- No real recordings, names, keys or server addresses in code, tests or screenshots.
