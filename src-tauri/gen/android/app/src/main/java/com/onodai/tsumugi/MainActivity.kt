package com.onodai.tsumugi

import android.content.Intent
import android.content.pm.ApplicationInfo
import android.database.Cursor
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.util.Log
import android.webkit.WebView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.webkit.ScriptHandler
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import java.io.File
import java.util.Locale
import java.util.concurrent.atomic.AtomicLong
import kotlin.math.max

class MainActivity : TauriActivity() {
    /// Rust側(mobile_intent.rs)へ共有インテントの内容を渡す(Issue #116)。
    /// `libtsumugi_lib.so` は generated/Rust.kt が既にロード済みなので追加ロード不要。
    private external fun nativeShareReceived(text: String?, filePaths: Array<String>)

    /// Rust側(network_status.rs)へ回線の状態を渡す(Issue #603)。値の対応は network_status.rs の `from_raw` と同じ:
    /// transport 0=不明 1=Wi-Fi 2=Ethernet 3=モバイル 4=その他、metered 0=不明 1=従量制 2=非従量制。
    private external fun nativeNetworkChanged(transport: Int, metered: Int)

    private var networkCallback: ConnectivityManager.NetworkCallback? = null

    private fun publishNetwork(caps: NetworkCapabilities?) {
        if (caps == null) {
            nativeNetworkChanged(0, 0)
            return
        }
        // VPN は TRANSPORT_VPN のみで下層の種類が見えないことがある。その場合は「その他」とし、従量制の値だけで判断する。
        val transport = when {
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> 1
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> 2
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> 3
            else -> 4
        }
        val metered = if (caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)) 2 else 1
        nativeNetworkChanged(transport, metered)
    }

    /// 既定のネットワークの変化を監視する(ダウンロード前の警告に使う)。権限が無い・取得できないときは
    /// 何も渡さず、Rust側は不明のまま(安全側の確認が出るだけで、ダウンロードは妨げない)。
    private fun startNetworkMonitoring() {
        try {
            val cm = getSystemService(ConnectivityManager::class.java) ?: return
            val callback = object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) = publishNetwork(caps)
                override fun onLost(network: Network) = publishNetwork(null)
            }
            cm.registerDefaultNetworkCallback(callback)
            networkCallback = callback
        } catch (e: Exception) {
            Log.w("MainActivity", "network monitoring unavailable", e)
        }
    }

    /// handleShareIntent() の呼び出し1回ごとに一意な値を振る(Issue #116 最終レビュー指摘: バッチを
    /// 跨いだファイル名衝突対策)。System.currentTimeMillis() だけだと同一ミリ秒内の連続呼び出しで
    /// 衝突しうるため、単調増加カウンタを併用する。
    private val shareInvocationCounter = AtomicLong(0)

    /// 直前に通知した生のインセット(JSON)。同じ値を何度も通知しないための記録。
    private var lastInsetsJson: String? = null

    /// ページの読み込みごとに先に効く、インセットの初期値の document-start スクリプト。値が変わるたびに登録し直す。
    private var insetsInitialScript: ScriptHandler? = null

    /// 最後に受け取ったウィンドウのインセット。WebView の配置が変わったとき(レイアウトの完了後・回転など)に、
    /// 重なりを計算し直すために持つ。
    private var lastInsets: WindowInsetsCompat? = null

    /// WebView はキーボードで縮まず(adjustNothing)キーボードが重なるため、フロントは CSS だけではキーボード上端を
    /// 知れない。ルートビューのインセットリスナーで、IME・システムバー・カットアウトが WebView と重なる量を求め、
    /// **端末の生の px** のままフロントへ渡す(Issue #425)。CSS px への換算は、ページの倍率(visualViewport.scale)を
    /// 知っているフロントの lib/nativeInsets.ts が行う。システムバーはインセットの値そのままではなく、WebView との
    /// 重なりにする(エッジ・ツー・エッジでない端末では、WebView が既にバーの外側にあり、重なりは 0)。
    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        // UIスケールをメタビューポートで実現するために有効にする。無効(wry の既定)だと、メタの width が
        // 効かず、100% より小さい倍率(縮小)が反映されない。
        webView.settings.useWideViewPort = true
        val root = window.decorView
        ViewCompat.setOnApplyWindowInsetsListener(root) { view, insets ->
            lastInsets = insets
            publishInsets(webView, insets)
            // 既定のインセット処理(システムバーの確保等)は変えない。リスナーを付けると既定処理が
            // 置き換わるため、ここで明示的に既定処理へ委ねて、その結果を返す。
            ViewCompat.onApplyWindowInsets(view, insets)
        }
        // インセットの通知が WebView の配置より先に来ても、配置が決まったあとの重なりに直す。
        webView.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ ->
            lastInsets?.let { publishInsets(webView, it) }
        }
        ViewCompat.requestApplyInsets(root)
    }

    private fun publishInsets(webView: WebView, insets: WindowInsetsCompat) {
        val imeVisible = insets.isVisible(WindowInsetsCompat.Type.ime())
        val imeBottomPx = if (imeVisible) insets.getInsets(WindowInsetsCompat.Type.ime()).bottom else 0
        // 重なり = max(0, WebView下端 − IME上端)。座標はどちらもウィンドウ内の座標。
        val windowHeight = webView.rootView.height
        val location = IntArray(2)
        webView.getLocationInWindow(location)
        val webViewBottomPx = location[1] + webView.height
        val imeTopPx = windowHeight - imeBottomPx
        val overlapPx = if (imeVisible) max(0, webViewBottomPx - imeTopPx) else 0
        // システムバー・カットアウトと WebView の重なり(辺ごと)。WebView の枠とバーの内側の境界の差で求める。
        val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
        val windowWidth = webView.rootView.width
        val webViewRightPx = location[0] + webView.width
        val topPx = max(0, bars.top - location[1])
        val bottomPx = max(0, webViewBottomPx - (windowHeight - bars.bottom))
        val leftPx = max(0, bars.left - location[0])
        val rightPx = max(0, webViewRightPx - (windowWidth - bars.right))
        val json = String.format(
            Locale.US,
            "{\"keyboard\":%d,\"top\":%d,\"right\":%d,\"bottom\":%d,\"left\":%d,\"density\":%.4f}",
            overlapPx, topPx, rightPx, bottomPx, leftPx, resources.displayMetrics.density,
        )
        if (json == lastInsetsJson) return
        lastInsetsJson = json
        // 表示中のページへ。フロントが口を登録する前(読み込み中)に届いても失われないよう、最新値を初期値の
        // グローバルにも置く(lastInsetsJson で同じ値は再送しないので、取りこぼすと次の変化まで直らない)。
        webView.evaluateJavascript(
            "window.__tsumugiNativeInsetsInitial=$json;window.__tsumugiNativeInsets&&window.__tsumugiNativeInsets($json)",
            null,
        )
        registerInitialInsets(webView, json)
    }

    /// ページの読み込みごとに、フロントの起動前に初期値を window へ置く。ページを読み込み直しても(次のインセットの
    /// 変化を待たずに)セーフエリアが 0 にならないようにする。addJavascriptInterface は、埋め込み iframe を含む
    /// 全フレームに橋渡しを露出するため使わない。許可するオリジンは、本番ではアプリ自身(http://tauri.localhost)だけ。
    /// デバッグビルドでは、cargo tauri dev の開発サーバー(ホストの IP が変わる)に合わせて全オリジンにする。
    private fun registerInitialInsets(webView: WebView, json: String) {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) return
        val debuggable = (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
        val origins = if (debuggable) setOf("*") else setOf("http://tauri.localhost")
        insetsInitialScript?.remove()
        insetsInitialScript = WebViewCompat.addDocumentStartJavaScript(
            webView,
            "window.__tsumugiNativeInsetsInitial=$json;",
            origins,
        )
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        startNetworkMonitoring()

        // 前回起動分の共有インテント一時ファイルの残骸を掃除する(Issue #116)。
        File(cacheDir, "shared-intents").deleteRecursively()

        // プロセスがバックグラウンドで再作成された後、Recents/タスクスイッチャーから単に
        // このActivityへ復帰しただけの場合、Androidは元のIntent(EXTRA_TEXT等を保持したまま)を
        // そのままonCreateへ渡してくる。これを共有の再受信として扱うと、過去に共有→投稿済みの
        // テキストが下書きへ再度湧いて出てしまう(Issue #116 最終レビュー指摘)。
        // FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY はまさにこの「履歴からの復帰」を示すフラグなので、
        // これが立っていない、新規の共有起動のときだけ処理する。
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0) {
            handleShareIntent(intent)
        }
    }

    override fun onDestroy() {
        networkCallback?.let {
            try {
                getSystemService(ConnectivityManager::class.java)?.unregisterNetworkCallback(it)
            } catch (_: Exception) {
            }
        }
        networkCallback = null
        super.onDestroy()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleShareIntent(intent)
    }

    /// 他アプリの共有シート(ACTION_SEND/ACTION_SEND_MULTIPLE)からのテキスト/画像/動画を
    /// 拾い、Rust側へ JNI 経由で渡す(Issue #116)。未対応MIME・パース失敗時は何もしない。
    private fun handleShareIntent(intent: Intent) {
        val type = intent.type ?: return
        val text = if (intent.action == Intent.ACTION_SEND && type == "text/plain") {
            intent.getStringExtra(Intent.EXTRA_TEXT)
        } else {
            null
        }

        val isMedia = type.startsWith("image/") || type.startsWith("video/")
        val uris: List<Uri> = if (!isMedia) {
            emptyList()
        } else when (intent.action) {
            Intent.ACTION_SEND -> listOfNotNull(getStreamExtra(intent))
            Intent.ACTION_SEND_MULTIPLE -> getStreamArrayExtra(intent)
            else -> emptyList()
        }

        if (uris.isEmpty()) {
            // テキストのみの共有はファイルI/Oが無いので、そのままメインスレッドで渡してよい。
            if (text == null) return
            nativeShareReceived(text, emptyArray())
            return
        }

        // 各共有(handleShareIntent呼び出し)ごとに一意なIDを振り、バッチを跨いだ同名ファイルの
        // 上書き事故を防ぐ(Issue #116 最終レビュー指摘)。
        val invocationId = "${System.currentTimeMillis()}-${shareInvocationCounter.incrementAndGet()}"

        // 大きな動画等のコピーがメインスレッドをブロックしてANRになるのを避けるため、
        // ファイルI/Oを伴う処理はバックグラウンドスレッドへ逃がす(Issue #116 最終レビュー指摘)。
        Thread {
            val filePaths = uris.mapIndexedNotNull { index, uri -> copyToCache(uri, invocationId, index) }
            if (text == null && filePaths.isEmpty()) return@Thread
            nativeShareReceived(text, filePaths.toTypedArray())
        }.start()
    }

    private fun getStreamExtra(intent: Intent): Uri? {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableExtra(Intent.EXTRA_STREAM)
        }
    }

    private fun getStreamArrayExtra(intent: Intent): List<Uri> {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java) ?: emptyList()
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM) ?: emptyList()
        }
    }

    /// `content://` の共有ファイルを `cacheDir/shared-intents/<invocationId>/<index>/` にコピーし、
    /// 通常のファイルパスとして扱えるようにする。`invocationId` は handleShareIntent() 呼び出し単位
    /// (共有アクション単位)、`index` はそのバッチ内での位置。両方を分離することで、同一バッチ内は
    /// もちろん、別々の共有(数分後に別ファイルが同名で来た場合等)でも同じパスに書き込まれることが
    /// ないようにしている(Issue #116 最終レビュー指摘)。失敗時はこの1件だけ諦めて null を返す。
    private fun copyToCache(uri: Uri, invocationId: String, index: Int): String? {
        return try {
            val name = sanitizeFileName(queryDisplayName(uri)) ?: "shared-${System.currentTimeMillis()}"
            val dir = File(File(File(cacheDir, "shared-intents"), invocationId), index.toString())
                .apply { mkdirs() }
            val dest = File(dir, name)
            val copied = contentResolver.openInputStream(uri)?.use { input ->
                dest.outputStream().use { output -> input.copyTo(output) }
                true
            } ?: false
            if (!copied) return null
            dest.absolutePath
        } catch (e: Exception) {
            Log.w("MainActivity", "failed to copy shared file: $uri", e)
            null
        }
    }

    /// 共有元アプリが返す表示名(信頼できない入力)からパス区切りを除去し、ディレクトリトラバーサル
    /// (`../` 等で cacheDir/shared-intents/ の外、アプリ private storage 内の他ディレクトリへ書き込む)
    /// を防ぐ(Issue #116 最終レビュー指摘)。パス区切りを取り除いた結果が空、`.`、`..` になる場合は
    /// 呼び出し側のタイムスタンプ由来フォールバックに任せるため null を返す。
    private fun sanitizeFileName(name: String?): String? {
        if (name == null) return null
        val base = name.substringAfterLast('/').substringAfterLast('\\')
        if (base.isEmpty() || base == "." || base == "..") return null
        return base
    }

    /// `ContentResolver` から元のファイル名を引く。拡張子の当て推量はしない
    /// (誤った拡張子でMisskeyドライブに入るのを避けるため)。
    private fun queryDisplayName(uri: Uri): String? {
        var cursor: Cursor? = null
        try {
            cursor = contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            if (cursor != null && cursor.moveToFirst()) {
                val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (idx >= 0) return cursor.getString(idx)
            }
        } finally {
            cursor?.close()
        }
        return null
    }
}
