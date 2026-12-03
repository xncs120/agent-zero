package dev.agentzero.runner

import android.accessibilityservice.AccessibilityService
import android.graphics.Bitmap
import android.os.SystemClock
import android.view.Display
import java.nio.ByteBuffer
import java.util.concurrent.Executor

open class Problem(message: String) : Exception(message)

/** Android wants more time between two screenshots. */
class TooSoon : Problem("Too soon after the last screenshot. Try again.")

/** A screenshot of the whole screen. */
class Shot(@JvmField val width: Int, @JvmField val height: Int, @JvmField val stride: Int, @JvmField val pixels: ByteBuffer, @JvmField val ms: Double)

/**
 * Takes a screenshot and hands it over on [executor]. Android allows one every 333 ms. [buffer] gives
 * the pixels a place of at least the given size, so a long run can use one buffer again and again.
 */
fun AccessibilityService.takeShot(executor: Executor, buffer: (Int) -> ByteBuffer = { ByteBuffer.allocateDirect(it) }, done: (Result<Shot>) -> Unit) {
    val start = SystemClock.elapsedRealtimeNanos()
    takeScreenshot(Display.DEFAULT_DISPLAY, executor, object : AccessibilityService.TakeScreenshotCallback {
        override fun onSuccess(result: AccessibilityService.ScreenshotResult) {
            done(runCatching { read(result, start, buffer) })
        }

        override fun onFailure(code: Int) {
            done(Result.failure(if (code == AccessibilityService.ERROR_TAKE_SCREENSHOT_INTERVAL_TIME_SHORT) TooSoon() else Problem(reason(code))))
        }
    })
}

private fun read(result: AccessibilityService.ScreenshotResult, start: Long, place: (Int) -> ByteBuffer): Shot = result.hardwareBuffer.use { buffer ->
    val onGpu = Bitmap.wrapHardwareBuffer(buffer, result.colorSpace) ?: throw Problem("Android returned an empty screenshot.")
    val bitmap = onGpu.copy(Bitmap.Config.ARGB_8888, false) ?: throw Problem("The screenshot can't be copied.")
    onGpu.recycle()
    val pixels = place(bitmap.rowBytes * bitmap.height).apply { clear() }
    bitmap.copyPixelsToBuffer(pixels)
    val shot = Shot(bitmap.width, bitmap.height, bitmap.rowBytes, pixels, (SystemClock.elapsedRealtimeNanos() - start) / 1e6)
    bitmap.recycle()
    shot
}

private fun reason(code: Int): String = when (code) {
    AccessibilityService.ERROR_TAKE_SCREENSHOT_INTERVAL_TIME_SHORT -> "Too soon after the last screenshot. Try again."
    AccessibilityService.ERROR_TAKE_SCREENSHOT_NO_ACCESSIBILITY_ACCESS -> "Android took the screenshot right away. Turn the service off and on."
    AccessibilityService.ERROR_TAKE_SCREENSHOT_SECURE_WINDOW -> "The app in front forbids screenshots."
    else -> "Android could not take a screenshot (code $code)."
}
