package dev.agentzero.runner

import android.accessibilityservice.AccessibilityService
import android.annotation.SuppressLint
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.os.SystemClock
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowManager
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import kotlin.math.abs
import kotlin.math.hypot

/**
 * The floating button and its menu. Each has its own small window, so the menu opens on the side
 * with room, is never taller than the screen, and scrolls when it has more. Main thread only.
 */
class FloatingPanel(private val service: AccessibilityService, buttons: List<Choice>) {
    /** A menu entry. [icon] is a drawable, or 0 for none. */
    class Choice(val text: String, val icon: Int, val action: () -> Unit)

    private val windows = service.getSystemService(WindowManager::class.java)
    private val density = service.resources.displayMetrics.density

    /** Shows the hand-coins icon, or a square while a script runs. */
    private val button = ImageView(service).apply {
        scaleType = ImageView.ScaleType.CENTER
    }
    private val message = TextView(service).apply {
        setTextColor(INK)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        setLineSpacing(0f, 1.1f)
        setPadding(dp(6), dp(4), dp(6), dp(6))
        visibility = View.GONE
    }
    private val choices = buttons.map { item(it.text, it.icon, it.action) }
    private val normal = LinearLayout(service).apply {
        orientation = LinearLayout.VERTICAL
        choices.forEach { addView(it, gap()) }
    }

    /** A list to choose from, like the scripts, shown instead of the normal buttons. */
    private val list = LinearLayout(service).apply {
        orientation = LinearLayout.VERTICAL
        visibility = View.GONE
    }
    private val content = LinearLayout(service).apply {
        orientation = LinearLayout.VERTICAL
        addView(message)
        addView(normal)
        addView(list)
    }
    private val menu = ScrollView(service).apply {
        setPadding(dp(5), dp(5), dp(5), dp(1))
        background = round(PANEL, 10f, LINE, 1)
        addView(content)
    }
    private val buttonPlace = place(dp(SIZE), dp(SIZE)).apply {
        x = dp(12)
        y = dp(90)
    }
    private val menuPlace = place(dp(WIDTH), WRAP_CONTENT).apply {
        flags = flags or WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH
    }
    private var buttonAdded = false
    private var menuAdded = false
    private var running = false
    private var onStop: () -> Unit = {}

    /** When a touch outside closed the menu. A tap on the button at that moment must not open it again. */
    private var closedAt = 0L

    /** The button is on screen, not closed. */
    val isOpen get() = buttonAdded

    init {
        paintButton()
        makeDraggable()
        closeOnOutsideTouch()
    }

    fun show() {
        if (!buttonAdded) {
            windows.addView(button, buttonPlace)
            buttonAdded = true
        }
        button.visibility = View.VISIBLE
        keepOnScreen()
    }

    /** Closes the button and the menu until [show]. */
    fun remove() {
        closeMenu()
        if (buttonAdded) windows.removeView(button)
        buttonAdded = false
    }

    /** Hides or shows everything without losing its place, for screenshots. */
    fun setVisible(visible: Boolean) {
        val v = if (visible) View.VISIBLE else View.INVISIBLE
        button.visibility = v
        menu.visibility = v
    }

    fun setBusy(busy: Boolean) {
        choices.forEach {
            it.isEnabled = !busy
            it.alpha = if (busy) 0.5f else 1f
        }
    }

    /** While a script runs, the button turns into a red Stop and the screen stays on. */
    fun setRunning(on: Boolean, stop: () -> Unit) {
        running = on
        onStop = stop
        closeMenu()
        paintButton()
        buttonPlace.flags = if (on) buttonPlace.flags or KEEP_ON else buttonPlace.flags and KEEP_ON.inv()
        if (buttonAdded) windows.updateViewLayout(button, buttonPlace)
    }

    /** Lets touches pass through, so the script's own taps never hit the button or the menu. */
    fun setTouchable(touchable: Boolean) {
        for (p in listOf(buttonPlace, menuPlace)) p.flags = if (touchable) p.flags and NOT_TOUCHABLE.inv() else p.flags or NOT_TOUCHABLE
        if (buttonAdded) windows.updateViewLayout(button, buttonPlace)
        if (menuAdded) windows.updateViewLayout(menu, menuPlace)
    }

    /** Opens the menu with a message on top. Empty text shows only the buttons. */
    fun say(text: String) {
        closeList()
        message.text = text
        message.visibility = if (text.isEmpty()) View.GONE else View.VISIBLE
        normal.visibility = if (running) View.GONE else View.VISIBLE
        openMenu()
    }

    /** A short note beside the Stop button while a script runs, or none. */
    fun note(text: String?) {
        if (!running) return
        if (text == null) return closeMenu()
        say(text)
    }

    /** Shows a list to choose from, with Back at the end. */
    fun choose(text: String, items: List<Pair<String, () -> Unit>>) {
        closeList()
        items.forEach { (label, action) ->
            list.addView(item(label, 0) {
                closeList()
                normal.visibility = View.VISIBLE
                action()
            }, gap())
        }
        list.addView(item("Back", R.drawable.az_back) { say("") }, gap())
        list.visibility = View.VISIBLE
        normal.visibility = View.GONE
        message.text = text
        message.visibility = View.VISIBLE
        openMenu()
        menu.scrollTo(0, 0)
    }

    private fun closeList() {
        list.removeAllViews()
        list.visibility = View.GONE
    }

    private fun openMenu() {
        if (!buttonAdded) return
        if (!menuAdded) {
            windows.addView(menu, menuPlace)
            menuAdded = true
        }
        menu.visibility = View.VISIBLE
        placeMenu()
    }

