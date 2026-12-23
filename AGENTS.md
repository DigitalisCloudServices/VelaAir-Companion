# AGENTS.md

Guidance for coding agents and people working in this repository. Read
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) first.

## Rules

1. **Work lands on `dev`.** Never push to `main`; merging `dev` to `main` publishes a release.
2. **SI units inside.** Convert when reading a simulator, and in `efb::message` and `tui`. Nowhere
   else.
3. **Wrong data is worse than no data.** Do not send a value you had to guess.
4. **Input from the network is untrusted.** Check it where it arrives. No `unwrap`, `expect`,
   `panic`, indexing or `unsafe` outside tests.
5. **One file, one job.** The first line of each file says what the job is. 300 lines at most: split
   by job, never by squeezing.
6. **Test a wire format against a published example**, not against our own code.
7. **Every retry or "failed" flag needs a test that it recovers.**
8. **Nothing is built without a user.** New code is reached from a program in the same change.
9. **Never add closed files**, such as Microsoft's SimConnect DLLs.
10. **This repository is public.** No private details about Vela Air, no secrets, no local paths.

Every lint exception needs a comment that says why. Write for users in plain British English.

## Commands

```bash
pre-commit install                      # once per clone
cargo test
cargo clippy --all-targets -- -D warnings
cargo llvm-cov --lib --fail-under-lines 99
cargo deny check
cargo run -- demo --send-to 127.0.0.1
```

## Releasing

1. On `dev`, set `version` in `Cargo.toml` and run `cargo build` to update `Cargo.lock`.
2. Open a pull request from `dev` to `main`.
3. Merge it when the checks pass. The release workflow does the rest.
