package dev.agentzero.runner

import android.accessibilityservice.AccessibilityService
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.res.Configuration
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityWindowInfo
import android.widget.Toast
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** Takes screenshots, taps and runs scripts while a game is in front. */
class RunnerService : AccessibilityService() {
    private val main = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()
    private var panel: FloatingPanel? = null
    private var busy = false

    /** The run going on. Only used on the main thread. */
    private var bridge: RunBridge? = null

    /** How the run ended, for the menu. Set on the run's thread, read on the main thread afterwards. */
    @Volatile
    private var lastEnd = ""

    /** The button was closed before the run, so it goes away again afterwards. */
    private var closedBeforeRun = false

    /** Which app a window belongs to, learned from the windows' own events. */
    private val owners = object : LinkedHashMap<Int, String>() {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<Int, String>) = size > 64
    }

    private val orders = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                ACTION_SHOW_BUTTON -> panel?.show()
                ACTION_STOP -> stopRun()
                ACTION_RUN -> startRun(
                    game = intent.getStringExtra("game").orEmpty(),
                    file = intent.getStringExtra("file").orEmpty(),
                    name = intent.getStringExtra("name").orEmpty(),
                    text = intent.getStringExtra("text"),
                    answers = intent.getStringExtra("answers").orEmpty(),
                    id = intent.getStringExtra("run"),
                    app = intent.getStringExtra("app").orEmpty(),
                    open = true,
                )
            }
        }
    }

    override fun onServiceConnected() {
        Diary.watchCrashes(this)
        Diary.write(this, "Service started. Agent Zero ${version()}, Android ${Build.VERSION.RELEASE}, ${Build.MANUFACTURER} ${Build.MODEL}")
        // A run that was going on when the service died is over.
        runningFile(this).delete()
        val filter = IntentFilter().apply {
            addAction(ACTION_SHOW_BUTTON)
            addAction(ACTION_RUN)
            addAction(ACTION_STOP)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(orders, filter, RECEIVER_NOT_EXPORTED)
        } else {
            @Suppress("UnspecifiedRegisterReceiverFlag")
            registerReceiver(orders, filter)
        }
        val menu = listOf(
            FloatingPanel.Choice("Run script", R.drawable.az_play, ::pickScript),
            FloatingPanel.Choice("Screenshot", R.drawable.az_camera, ::screenshot),
            FloatingPanel.Choice("Close", R.drawable.az_close, ::closeButton),
        )
        panel = FloatingPanel(this, menu).also { it.show() }
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent) {
        val app = event.packageName?.toString() ?: return
        // Our own floating button sends these events too.
        if (event.eventType != AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED || app == packageName) return
        synchronized(owners) { owners[event.windowId] = app }
    }

    /**
     * The app the user sees and plays, asked from Android right now: the focused app window, else
     * the top app window. Empty when Android won't say. Works from any thread.
     */
    fun appInFront(): String {
        val open = runCatching { windows }.getOrNull().orEmpty()
        val apps = open.filter { it.type == AccessibilityWindowInfo.TYPE_APPLICATION }.sortedByDescending { it.layer }
        val focused = open.firstOrNull { it.isFocused }
        val window = when {
            focused?.type == AccessibilityWindowInfo.TYPE_APPLICATION -> focused
            apps.isNotEmpty() -> apps.first()
            // Only system windows, like the notification shade over everything.
            else -> focused ?: return ""
        }
        return packageOf(window)
    }

    /** Every app with a window on screen, for the diary. */
    fun onScreen(): String = runCatching { windows }.getOrNull().orEmpty()
        .joinToString(", ") { w -> packageOf(w).ifEmpty { "?" } + (if (w.isFocused) " (focused)" else "") + " type ${w.type}" }

    private fun packageOf(window: AccessibilityWindowInfo): String {
        // 0: fetch the window itself and nothing inside it.
        val root = runCatching { if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) window.getRoot(0) else window.root }.getOrNull()
        root?.packageName?.toString()?.takeIf { it.isNotEmpty() }?.let { return it }
        return synchronized(owners) { owners[window.id] }.orEmpty()
    }

    override fun onInterrupt() {}

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        // The new screen size is only known a moment later.
        main.postDelayed({ panel?.keepOnScreen() }, 300)
    }

    override fun onUnbind(intent: Intent?): Boolean {
        stopRun()
        panel?.remove()
        panel = null
        runCatching { unregisterReceiver(orders) }
        Diary.write(this, "Service stopped.")
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        worker.shutdown()
        super.onDestroy()
    }

    private fun closeButton() {
        panel?.remove()
        Toast.makeText(this, "Floating button closed. Show it again from the Agent Zero app.", Toast.LENGTH_LONG).show()
    }

    /** Runs one job at a time with the floating button out of the picture. */
    private fun job(work: (finish: (String) -> Unit) -> Unit) {
        if (busy || bridge != null) return
        busy = true
        panel?.setBusy(true)
        panel?.setVisible(false)
        var over = false
        fun close(text: String) {
            if (over) return
            over = true
            busy = false
            panel?.setBusy(false)
            panel?.setVisible(true)
            panel?.say(text)
        }
        // Without this, a screenshot that never comes back would leave the button hidden for good.
        val giveUp = Runnable { close("Android did not answer in time. Try again.") }
        main.postDelayed(giveUp, 15_000)
        val finish: (String) -> Unit = { text ->
            main.post {
                main.removeCallbacks(giveUp)
                close(text)
            }
        }
        // Give the screen time to redraw without the button.
        main.postDelayed({ runCatching { work(finish) }.onFailure { finish(describe(it)) } }, 150)
    }

    private fun describe(e: Throwable): String {
        Log.e(TAG, "job failed", e)
        Diary.write(this, "Problem: ${e.stackTraceToString().take(2000)}")
        return if (e is Problem) e.message.orEmpty() else "Something went wrong: $e"
    }

    private fun save(shot: Shot, file: File) {
        Native.savePng(shot.pixels, shot.width, shot.height, shot.stride, file.path)?.let { throw Problem(it) }
    }

    /** Screenshots go into the folder of the game in front, never into a shared one. */
    private fun screenshot() {
        val app = appInFront()
        if (app.isEmpty() || app == packageName) return panel?.say("Open the game first, then press Screenshot.") ?: Unit
        val games = runCatching { JSONArray(Native.gamesFor(Storage.folder(this).path, app)) }.getOrElse { JSONArray() }
        when (games.length()) {
            0 -> panel?.say("No game in AgentZero is set up for ${appName(app)}. In the app, add the game or press Edit on it and choose this app.")
            1 -> shootInto(games.getJSONObject(0))
            else -> panel?.choose("Which game is this for?", (0 until games.length()).map { i -> games.getJSONObject(i).let { g -> g.getString("name") to { shootInto(g) } } })
        }
    }

    private fun shootInto(game: JSONObject) = job { finish ->
        takeShot(worker) { result ->
            val text = runCatching {
                val shot = result.getOrThrow()
                save(shot, File(game.getString("dir"), "shots/${stamp()}.png"))
                "Screenshot saved for ${game.getString("name")}, ${shot.width}×${shot.height}."
            }
            finish(text.getOrElse { describe(it) })
        }
    }

    // -------------------------------------------------------------------- running scripts

    fun runOnMain(work: () -> Unit) {
        main.post(work)
    }

    /** A note beside the Stop button, or none. Works from any thread. */
    fun note(text: String?) {
        main.post { panel?.note(text) }
    }

    /** Waits until Android has the change, so a tap right after it is not caught. */
    fun letTouchesThrough(through: Boolean) {
        val done = CountDownLatch(1)
        main.post {
            panel?.setTouchable(!through)
            done.countDown()
        }
        done.await(2, TimeUnit.SECONDS)
        if (through) Thread.sleep(30)
    }

    /** The scripts of the game in front. */
    private fun pickScript() {
        if (bridge != null) return
        val app = appInFront()
        if (app.isEmpty() || app == packageName) return panel?.say("Open the game first, then press Run script.") ?: Unit
        val list = runCatching { JSONArray(Native.scriptsFor(Storage.folder(this).path, app)) }.getOrElse { JSONArray() }
        if (list.length() == 0) {
            return panel?.say("No game in Agent Zero is set up for ${appName(app)}. In the app, press Edit on that game and choose this app.") ?: Unit
        }
        val games = (0 until list.length()).map { list.getJSONObject(it).getString("game") }.toSet()
        val items = (0 until list.length()).map { i ->
            val o = list.getJSONObject(i)
            val name = o.getString("name")
            val bad = o.getInt("problems") > 0
            val label = (if (games.size > 1) "${o.getString("gameName")}: $name" else name) + if (bad) " (has mistakes)" else ""
            label to {
                if (bad) panel?.say("$name has mistakes. Fix them in the app first.")
                else startRun(o.getString("game"), o.getString("file"), name, null, "", null, app, open = false)
                Unit
            }
        }
        panel?.choose("Which script? Its questions get their usual answers.", items)
    }

    private fun startRun(game: String, file: String, name: String, text: String?, answers: String, id: String?, app: String, open: Boolean) {
        val run = id ?: "${stamp()}-$game"
        Diary.write(this, "Run $file of $game in $app, started from ${if (open) "the app" else "the button"}.")
        if (bridge != null) return refuse(run, file, "A script is already running.")
        if (app.isEmpty()) return refuse(run, file, "This game has no phone app. In the app, press Edit on the game and choose it.")
        val launch = if (open) packageManager.getLaunchIntentForPackage(app) else null
        if (open && launch == null) return refuse(run, file, "${appName(app)} is not installed, or Agent Zero can't open it.")
        val base = Storage.folder(this).path
        val found = runCatching { JSONObject(Native.scriptText(base, game, file)) }.getOrElse { return refuse(run, file, describe(it)) }
        if (found.has("error")) return refuse(run, file, found.getString("error"))
        val stamp = stamp()
        val log = Native.logPath(base, game, stamp, file, ".log")
        val picture = Native.logPath(base, game, stamp, file, ".png")
        runningFile(this).writeText(JSONObject().put("id", run).put("game", game).put("file", file).put("name", name).toString())
        lastEnd = ""
        val b = RunBridge(this, app, appName(app)) { json -> onEvent(json) }
        bridge = b
        // Stop must be at hand, even when the button was closed.
        closedBeforeRun = panel?.isOpen == false
        panel?.show()
        panel?.setRunning(true) { stopRun() }
        if (launch != null) {
            runCatching { startActivity(launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.onFailure { Diary.write(this, "Could not open $app: $it") }
        }
        val script = text ?: found.getString("text")
        val dir = found.getString("dir")
        // The engine and its formulas need more stack than a thread gets by default.
        Thread(null, {
            val problem = runCatching { Native.run(b, dir, file, script, answers, run, log, picture) }.getOrElse { describe(it) }
            if (problem != null) onEvent(failed(run, file, problem))
            b.close()
            main.post { finishRun() }
        }, "agent-zero-run", 32L * 1024 * 1024).start()
    }

    private fun finishRun() {
        bridge = null
        runningFile(this).delete()
        val text = lastEnd.ifEmpty { "The script ended." }
        Diary.write(this, "Run ended: $text")
        panel?.setRunning(false) {}
        if (closedBeforeRun) {
            panel?.remove()
            Toast.makeText(this, text, Toast.LENGTH_LONG).show()
        } else {
            panel?.say(text)
        }
    }

    private fun stopRun() {
        bridge?.let {
            it.stopped = true
            Native.stop()
        }
    }

    /** Remembers how it ended and passes everything on to the app. Works from any thread. */
    private fun onEvent(json: String) {
        runCatching {
            val e = JSONObject(json).getJSONObject("event")
            when (e.getString("kind")) {
                "finished" -> lastEnd = e.getString("text")
                "stopped" -> lastEnd = "Stopped."
                "failed" -> lastEnd = "Failed: " + e.getString("text")
            }
        }
        sendBroadcast(Intent(ACTION_EVENT).setPackage(packageName).putExtra("json", json))
    }

    /** A run that can't start. The app hears it as a run that failed at once. */
    private fun refuse(run: String, file: String, text: String) {
        Diary.write(this, "Refused: $text")
        panel?.say(text)
        sendBroadcast(Intent(ACTION_EVENT).setPackage(packageName).putExtra("json", failed(run, file, text)))
    }

    private fun failed(run: String, file: String, text: String) =
        JSONObject().put("run", run).put("at", 0).put("event", JSONObject().put("kind", "failed").put("file", file).put("line", 1).put("text", text)).toString()

    /** The name people know an app by. */
    fun appName(app: String): String = runCatching {
        packageManager.getApplicationLabel(packageManager.getApplicationInfo(app, 0)).toString()
    }.getOrDefault(app.ifEmpty { "unknown" })

    private fun version() = runCatching { packageManager.getPackageInfo(packageName, 0).versionName }.getOrNull() ?: "?"

    private fun stamp() = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date())

    companion object {
        const val ACTION_SHOW_BUTTON = "dev.agentzero.runner.SHOW_BUTTON"
        const val ACTION_RUN = "dev.agentzero.runner.RUN"
        const val ACTION_STOP = "dev.agentzero.runner.STOP"

        /** From the service to the app: one event of the run, as JSON. */
        const val ACTION_EVENT = "dev.agentzero.runner.EVENT"
        private const val TAG = "AgentZero"

        /** Says which script runs, so the app can tell. Both processes share this folder. */
        fun runningFile(context: Context) = File(context.filesDir, "running.json")
    }
}
