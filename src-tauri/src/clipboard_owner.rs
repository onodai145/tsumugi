//! クリップボードの持ち主の判定(Issue #612 2本目)。
//!
//! このアプリは、ファイル参照をクリップボードに書かない。だから、**このアプリ自身が書いた
//! ファイル参照**は、利用者に確認せず拒否してよい(画面の JavaScript が書いたものがこれに当たる)。
//! ファイルマネージャなど外部のアプリがコピーしたものだけを、貼り付けとして受け付ける。
//! 判定の根拠は仕様書の「貼り付けの抜け道(spike の結果)」を参照。

/// クリップボードの現在の持ち主。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// このアプリ(のプロセス、または WebView2 を含む子孫)。
    This,
    /// 外部のアプリ、または持ち主なし。
    Other,
    /// 判定する手段がない(macOS)。
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Observation {
    pub owner: Owner,
    /// WebKit が自分で書いたデータに付ける印(`org.webkitgtk.WebKit.custom-pasteboard-data`)があるか。
    /// Linux だけ。管理ツールが持ち主を引き継いでも、印が残っていれば画面が書いたものと分かる。
    pub webkit_marked: bool,
}

impl Observation {
    /// このアプリが書いたものと見なすか。
    pub fn is_own(&self) -> bool {
        self.owner == Owner::This || self.webkit_marked
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// そのまま受け付ける。
    Accept,
    /// 捨てる(「ファイルがない」として扱う)。
    Reject,
    /// 利用者に確認してから受け付ける。
    Confirm,
}

/// 読む前と読んだあとの観測から、結果を受け付けるかを決める。**読んでいる間に画面が書き込んだ**
/// 場合は、あとの観測が「自分」になるので、拒否される。
pub fn judge(before: &Observation, after: &Observation) -> Verdict {
    if before.is_own() || after.is_own() {
        return Verdict::Reject;
    }
    if before.owner == Owner::Unknown || after.owner == Owner::Unknown {
        return Verdict::Confirm;
    }
    Verdict::Accept
}

/// Linux: GDK で現在の持ち主の窓を取り、種類が `foreign` でなければ自分のものとみなす。
/// X11 では、外部の窓にも値が返るので、「値がある」では足りない。Wayland では、外部なら値が返らない。
/// GTK の操作はメインスレッドで行う。取れなかったときは、拒否する側に倒す。
#[cfg(target_os = "linux")]
pub fn observe<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Observation {
    const WEBKIT_MARK: &str = "org.webkitgtk.WebKit.custom-pasteboard-data";
    let fail_closed = Observation {
        owner: Owner::This,
        webkit_marked: true,
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let scheduled = app.run_on_main_thread(move || {
        use gtk::gdk;
        let owner = match gdk::selection_owner_get(&gdk::SELECTION_CLIPBOARD) {
            Some(w) if w.window_type() != gdk::WindowType::Foreign => Owner::This,
            _ => Owner::Other,
        };
        let webkit_marked = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD)
            .wait_for_targets()
            .is_some_and(|targets| targets.iter().any(|a| a.name().as_str() == WEBKIT_MARK));
        let _ = tx.send(Observation {
            owner,
            webkit_marked,
        });
    });
    if scheduled.is_err() {
        log::warn!("クリップボードの持ち主を調べられませんでした(メインスレッドに依頼できません)。拒否します");
        return fail_closed;
    }
    rx.recv_timeout(std::time::Duration::from_secs(2))
        .unwrap_or_else(|_| {
            log::warn!("クリップボードの持ち主を調べられませんでした(2 秒で応答なし)。拒否します");
            fail_closed
        })
}

/// Windows: `GetClipboardOwner` のプロセスが、このアプリ自身かその子孫(WebView2)なら自分のもの。
/// 画面が `CF_HDROP` を書けないことは Edge で確認済みなので、これは念のため。
#[cfg(target_os = "windows")]
pub fn observe<R: tauri::Runtime>(_app: &tauri::AppHandle<R>) -> Observation {
    let owner = match owner_pid() {
        Some(pid) if is_this_or_descendant(pid) => Owner::This,
        _ => Owner::Other,
    };
    Observation {
        owner,
        webkit_marked: false,
    }
}

#[cfg(target_os = "windows")]
fn owner_pid() -> Option<u32> {
    use windows_sys::Win32::System::DataExchange::GetClipboardOwner;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    // SAFETY: どちらも引数に有効なポインタを渡すだけの Win32 の呼び出し。
    unsafe {
        let hwnd = GetClipboardOwner();
        if hwnd.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        (pid != 0).then_some(pid)
    }
}

#[cfg(target_os = "windows")]
fn is_this_or_descendant(pid: u32) -> bool {
    let me = std::process::id();
    if pid == me {
        return true;
    }
    let parents = parent_map();
    // プロセスの一覧が取れなかったときは、拒否する側に倒す。
    if parents.is_empty() {
        return true;
    }
    let mut current = pid;
    for _ in 0..16 {
        match parents.get(&current) {
            Some(&parent) if parent == me => return true,
            Some(&parent) => current = parent,
            None => return false,
        }
    }
    false
}

#[cfg(target_os = "windows")]
fn parent_map() -> std::collections::HashMap<u32, u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    let mut map = std::collections::HashMap::new();
    // SAFETY: スナップショットのハンドルを作り、同じ構造体を渡して列挙し、最後に閉じる。
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return map;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            map.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    map
}

/// macOS など: 持ち主を調べる手段がない(未確認)ので、確認ダイアログに回す。
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn observe<R: tauri::Runtime>(_app: &tauri::AppHandle<R>) -> Observation {
    Observation {
        owner: Owner::Unknown,
        webkit_marked: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(owner: Owner, webkit_marked: bool) -> Observation {
        Observation {
            owner,
            webkit_marked,
        }
    }

    #[test]
    fn an_external_owner_is_accepted() {
        let o = obs(Owner::Other, false);
        assert_eq!(judge(&o, &o), Verdict::Accept);
    }

    #[test]
    fn this_app_as_the_owner_is_rejected() {
        let own = obs(Owner::This, false);
        let ext = obs(Owner::Other, false);
        assert_eq!(judge(&own, &ext), Verdict::Reject);
    }

    #[test]
    fn a_write_during_the_read_is_rejected() {
        // 1回目は外部、読んでいる間に画面が書き込んで、2回目は自分。
        let before = obs(Owner::Other, false);
        let after = obs(Owner::This, false);
        assert_eq!(judge(&before, &after), Verdict::Reject);
    }

    #[test]
    fn the_webkit_mark_is_rejected_even_if_the_owner_looks_external() {
        // クリップボードの管理ツールが持ち主を引き継いでも、印が残っていれば拒否する。
        let marked = obs(Owner::Other, true);
        assert_eq!(judge(&marked, &marked), Verdict::Reject);
    }

    #[test]
    fn an_unknown_owner_needs_confirmation() {
        let u = obs(Owner::Unknown, false);
        assert_eq!(judge(&u, &u), Verdict::Confirm);
    }

    #[test]
    fn reject_wins_over_confirm() {
        let own = obs(Owner::This, false);
        let unknown = obs(Owner::Unknown, false);
        assert_eq!(judge(&own, &unknown), Verdict::Reject);
        assert_eq!(judge(&unknown, &own), Verdict::Reject);
    }
}
