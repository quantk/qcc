`ghostty-vt-1.1.0.wasm` is the official build of libghostty-vt 1.1.0, unchanged, from
<https://release.files.ghostty.org/libghostty-vt/1.1.0/ghostty-vt-1.1.0.wasm>, with its signature
beside it. License: MIT, see `LICENSE`.

SHA-256: `9f8d64ca39a1a74391dcf3bfff0eb4f6899c51a613b499581b5566ba64120acf`

To update: replace the files, read the release notes for changed enum values and struct layouts
(`ghostty_type_json()` of the new file tells them), change the constants in `src/ghostty.rs`, run
`cargo test -p qcc-terminal`, and write the fixtures of the desktop's tests anew
(`QCC_UPDATE_FIXTURES=1 cargo test -p qcc-terminal --test fixtures`).
