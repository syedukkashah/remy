# Patched dependencies

`brush-core` is version 0.6.0 from crates.io with a small Windows-only change: it understands
`/c/...` and `/tmp` paths, and `:` as a separator in `PATH`. Every change is marked with a
`remy:` comment.

To upgrade, copy in the new release, reapply those changes, and run `cargo test`.
