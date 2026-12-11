/// Every native command exposed to the trusted application origin. Shared by the
/// build script (which generates one `allow-…` permission per command) and the
/// runtime capability, so a command cannot be registered without being scoped.
pub const COMMANDS: &[&str] = &[
    "forge_get_runtime",
    "forge_copy_text",
    "forge_open_external",
    "forge_set_unread_count",
    "forge_set_theme_source",
    "forge_show_notification",
    "forge_open_window",
    "forge_begin_auth",
    "forge_complete_auth",
    "forge_adopt_auth_session",
    "forge_sign_out",
    "forge_list_local_runtimes",
    "forge_start_local_runtime_login",
    "forge_start_local_runtime_run",
    "forge_cancel_local_runtime_run",
    "forge_resolve_local_runtime_approval",
    "forge_resolve_local_runtime_tool_call",
];
