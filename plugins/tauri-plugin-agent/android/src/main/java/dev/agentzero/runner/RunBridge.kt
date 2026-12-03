package dev.agentzero.runner

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.graphics.Path
import android.os.SystemClock
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/**
 * What the engine calls while a script runs, always from the run's own thread. Problems are
 * thrown as [Problem] and end up as the script's failure text.
 */
class RunBridge(
    private val service: RunnerService,
    /** The game's package. Nothing is done while another app is in front. */
    private val app: String,
    private val gameName: String,
    private val onEvent: (String) -> Unit,
) {
    @Volatile
    var stopped = false
    private val shots = Executors.newSingleThreadExecutor()
    private var lastShot = 0L

    /** One buffer for all screenshots. The engine copies each one before asking for the next. */
    private var pixels: ByteBuffer? = null

    /** What was in front last time it was not the game, to tell only about changes. */
    private var other = ""

    /** Waits until the game is in front, so taps never land in another app. */
    private fun waitForGame() {
        val start = SystemClock.elapsedRealtime()
        while (true) {
            if (stopped) throw Problem("Stopped.")
            val front = service.appInFront()
            if (front == app || front.isEmpty()) break
            if (front != other) {
                other = front
                service.note("Waiting for $gameName to be in front.\nIn front now: ${service.appName(front)}")
                Diary.write(service, "Waiting for $app. In front: $front. On screen: ${service.onScreen()}")
            }
            if (SystemClock.elapsedRealtime() - start > 120_000) {
                throw Problem("$gameName was not in front for 2 minutes, so the script stopped. In front: ${service.appName(front)} ($front).")
            }
            Thread.sleep(400)
        }
        if (other.isNotEmpty()) {
            other = ""
            service.note(null)
        }
    }

    fun grab(): Shot {
        waitForGame()
        var tries = 0
        while (true) {
            // Android allows one screenshot every 333 ms.
            val wait = lastShot + 340 - SystemClock.elapsedRealtime()
            if (wait > 0) Thread.sleep(wait)
            var result: Result<Shot>? = null
            val done = CountDownLatch(1)
            lastShot = SystemClock.elapsedRealtime()
            service.takeShot(shots, ::buffer) {
                result = it
                done.countDown()
            }
            if (!done.await(10, TimeUnit.SECONDS)) throw Problem("Android did not send a screenshot in time.")
            val r = result!!
            if (r.exceptionOrNull() is TooSoon && ++tries < 3) continue
            return r.getOrThrow()
        }
    }

    private fun buffer(size: Int): ByteBuffer = pixels?.takeIf { it.capacity() >= size } ?: ByteBuffer.allocateDirect(size).also { pixels = it }

    fun tap(x: Float, y: Float, ms: Long) {
        gesture(Path().apply { moveTo(x, y) }, ms)
    }

    fun swipe(x1: Float, y1: Float, x2: Float, y2: Float, ms: Long) {
        gesture(
            Path().apply {
                moveTo(x1, y1)
                lineTo(x2, y2)
            },
            ms,
        )
    }

    private fun gesture(path: Path, ms: Long) {
        waitForGame()
        val g = GestureDescription.Builder().addStroke(GestureDescription.StrokeDescription(path, 0, ms.coerceIn(1, 59_000))).build()
        var ok = false
        val done = CountDownLatch(1)
        // The floating button must not catch the tap.
        service.letTouchesThrough(true)
        try {
            service.runOnMain {
                val sent = service.dispatchGesture(
                    g,
                    object : AccessibilityService.GestureResultCallback() {
                        override fun onCompleted(d: GestureDescription) {
                            ok = true
                            done.countDown()
                        }

                        override fun onCancelled(d: GestureDescription) = done.countDown()
                    },
                    null,
                )
                if (!sent) done.countDown()
            }
            if (!done.await(ms + 5_000, TimeUnit.MILLISECONDS)) throw Problem("Android did not confirm the tap.")
        } finally {
            service.letTouchesThrough(false)
        }
        if (!ok) throw Problem("Android cancelled the tap. Is the screen locked?")
    }

    fun key(name: String) {
        val action = when (name.lowercase()) {
            "back" -> AccessibilityService.GLOBAL_ACTION_BACK
            "home" -> AccessibilityService.GLOBAL_ACTION_HOME
            "recents" -> AccessibilityService.GLOBAL_ACTION_RECENTS
            "notifications" -> AccessibilityService.GLOBAL_ACTION_NOTIFICATIONS
            else -> throw Problem("Phones only have the keys back, home, recents and notifications, not '$name'.")
        }
        if (name.lowercase() != "home") waitForGame()
        if (!service.performGlobalAction(action)) throw Problem("Android refused the '$name' key.")
    }

    fun event(json: String) = onEvent(json)

    fun close() = shots.shutdown()
}
