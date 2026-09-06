fn main() {
    tauri_build::build();
    // NOTE: do NOT add `/NODEFAULTLIB:LIBCMT` here to silence the LNK4098
    // warnings seen in CUDA *dev* builds. `npx tauri build` appends the
    // `tauri/custom-protocol` feature, and the Tauri CLI then sets
    // `STATIC_VCRUNTIME=true`, which makes tauri-build switch the ENTIRE
    // link to the static CRT (libcmt). Excluding LIBCMT on top of that
    // removes every C runtime and the release link dies with hundreds of
    // LNK2001 unresolved externals (__chkstk, operator new, atexit, ...).
    // The LNK4098 warnings in dev builds are benign (dynamic CRT wins and
    // the binary runs correctly) — leave them alone.
}
