fn main() {
    // Declarar os comandos do app ativa o controle de acesso (ACL) do Tauri: cada comando só
    // pode ser chamado pelas webviews que uma capability libera. Só a interface local tem
    // capability (capabilities/ui.json). As páginas do jogo não têm nenhuma.
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "get_state",
            "add_account",
            "rename_account",
            "set_account_icon",
            "get_account_icon",
            "remove_account",
            "logout_account",
            "set_muted",
            "set_all_muted",
            "reload_account",
            "reload_all",
            "set_layout",
            "set_game_scale",
            "set_theme",
            "focus_account",
            "set_overlay",
        ])),
    )
    .expect("falha ao executar o tauri-build");
}
