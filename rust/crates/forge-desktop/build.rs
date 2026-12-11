include!("src/command_names.rs");

#[path = "src/origin.rs"]
#[allow(dead_code)]
mod origin;

fn main() {
    println!("cargo:rerun-if-env-changed={}", origin::APP_ORIGIN_ENV);
    println!("cargo:rerun-if-env-changed={}", origin::UPDATE_BASE_URL_ENV);
    println!("cargo:rerun-if-env-changed={}", origin::UPDATER_PUBKEY_ENV);
    // Packaged builds must embed an approved HTTPS origin; refuse to produce one
    // that would fail on first launch.
    if std::env::var_os("CARGO_FEATURE_CUSTOM_PROTOCOL").is_some() {
        let value = std::env::var(origin::APP_ORIGIN_ENV).unwrap_or_default();
        if let Err(message) = origin::validate_app_origin(value.trim()) {
            panic!(
                "{message} Set {} for packaged builds.",
                origin::APP_ORIGIN_ENV
            );
        }
        // An updater that cannot verify its feed would fail on every check.
        if let Err(message) = origin::validate_updater_settings(
            std::env::var(origin::UPDATE_BASE_URL_ENV).ok().as_deref(),
            std::env::var(origin::UPDATER_PUBKEY_ENV).ok().as_deref(),
        ) {
            panic!("{message}");
        }
    }

    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
