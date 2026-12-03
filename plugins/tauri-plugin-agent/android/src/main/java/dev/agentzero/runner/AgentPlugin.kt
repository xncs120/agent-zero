package dev.agentzero.runner

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.IntentFilter
import android.webkit.WebView
import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.Settings
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File

@InvokeArg
class PageArgs {
    var page: String = ""
}

@InvokeArg
class FolderArgs {
    var path: String = ""
}

@InvokeArg
class RunArgs {
    var game: String = ""
    var file: String = ""
    var name: String = ""
    var text: String? = null
    /** JSON object. */
    var answers: String = ""
    var run: String = ""
    var app: String = ""
}

/** What the app's Rust code asks of Android. */
@TauriPlugin
class AgentPlugin(private val activity: Activity) : Plugin(activity) {
    private val service = ComponentName(activity, RunnerService::class.java)

    /** Runs the service has said something about, so Run knows it was heard. */
    private val heard = java.util.Collections.newSetFromMap(java.util.concurrent.ConcurrentHashMap<String, Boolean>())

    /** The run's events, sent by the service from its own process. */
    private val events = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val json = intent.getStringExtra("json") ?: return
            runCatching {
                val message = JSObject(json)
                heard.add(message.getString("run"))
                trigger("run", message)
            }
        }
    }

    override fun load(webView: WebView) {
        super.load(webView)
        val filter = IntentFilter(RunnerService.ACTION_EVENT)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            activity.registerReceiver(events, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            @Suppress("UnspecifiedRegisterReceiverFlag")
            activity.registerReceiver(events, filter)
        }
    }

    // Tauri still calls this one when the app closes.
    @Suppress("OVERRIDE_DEPRECATION")
    override fun onDestroy() {
        runCatching { activity.unregisterReceiver(events) }
    }

    @Command
    fun startRun(invoke: Invoke) {
        if (!serviceOn()) return invoke.reject("Turn the Agent Zero service on first. The phone setup on the Games page shows how.")
        if (RunnerService.runningFile(activity).exists()) return invoke.reject("A script is already running. Stop it with the red button first.")
        val a = invoke.parseArgs(RunArgs::class.java)
        val intent = Intent(RunnerService.ACTION_RUN).setPackage(activity.packageName)
            .putExtra("game", a.game).putExtra("file", a.file).putExtra("name", a.name).putExtra("answers", a.answers)
            .putExtra("run", a.run).putExtra("app", a.app)
        a.text?.let { intent.putExtra("text", it) }
        heard.remove(a.run)
        activity.sendBroadcast(intent)
        // The service answers by noting the run as running, or with an event, like a refusal.
        val running = RunnerService.runningFile(activity)
        Thread {
            val until = SystemClock.elapsedRealtime() + 5_000
            while (SystemClock.elapsedRealtime() < until) {
                val id = runCatching { org.json.JSONObject(running.readText()).optString("id") }.getOrNull()
                if (id == a.run || heard.contains(a.run)) return@Thread invoke.resolve()
                Thread.sleep(100)
            }
            invoke.reject("The Agent Zero service did not answer. Turn it off and on again in Accessibility settings, then try again.")
        }.start()
    }

    @Command
    fun stopRun(invoke: Invoke) {
        activity.sendBroadcast(Intent(RunnerService.ACTION_STOP).setPackage(activity.packageName))
        invoke.resolve()
    }

    /** The run going on, or an empty object. */
    @Command
    fun runStatus(invoke: Invoke) {
        val f = RunnerService.runningFile(activity)
        val info = runCatching { JSObject(f.readText()) }.getOrNull()
        invoke.resolve(JSObject().put("run", info ?: org.json.JSONObject.NULL))
    }

    private fun serviceOn(): Boolean {
        val on = Settings.Secure.getString(activity.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES) ?: return false
        return on.split(':').any { ComponentName.unflattenFromString(it) == service }
    }

    @Command
    fun status(invoke: Invoke) {
        val maker = Build.MANUFACTURER.replaceFirstChar { it.uppercase() }
        invoke.resolve(
            JSObject()
                .put("folder", Storage.folder(activity).path)
                .put("filesAllowed", Storage.filesAllowed())
                .put("serviceOn", serviceOn())
                .put("android", Build.VERSION.RELEASE)
                .put("device", if (Build.MODEL.startsWith(maker, true)) Build.MODEL else "$maker ${Build.MODEL}"),
        )
    }

    @Command
    fun openSettings(invoke: Invoke) {
        val app = Uri.fromParts("package", activity.packageName, null)
        val intent = when (invoke.parseArgs(PageArgs::class.java).page) {
            "files" -> Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, app)
            "app" -> Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, app)
            "service" -> Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS).apply {
                // Many phones use this to scroll to the right entry; others ignore it.
                val key = service.flattenToString()
                putExtra(":settings:fragment_args_key", key)
                putExtra(":settings:show_fragment_args", Bundle().apply { putString(":settings:fragment_args_key", key) })
            }
            else -> return invoke.reject("There is no such settings page.")
        }
        start(invoke, intent, "This phone has no such settings page.")
    }

    @Command
    fun openFolder(invoke: Invoke) {
        if (!Storage.filesAllowed()) return invoke.reject("Allow file access first.")
        val base = Storage.folder(activity)
        val dir = File(invoke.parseArgs(FolderArgs::class.java).path)
        if (dir != base && !dir.startsWith(base)) return invoke.reject("That folder does not belong to Agent Zero.")
        dir.mkdirs()
        val inside = dir.relativeTo(Environment.getExternalStorageDirectory()).path
        val folder = DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:$inside")
        val intent = Intent(Intent.ACTION_VIEW)
            .setDataAndType(folder, DocumentsContract.Document.MIME_TYPE_DIR)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        start(invoke, intent, "This phone has no app that can open folders. Look for AgentZero in your file manager.")
    }

    @Command
    fun listApps(invoke: Invoke) {
        val packages = activity.packageManager
        val home = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        val found = packages.queryIntentActivities(home, 0)
            .map { it.loadLabel(packages).toString() to it.activityInfo.packageName }
            .filter { it.second != activity.packageName }
            .distinctBy { it.second }
            .sortedBy { it.first.lowercase() }
        val list = JSArray()
        found.forEach { (name, app) -> list.put(JSObject().put("name", name).put("app", app)) }
        invoke.resolve(JSObject().put("apps", list))
    }

    @Command
    fun showButton(invoke: Invoke) {
        if (!serviceOn()) return invoke.reject("Turn the Agent Zero service on first.")
        activity.sendBroadcast(Intent(RunnerService.ACTION_SHOW_BUTTON).setPackage(activity.packageName))
        invoke.resolve()
    }

    private fun start(invoke: Invoke, intent: Intent, missing: String) {
        try {
            activity.startActivity(intent)
            invoke.resolve()
        } catch (e: ActivityNotFoundException) {
            invoke.reject(missing)
        } catch (e: SecurityException) {
            invoke.reject(missing)
        }
    }
}
