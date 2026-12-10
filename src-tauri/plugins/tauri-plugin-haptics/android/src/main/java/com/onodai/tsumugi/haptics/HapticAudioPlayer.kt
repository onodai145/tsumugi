package com.onodai.tsumugi.haptics

import android.media.AudioAttributes
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.os.Build
import android.os.Handler
import android.os.Looper
import java.io.File
import java.io.IOException
import java.io.RandomAccessFile

/**
 * 触覚チャンネル入りの音声(ogg)を MediaPlayer で再生する(Issue #592)。
 *
 * - 最新の 1 つだけを保持する(後勝ち)。新しい要求は、再生中のものを止めてから始める。
 * - MediaPlayer の生成・操作・コールバックは、すべてメインスレッドで行う。
 * - onResult は、要求ごとに必ず 1 回だけ呼ぶ: 再生が始まった(または後続の要求に置き換えられた)ら null、
 *   失敗(準備エラー・タイムアウト)なら例外。呼び出し側(Rust)をブロックしたままにしないため。
 * - API 28 以下(Android 9 以前)は触覚チャンネルの仕組み自体が無く、setHapticChannelsMuted も使えない。
 *   その場合は触覚の指定をせず、通常の音声として再生する(拒否して beep に落とすと、利用者が選んだ音が
 *   以前(rodio)より後退して鳴らなくなるため)。
 */
internal class HapticAudioPlayer {
    private val main = Handler(Looper.getMainLooper())
    private var current: Session? = null // メインスレッドからだけ触る

    fun play(file: File, hapticsEnabled: Boolean, onResult: (Throwable?) -> Unit) {
        main.post { start(file, hapticsEnabled, onResult) }
    }

    private fun start(file: File, hapticsEnabled: Boolean, onResult: (Throwable?) -> Unit) {
        current?.release() // 後勝ち。置き換えられた要求は成功として終える
        current = null
        // MediaPlayer() の生成は Session の初期化で行われる。ここで投げると、メインスレッドで捕まらずにアプリが
        // 落ちて、onResult も返らない。ここで捕まえて失敗として返す。
        val session = try {
            Session(file, hapticsEnabled, onResult)
        } catch (e: Exception) {
            onResult(e)
            return
        }
        current = session
        session.begin()
    }

    private inner class Session(
        private val file: File,
        private val hapticsEnabled: Boolean,
        private val onResult: (Throwable?) -> Unit,
    ) {
        private val player = MediaPlayer()
        private var source: FileDataSource? = null // setDataSource の前に失敗したときに、自分で閉じるため
        private var settled = false
        private var released = false
        private val timeout = Runnable {
            settle(IllegalStateException("MediaPlayer did not become ready within ${PREPARE_TIMEOUT_MS}ms"))
            release()
        }

        fun begin() {
            try {
                val attributes = AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_NOTIFICATION)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                // setHapticChannelsMuted は API 29(Android 10)以降。それ未満は触覚の指定なしで通常の音声として鳴らす
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    attributes.setHapticChannelsMuted(!hapticsEnabled)
                }
                player.setAudioAttributes(attributes.build())
                // ファイルを開く(メインスレッドでの open は軽い)。失敗(IOException)は、下の catch で失敗として返す
                // FileNotFoundException の文面にはフルパスが入るので、そのまま返さない(エラー文とログにフルパスを入れない)
                val dataSource = try {
                    FileDataSource(file)
                } catch (e: IOException) {
                    throw IllegalStateException("cannot open haptic audio file (${e.javaClass.simpleName})")
                }
                source = dataSource
                player.setDataSource(dataSource)
                player.setOnPreparedListener {
                    if (!released) {
                        try {
                            it.start()
                            settle(null)
                        } catch (e: Exception) {
                            // start() が投げても、メインスレッドで捕まらずにアプリが落ちないようにする
                            settle(e)
                            release()
                        }
                    }
                }
                player.setOnCompletionListener { release() }
                player.setOnErrorListener { _, what, extra ->
                    settle(IllegalStateException("MediaPlayer error what=$what extra=$extra"))
                    release()
                    true
                }
                main.postDelayed(timeout, PREPARE_TIMEOUT_MS)
                player.prepareAsync()
            } catch (e: Exception) {
                settle(e)
                release()
            }
        }

        /** 結果を 1 回だけ返す。2 回目以降は何もしない。 */
        private fun settle(error: Throwable?) {
            if (settled) return
            settled = true
            main.removeCallbacks(timeout)
            onResult(error)
        }

        fun release() {
            if (released) return
            released = true
            settle(null) // まだ結果を返していなければ(置き換えられたとき)成功として終える
            main.removeCallbacks(timeout)
            try {
                player.stop()
            } catch (_: IllegalStateException) {
                // 準備前などで stop できない状態。release だけすればよい
            }
            player.release()
            // MediaPlayer.release() が close() を呼ぶが、setDataSource の前に失敗した場合はここで閉じる(二重に閉じても害はない)
            try {
                source?.close()
            } catch (_: Exception) {
            }
            if (current === this) current = null
        }
    }

    /**
     * キャッシュのファイルを MediaPlayer に渡す(Issue #652)。Context が要らない。
     * ファイルは `begin()` で開いたままにするので、Rust 側の掃除でファイルが消えても、再生は最後まで読める。
     * `readAt` は MediaPlayer の別スレッドから呼ばれうるので、seek と read をひとまとめにして排他する。
     */
    private class FileDataSource(file: File) : MediaDataSource() {
        private val raf = RandomAccessFile(file, "r")
        // length() が失敗したら、開いたファイルを GC に任せず閉じる
        private val length = try {
            raf.length()
        } catch (e: IOException) {
            raf.close()
            throw e
        }

        override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
            if (position >= length) return -1
            synchronized(raf) {
                raf.seek(position)
                return raf.read(buffer, offset, size)
            }
        }

        override fun getSize(): Long = length

        override fun close() {
            raf.close()
        }
    }

    private companion object {
        const val PREPARE_TIMEOUT_MS = 5_000L
    }
}
