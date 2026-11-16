//! With the `igh` feature: run bindgen over `ecrt.h` and link `libethercat`
//! dynamically (decision D3). Without it: do nothing.
//!
//! The header and library are looked up in this order:
//! 1. `IGH_INCLUDE_DIR` / `IGH_LIB_DIR` (for an uninstalled build tree),
//! 2. `pkg-config libethercat`,
//! 3. the compiler's and linker's default search paths.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "igh")]
    igh::generate();
}

#[cfg(feature = "igh")]
mod igh {
    use std::env;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    pub fn generate() {
        println!("cargo:rerun-if-env-changed=IGH_INCLUDE_DIR");
        println!("cargo:rerun-if-env-changed=IGH_LIB_DIR");

        let include_dir = env::var_os("IGH_INCLUDE_DIR")
            .map(PathBuf::from)
            .or_else(|| pkg_config("includedir"))
            .or_else(|| {
                ["/usr/local/include", "/usr/include"]
                    .iter()
                    .map(PathBuf::from)
                    .find(|dir| dir.join("ecrt.h").is_file())
            })
            .expect("ecrt.h not found: install the IgH master or set IGH_INCLUDE_DIR");
        let header = include_dir.join("ecrt.h");
        assert!(header.is_file(), "{} does not exist", header.display());
        println!("cargo:rerun-if-changed={}", header.display());

        if let Some(lib_dir) = env::var_os("IGH_LIB_DIR")
            .map(PathBuf::from)
            .or_else(|| pkg_config("libdir"))
        {
            println!("cargo:rustc-link-search=native={}", lib_dir.display());
        }
        println!("cargo:rustc-link-lib=dylib=ethercat");

        let bindings = bindgen::Builder::default()
            .header(header.to_string_lossy())
            .clang_arg(format!("-I{}", include_dir.display()))
            .allowlist_function("ecrt_.*")
            .allowlist_type("ec_.*")
            .allowlist_var("EC_.*|ECRT_.*")
            // `#define EC_END ~0U` comes out as an `i32`; defined by hand.
            .blocklist_item("EC_END")
            // `EC_DIR_OUTPUT` rather than `ec_direction_t_EC_DIR_OUTPUT`.
            .prepend_enum_name(false)
            .derive_default(true)
            .layout_tests(true)
            .parse_callbacks(Box::new(bindgen::CargoCallbacks::new()))
            .generate()
            .expect("bindgen failed on ecrt.h (is libclang installed?)");

        let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set by cargo"));
        bindings
            .write_to_file(Path::new(&out).join("ecrt.rs"))
            .expect("could not write bindings");
    }

    fn pkg_config(variable: &str) -> Option<PathBuf> {
        let output = Command::new("pkg-config")
            .arg(format!("--variable={variable}"))
            .arg("libethercat")
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let value = String::from_utf8(output.stdout).ok()?;
        let value = value.trim();
        (!value.is_empty()).then(|| PathBuf::from(value))
    }
}
