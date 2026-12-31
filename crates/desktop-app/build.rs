fn main() {
    for var in [
        "FINGERBOX_VERSION_OVERRIDE",
        "FINGERBOX_UPDATE_MANIFEST_URL",
        "FINGERBOX_UPDATE_PUBLIC_KEY",
        "FINGERBOX_UPDATE_CHANNEL",
    ] {
        println!("cargo:rerun-if-env-changed={var}");
    }
}
