fn main() {
    tauri_build::build();
    // CUDA Toolkit static libs (cublas/cudart) pulled in by whisper-rs-sys
    // are built against the static CRT (/MT → LIBCMT) while Rust links the
    // dynamic CRT (/MD). Dropping LIBCMT is Microsoft's documented
    // resolution for LNK4098; without it every CUDA build emits a linker
    // warning. Gated on the `cuda` feature — the CPU build links no
    // static-CRT objects and is unaffected.
    // (`CARGO_FEATURE_<NAME>` is set by Cargo for each enabled feature.)
    if std::env::var_os("CARGO_FEATURE_CUDA").is_some() {
        println!("cargo:rustc-link-arg=/NODEFAULTLIB:LIBCMT");
    }
}
