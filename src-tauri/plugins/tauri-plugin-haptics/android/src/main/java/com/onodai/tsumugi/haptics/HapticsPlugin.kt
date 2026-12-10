package com.onodai.tsumugi.haptics

import android.app.Activity
import android.content.Context
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin
import java.io.File
import java.io.IOException

@InvokeArg
class VibrateArgs {
    var pattern: String? = null
}

@InvokeArg
class PlayHapticAudioArgs {
    var path: String? = null
    var hapticsEnabled: Boolean = true
}

@TauriPlugin
class HapticsPlugin(private val activity: Activity) : Plugin(activity) {
    private val hapticAudio = HapticAudioPlayer()

    private val vibrator: Vibrator by lazy {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val manager = activity.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as VibratorManager
            manager.defaultVibrator
        } else {
            @Suppress("DEPRECATION")
            activity.getSystemService(Context.VIBRATOR_SERVICE) as Vibrator
        }
    }

    // duration(ms)は単発、timings配列は[待ち, ON, OFF, ON, ...]のパルス列(createWaveform)。
    // 値はRust側 HapticPattern のドキュメントコメント(models.rs)と対応させること。
    private fun effectFor(pattern: String?): VibrationEffect = when (pattern) {
        "light" -> VibrationEffect.createOneShot(10, VibrationEffect.DEFAULT_AMPLITUDE)
        "success" -> VibrationEffect.createWaveform(longArrayOf(0, 15, 40, 15), -1)
        "warning" -> VibrationEffect.createWaveform(longArrayOf(0, 25, 80, 25), -1)
        "error" -> VibrationEffect.createOneShot(60, VibrationEffect.DEFAULT_AMPLITUDE)
        else -> VibrationEffect.createOneShot(35, VibrationEffect.DEFAULT_AMPLITUDE) // "medium" とその他既定
    }

    @Command
    fun vibrate(invoke: Invoke) {
        val args = invoke.parseArgs(VibrateArgs::class.java)
        vibrator.vibrate(effectFor(args.pattern))
        invoke.resolve()
    }

    /// 触覚入りの音声を MediaPlayer で再生する(Issue #592)。再生が始まったら resolve、失敗したら reject。
    /// 音声は Rust がキャッシュに書いたファイルで、パスだけが届く(Issue #652。バイト列を JSON で渡すと、
    /// メインスレッドで取り込みとデコードが走って UI が止まる)。
    @Command
    fun playHapticAudio(invoke: Invoke) {
        val args = invoke.parseArgs(PlayHapticAudioArgs::class.java)
        val file = validatedAudioFile(args.path)
        if (file == null) {
            invoke.reject("invalid audio path")
            return
        }
        hapticAudio.play(file, args.hapticsEnabled) { error ->
            if (error == null) invoke.resolve() else invoke.reject(error.message ?: "haptic audio playback failed")
        }
    }

    /// Rust がキャッシュに書いた音声ファイル(`<cacheDir>/…/haptic-audio/*.ogg`)だけを受け付ける。
    /// パスは Rust の内部からしか届かない。画面から呼べないのは、`invoke_handler` に無いからではなく ACL による
    /// (Tauri はモバイルで、Rust が処理しなかったプラグインのコマンドを Kotlin に転送する)。`build.rs` の `COMMANDS` に
    /// playHapticAudio が無く permission が存在せず、capability も haptics を許可していないので、画面からの呼び出しは拒否される。
    /// それでも最後の防御として、`canonicalFile` で `..` とシンボリックリンクを解決したうえで、キャッシュの外を指すものを拒否する。
    /// `app_cache_dir()` が `cacheDir` そのものか、識別子のサブディレクトリが付くかに依らないよう、
    /// 「`cacheDir` の配下」かつ「親ディレクトリの名前が haptic-audio」で見る。
    private fun validatedAudioFile(path: String?): File? {
        if (path.isNullOrEmpty()) return null
        val file: File
        val root: File
        try {
            file = File(path).canonicalFile
            root = activity.cacheDir.canonicalFile
        } catch (_: IOException) {
            return null
        }
        val underCache = file.path.startsWith(root.path + File.separator)
        if (!underCache || file.parentFile?.name != AUDIO_DIR_NAME || file.extension != "ogg" || !file.isFile) {
            return null
        }
        return file
    }

    private companion object {
        /// Rust 側(`mobile.rs` の `AUDIO_CACHE_DIR`)と一致させること。
        const val AUDIO_DIR_NAME = "haptic-audio"
    }
}
