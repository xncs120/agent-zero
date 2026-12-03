package dev.agentzero.runner

import android.content.Context
import android.os.Environment
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

object Storage {
    fun filesAllowed(): Boolean = Environment.isExternalStorageManager()

    /** The shared folder when allowed, otherwise one that only this app can use. */
    fun folder(context: Context): File {
        val base = if (filesAllowed()) Environment.getExternalStorageDirectory() else context.getExternalFilesDir(null) ?: context.filesDir
        return File(base, "AgentZero")
    }
}

/**
 * What the service did, in AgentZero/service-log.txt. Nobody can read Android's own log without a
 * computer, so this is what to look at when something goes wrong on the phone.
 */
object Diary {
    private const val MAX = 200_000
    private val time = SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.US)
    private var watching = false

    @Synchronized
    fun write(context: Context, text: String) {
        runCatching {
            val file = File(Storage.folder(context), "service-log.txt")
            file.parentFile?.mkdirs()
            if (file.length() > MAX) file.writeText(file.readText().takeLast(MAX / 2))
            file.appendText("${time.format(Date())}  $text\n")
        }
    }

    /** Writes a crash down before Android closes the service. */
    @Synchronized
    fun watchCrashes(context: Context) {
        if (watching) return
        watching = true
        val app = context.applicationContext
        val before = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, e ->
            write(app, "CRASH in ${thread.name}: ${e.stackTraceToString().take(6000)}")
            before?.uncaughtException(thread, e)
        }
    }
}
