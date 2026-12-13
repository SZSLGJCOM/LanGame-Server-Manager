# Mod archive decoder fixtures

The archives come from the Cargo registry packages below. `sources.json`
records their original paths, sizes and SHA-256 digests. The production readers
are versioned separately in the [desktop manifest](../../../Cargo.toml).

- `sevenz-rust2` [0.23.0](https://github.com/hasenbanck/sevenz-rust2) uses Apache-2.0.
  The license is in `LICENSE-sevenz-APACHE`. LZMA, solid and PPMd samples
  exercise real codec data.
- `unrar` [0.5.8](https://github.com/muja/unrar.rs) offers MIT OR Apache-2.0.
  Both licenses are included. `rar4.rar`, `rar5-solid.rar` and `rar5-unicode.rar`
  exercise upstream's RAR4/RAR5/Unicode cases. Encrypted examples must fail
  without prompting or writing any payload.

`LICENSE-unrar-rs` was copied from `unrar-rs` 0.15.3. Its full text is also
checked against the reviewed production decoder license. The UnRAR terms
allow extraction and restrict creating a compatible RAR archiver.

Tests generate small archives in isolated directories to exercise invalid
metadata and transaction handling. They never run extracted files.
