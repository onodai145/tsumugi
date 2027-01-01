// 画面(WebView)から呼ぶコマンドは無い。permission を作らないので、ACL が呼び出しを拒否する。
const COMMANDS: &[&str] = &[];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .build();
}