    private fun closeMenu() {
        closeList()
        if (menuAdded) windows.removeView(menu)
        menuAdded = false
    }

    /** Also called after the screen was turned. */
    fun keepOnScreen() {
        if (!buttonAdded) return
        val area = windows.currentWindowMetrics.bounds
        buttonPlace.x = buttonPlace.x.coerceIn(0, (area.width() - dp(SIZE)).coerceAtLeast(0))
        buttonPlace.y = buttonPlace.y.coerceIn(0, (area.height() - dp(SIZE)).coerceAtLeast(0))
        windows.updateViewLayout(button, buttonPlace)
        placeMenu()
    }

    /** Beside the button on the side with more room, as tall as it needs but never off the screen. */
    private fun placeMenu() {
        if (!menuAdded) return
        val area = windows.currentWindowMetrics.bounds
        val edge = dp(6)
        val inner = dp(WIDTH) - menu.paddingLeft - menu.paddingRight
        content.measure(View.MeasureSpec.makeMeasureSpec(inner, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED))
        val tall = content.measuredHeight + menu.paddingTop + menu.paddingBottom
        menuPlace.height = tall.coerceAtMost((area.height() - 2 * edge).coerceAtLeast(dp(60)))
        val onLeft = buttonPlace.x + dp(SIZE) / 2 > area.width() / 2
        val x = if (onLeft) buttonPlace.x - dp(WIDTH) - edge else buttonPlace.x + dp(SIZE) + edge
        menuPlace.x = x.coerceIn(0, (area.width() - dp(WIDTH)).coerceAtLeast(0))
        menuPlace.y = buttonPlace.y.coerceIn(edge, (area.height() - menuPlace.height - edge).coerceAtLeast(edge))
        windows.updateViewLayout(menu, menuPlace)
    }

    private fun paintButton() {
        // ImageView catches a drawable that fails to load, so this can't crash the service.
        button.setImageResource(if (running) R.drawable.az_stop else R.drawable.az_hand_coins)
        button.contentDescription = if (running) "Stop the script" else "Agent Zero menu"
        button.background = round(if (running) STOP else BUTTON, SIZE / 2f, if (running) STOP_RING else ACCENT, 2)
    }

    @SuppressLint("ClickableViewAccessibility") // only watches; touches still reach the list
    private fun closeOnOutsideTouch() {
        menu.setOnTouchListener { _, e ->
            if (e.actionMasked == MotionEvent.ACTION_OUTSIDE && !running) {
                closeMenu()
                closedAt = SystemClock.uptimeMillis()
            }
            false
        }
    }

    @SuppressLint("ClickableViewAccessibility") // a press without movement ends in performClick
    private fun makeDraggable() {
        val slop = ViewConfiguration.get(service).scaledTouchSlop
        var fromX = 0f
        var fromY = 0f
        var startX = 0
        var startY = 0
        var dragging = false
        button.setOnClickListener {
            when {
                running -> onStop()
                menuAdded -> closeMenu()
                SystemClock.uptimeMillis() - closedAt < 400 -> Unit // that touch just closed it
                else -> say("")
            }
        }
        button.setOnTouchListener { v, e ->
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    fromX = e.rawX
                    fromY = e.rawY
                    startX = buttonPlace.x
                    startY = buttonPlace.y
                    dragging = false
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = e.rawX - fromX
                    val dy = e.rawY - fromY
                    if (dragging || hypot(abs(dx), abs(dy)) > slop) {
                        dragging = true
                        buttonPlace.x = startX + dx.toInt()
                        buttonPlace.y = startY + dy.toInt()
                        keepOnScreen()
                    }
                }
                MotionEvent.ACTION_UP -> if (!dragging) v.performClick()
            }
            true
        }
    }

    private fun item(text: String, icon: Int, action: () -> Unit) = TextView(service).apply {
        this.text = text
        setTextColor(INK)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
        setPadding(dp(10), dp(7), dp(10), dp(7))
        gravity = Gravity.CENTER_VERTICAL
        // An icon that can't be drawn must not take the whole service down with it.
        if (icon != 0 && runCatching { setCompoundDrawablesRelativeWithIntrinsicBounds(icon, 0, 0, 0) }.isSuccess) {
            compoundDrawablePadding = dp(8)
        }
        background = RippleDrawable(ColorStateList.valueOf(ACCENT), round(ITEM, 6f, null, 0), null)
        setOnClickListener { action() }
    }

    private fun gap() = LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = dp(4) }

    private fun place(width: Int, height: Int) = WindowManager.LayoutParams(
        width,
        height,
        WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
        PixelFormat.TRANSLUCENT,
    ).apply {
        gravity = Gravity.TOP or Gravity.START
        layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
        title = "Agent Zero"
    }

    private fun round(fill: Int, radius: Float, line: Int?, lineDp: Int) = GradientDrawable().apply {
        setColor(fill)
        cornerRadius = radius * density
        line?.let { setStroke(dp(lineDp), it) }
    }

    private fun dp(v: Int) = (v * density).toInt()

    private companion object {
        /** The button, in dp. */
        const val SIZE = 40

        /** The menu, in dp. */
        const val WIDTH = 200
        const val KEEP_ON = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        const val NOT_TOUCHABLE = WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
        val INK = Color.parseColor("#E8E8EA")
        val PANEL = Color.parseColor("#F2161618")
        val LINE = Color.parseColor("#FF2E2E32")
        val ITEM = Color.parseColor("#FF242427")
        val BUTTON = Color.parseColor("#E6161618")
        val ACCENT = Color.parseColor("#FF3B82F6")
        val STOP = Color.parseColor("#E6B91C1C")
        val STOP_RING = Color.parseColor("#FFFCA5A5")
    }
}
