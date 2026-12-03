package dev.agentzero.runner

import java.nio.ByteBuffer

/** The Rust engine. Pixels are RGBA in a direct buffer. */
object Native {
    init {
        System.loadLibrary("runner_jni")
    }

    /** Null on success, otherwise what went wrong. */
    @JvmStatic
    external fun savePng(pixels: ByteBuffer, width: Int, height: Int, stride: Int, file: String): String?

    /** Runs a script until it ends, calling [bridge] on this thread. Null, or why it could not start. */
    @JvmStatic
    external fun run(bridge: RunBridge, dir: String, file: String, text: String, answers: String, run: String, log: String, picture: String): String?

    @JvmStatic
    external fun stop()

    /** JSON list of {game, gameName, file, name, problems} for the games set up for [app]. */
    @JvmStatic
    external fun scriptsFor(base: String, app: String): String

    /** JSON list of {game, name, dir} for the games set up for [app]. */
    @JvmStatic
    external fun gamesFor(base: String, app: String): String

    /** JSON {dir, text} or {error}. */
    @JvmStatic
    external fun scriptText(base: String, game: String, file: String): String

    @JvmStatic
    external fun logPath(base: String, game: String, stamp: String, file: String, ext: String): String
}
