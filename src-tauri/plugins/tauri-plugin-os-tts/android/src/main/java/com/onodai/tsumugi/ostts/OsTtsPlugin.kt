package com.onodai.tsumugi.ostts

import android.app.Activity
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import android.speech.tts.Voice
import android.webkit.WebView
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.util.UUID
import java.util.concurrent.atomic.AtomicBoolean

@InvokeArg
class SynthesizeArgs {
    var text: String = ""
    var voice: String = ""
    var rate: Float = 1.0f
}

/// OS の TextToSpeech で、本文を WAV ファイルに合成する(Issue #837)。Rust からだけ呼ぶ。
/// `build.rs` の `COMMANDS` が空で permission が無いので、画面からの呼び出しは ACL が拒否する。
///
/// `TextToSpeech` の呼び出しは同期の IPC なので、専用のスレッドで行う。状態(`tts` と各 Request)は、
/// そのスレッドだけで触る(`done` を除く)。どの経路でも `invoke` は 1 回だけ返す。
/// reject の文面は固定の英語にする(本文やパスを入れない。画面とログに出る)。
@TauriPlugin
class OsTtsPlugin(private val activity: Activity) : Plugin(activity) {
    private inner class Request(val invoke: Invoke, val start: (TextToSpeech, Request) -> Unit) {
        /// 返した(時間切れは UI スレッドで返すので、スレッドをまたぐ)。
        val done = AtomicBoolean(false)
        var utteranceId: String? = null
        var file: File? = null
        /// エンジンを作り直して、やり直した。
        var retried = false
        val deadline = Runnable { expire(this) }
    }

    /// 時間切れだけを扱う(`worker` がエンジンの呼び出しで固まっていても返せるように)。
    private val main = Handler(Looper.getMainLooper())
    private val worker = Handler(thread.looper)
    private var tts: TextToSpeech? = null
    private var ready = false

    /// 初期化が終わるのを待っている要求。
    private val waiting = mutableListOf<Request>()

    /// 合成中の要求(utteranceId ごと)。
    private val running = mutableMapOf<String, Request>()

    private val outputDir: File
        get() = File(activity.cacheDir, OUTPUT_DIR_NAME)

    /// 前回の強制終了などで残ったファイル(ノートの音声)を消す。
    override fun load(webView: WebView) {
        super.load(webView)
        outputDir.listFiles()?.forEach { it.delete() }
    }

    @Command
    fun voices(invoke: Invoke) {
        submit(invoke) { engine, request ->
            // null はエラー(声が無いときは空の一覧)。空の一覧として返すと、画面が選んだ声を消す。
            val voices = engine.voices
            if (voices == null) {
                revive(request)
                return@submit
            }
            val default = engine.defaultVoice?.name
            val list = JSArray()
            voices.forEach { voice ->
                val entry = JSObject()
                entry.put("name", voice.name)
                entry.put("language", voice.locale.toLanguageTag())
                entry.put("isDefault", voice.name == default)
                entry.put("needsNetwork", needsNetwork(voice))
                list.put(entry)
            }
            val result = JSObject()
            result.put("voices", list)
            succeed(request, result)
        }
    }

    @Command
    fun synthesize(invoke: Invoke) {
        val args = try {
            invoke.parseArgs(SynthesizeArgs::class.java)
        } catch (_: Exception) {
            invoke.reject("invalid arguments")
            return
        }
        submit(invoke) { engine, request -> synthesizeToFile(engine, request, args) }
    }

    private fun synthesizeToFile(engine: TextToSpeech, request: Request, args: SynthesizeArgs) {
        val voices = engine.voices
        if (voices == null) {
            revive(request)
            return
        }
        // ネットワークが要る声は使わない(本文が外部に送られる)。
        val voice = voices.firstOrNull { it.name == args.voice && !needsNetwork(it) }
        if (voice == null) {
            fail(request, "voice not available")
            return
        }
        if (engine.setVoice(voice) != TextToSpeech.SUCCESS) {
            fail(request, "voice not available")
            if (running.isEmpty()) reset()
            return
        }
        engine.setSpeechRate(args.rate)
        outputDir.mkdirs()
        val id = UUID.randomUUID().toString()
        val file = File(outputDir, "$id.wav")
        request.utteranceId = id
        request.file = file
        running[id] = request
        // 本文は他人が書いたものなので、SSML として読ませない(エンジンが解釈するかは未確認)。
        val text = args.text.replace(SSML_ROOT, "< ")
        if (engine.synthesizeToFile(text, Bundle(), file, id) != TextToSpeech.SUCCESS) {
            fail(request, "synthesis was not accepted")
            // エンジンが落ちた後は受け付けなくなるので、次の呼び出しで作り直す。
            if (running.isEmpty()) reset()
        }
    }

    private fun needsNetwork(voice: Voice): Boolean =
        voice.isNetworkConnectionRequired ||
            voice.features?.contains(TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED) == true

    /// 初期化が済んでいれば `start` をすぐ実行し、まだなら待たせる。時間の上限は、待ちも含めて測る。
    private fun submit(invoke: Invoke, start: (TextToSpeech, Request) -> Unit) {
        val request = Request(invoke, start)
        main.postDelayed(request.deadline, TIMEOUT_MS)
        worker.post { dispatch(request) }
    }

    private fun dispatch(request: Request) {
        val engine = tts
        if (engine != null && ready) {
            run(engine, request)
        } else {
            waiting.add(request)
            if (engine == null) initialize()
        }
    }

    /// エンジンとの接続が切れている(更新などの後は、自分では戻らない)。作り直して、この要求を 1 回だけやり直す。
    private fun revive(request: Request) {
        running.values.toList().forEach { fail(it, "engine disconnected", UNAVAILABLE) }
        reset()
        if (request.retried) {
            fail(request, "engine disconnected", UNAVAILABLE)
            return
        }
        request.retried = true
        dispatch(request)
    }

    private fun run(engine: TextToSpeech, request: Request) {
        if (request.done.get()) return
        try {
            request.start(engine, request)
        } catch (_: Exception) {
            fail(request, "engine error")
        }
    }

    private fun initialize() {
        var created: TextToSpeech? = null
        // 失敗の通知はコンストラクタの中から届くことがあるので、代入の後で処理する。
        created = TextToSpeech(activity.applicationContext) { status ->
            worker.post { if (created === tts) initialized(status) }
        }
        tts = created
    }

    private fun initialized(status: Int) {
        val engine = tts ?: return
        val pending = waiting.toList()
        waiting.clear()
        if (status != TextToSpeech.SUCCESS) {
            reset()
            pending.forEach { fail(it, "initialization failed", UNAVAILABLE) }
            return
        }
        ready = true
        engine.setOnUtteranceProgressListener(listener)
        pending.forEach { dispatch(it) }
    }

    private fun reset() {
        tts?.shutdown()
        tts = null
        ready = false
    }

    /// UI スレッドで呼ばれる。先に返してから、後始末を専用のスレッドに任せる。
    private fun expire(request: Request) {
        if (!request.done.compareAndSet(false, true)) return
        request.invoke.reject("timed out")
        worker.post { abandon(request) }
    }

    private fun abandon(request: Request) {
        val synthesizing = request.utteranceId != null
        request.utteranceId?.let { running.remove(it) }
        request.file?.delete()
        if (synthesizing) {
            tts?.stop()
        } else {
            waiting.remove(request)
            // 初期化が返ってこない。次の呼び出しで作り直す。
            if (!ready && waiting.isEmpty()) reset()
        }
    }

    private val listener = object : UtteranceProgressListener() {
        override fun onStart(utteranceId: String?) {}

        override fun onDone(utteranceId: String?) = completed(utteranceId, null)

        @Deprecated("Deprecated in Java")
        override fun onError(utteranceId: String?) = completed(utteranceId, "synthesis failed")

        override fun onError(utteranceId: String?, errorCode: Int) =
            completed(utteranceId, "synthesis error $errorCode")

        override fun onStop(utteranceId: String?, interrupted: Boolean) =
            completed(utteranceId, "synthesis stopped")
    }

    /// リスナーは別のスレッドから呼ばれるので、専用のスレッドに移す。
    private fun completed(utteranceId: String?, error: String?) {
        if (utteranceId == null) return
        worker.post {
            val request = running[utteranceId]
            if (request == null) {
                // 打ち切った合成が後から書いたファイル。成功の通知の重複では、読む前のファイルを消さない。
                if (error != null) File(outputDir, "$utteranceId.wav").delete()
            } else if (error != null) {
                fail(request, error)
            } else {
                val result = JSObject()
                result.put("path", request.file?.absolutePath)
                succeed(request, result)
            }
        }
    }

    /// 成功で返す。出力ファイルは、Rust が読んで消す。
    private fun succeed(request: Request, result: JSObject) {
        if (finish(request)) {
            request.invoke.resolve(result)
        } else {
            // 時間切れで返した後に完了した。誰も読まないので消す。
            request.file?.delete()
        }
    }

    private fun fail(request: Request, message: String, code: String? = null) {
        if (finish(request)) {
            request.file?.delete()
            request.invoke.reject(message, code)
        }
    }

    private fun finish(request: Request): Boolean {
        main.removeCallbacks(request.deadline)
        request.utteranceId?.let { running.remove(it) }
        return request.done.compareAndSet(false, true)
    }

    private companion object {
        /// プロセスで 1 つ(画面が作り直されても増やさない)。
        val thread: HandlerThread by lazy { HandlerThread("os-tts").apply { start() } }
        const val OUTPUT_DIR_NAME = "os-tts"
        const val TIMEOUT_MS = 30_000L
        val SSML_ROOT = Regex("<(?=speak)", RegexOption.IGNORE_CASE)

        /// Rust 側(`error.rs` の `rejected`)と一致させること。
        const val UNAVAILABLE = "unavailable"
    }
}
