package com.godiegh.clipx

import android.animation.ValueAnimator
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewTreeObserver
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.TextView
import android.widget.Toast
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlin.math.hypot

/** Floating "tap to send" button. Call everything on the main thread. */
class FloatingClipButtonController(
    private val context: Context,
    private val platform: AndroidClipboardPlatform,
    private val scope: CoroutineScope,
) {
    private enum class Visual { IDLE, WORKING, SUCCESS, ERROR }

    private val windowManager = context.getSystemService(Context.WINDOW_SERVICE) as WindowManager
    private val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
    private val handler = Handler(Looper.getMainLooper())
    private val density = context.resources.displayMetrics.density
    private val sizePx = (BUTTON_DP * density).toInt()
    private val marginPx = (EDGE_MARGIN_DP * density).toInt()
    private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop

    private var root: FrameLayout? = null
    private var params: WindowManager.LayoutParams? = null
    private var busy = false
    private var settleAnimator: ValueAnimator? = null
    private var focusListener: ViewTreeObserver.OnWindowFocusChangeListener? = null
    private var focusTimeout: Runnable? = null
    private var resetVisual: Runnable? = null

    private var removeTarget: TextView? = null
    private var overTarget = false

    private fun showRemoveTarget() {
        if (removeTarget != null) return
        val view = TextView(context).apply {
            text = "✕"
            textSize = 26f
            gravity = Gravity.CENTER
            setTextColor(0xFFFFFFFF.toInt())
            contentDescription = "Drop here to turn off the floating button"
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(0xCC222222.toInt())
            }
        }
        val (w, h) = screenBounds()
        val lp = WindowManager.LayoutParams(
            sizePx * 5 / 4, sizePx * 5 / 4,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            flagsFor(focusable = false) or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = (w - sizePx * 5 / 4) / 2
            y = h - sizePx * 3
        }
        runCatching { windowManager.addView(view, lp) }.onSuccess { removeTarget = view }
    }

    private fun trackRemoveTarget(x: Int, y: Int) {
        val target = removeTarget ?: return
        val (w, h) = screenBounds()
        val dx = (x + sizePx / 2 - w / 2).toFloat()
        val dy = (y + sizePx / 2 - (h - sizePx * 3 + sizePx * 5 / 8)).toFloat()
        val over = hypot(dx, dy) < sizePx
        if (over && !overTarget) root?.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        overTarget = over
        target.scaleX = if (over) 1.25f else 1f
        target.scaleY = target.scaleX
    }

    private fun hideRemoveTarget() {
        removeTarget?.let { runCatching { windowManager.removeViewImmediate(it) } }
        removeTarget = null
        overTarget = false
    }

    /** Turns the button off. The overlay permission stays granted. */
    private fun turnOff() {
        FloatingButtonPrefs.setEnabled(context, false)
        hide()
        ClipxCoreForegroundService.requestFloatingTileUpdate(context)
        toast("Floating button turned off")
    }

    fun show() {
        if (root != null) return
        val view = buildView()
        val lp = WindowManager.LayoutParams(
            sizePx, sizePx,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            flagsFor(focusable = false),
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            title = "Clipx floating button"
        }
        placeFromSavedPosition(lp)
        try {
            windowManager.addView(view, lp)
        } catch (t: Throwable) {
            ClipxLog.w(TAG, "Could not add overlay", t)
            FloatingButtonPrefs.setEnabled(context, false)
            toast("Couldn't show the floating button")
            return
        }
        root = view
        params = lp
        setVisual(Visual.IDLE)
    }

    fun hide() {
        hideRemoveTarget()
        settleAnimator?.cancel()
        settleAnimator = null
        cancelFocusWait()
        handler.removeCallbacksAndMessages(null)
        busy = false
        root?.let { runCatching { windowManager.removeViewImmediate(it) } }
        root = null
        params = null
    }

    fun onConfigurationChanged() {
        val lp = params ?: return
        val view = root ?: return
        placeFromSavedPosition(lp)
        runCatching { windowManager.updateViewLayout(view, lp) }
    }

    // ---------- view ----------

    private fun buildView(): FrameLayout {
        val frame = FrameLayout(context)
        frame.background = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(0xFFFFFFFF.toInt())
            setStroke((2 * density).toInt(), RING_IDLE)
        }
        frame.elevation = 6 * density
        frame.contentDescription = "Send clipboard with Clipx"
        val pad = (3 * density).toInt()
        val icon = ImageView(context).apply {
            setImageResource(R.drawable.clipx_brand_mark)
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        frame.addView(
            icon,
            FrameLayout.LayoutParams(sizePx - 2 * pad, sizePx - 2 * pad)
                .apply { setMargins(pad, pad, pad, pad) })
        frame.setOnClickListener { onTap() }
        frame.setOnTouchListener(DragTouchListener())
        return frame
    }

    private fun setVisual(state: Visual) {
        val view = root ?: return
        val ring = when (state) {
            Visual.IDLE -> RING_IDLE
            Visual.WORKING -> RING_WORKING
            Visual.SUCCESS -> RING_SUCCESS
            Visual.ERROR -> RING_ERROR
        }
        (view.background as? GradientDrawable)?.setStroke((3 * density).toInt(), ring)
        view.animate().cancel()
        view.alpha = if (state == Visual.IDLE) IDLE_ALPHA else 1f
        val s = if (state == Visual.WORKING) 1.12f else 1f
        view.animate().scaleX(s).scaleY(s).setDuration(120).start()
    }

    private fun flashThenIdle(state: Visual) {
        setVisual(state)
        resetVisual?.let(handler::removeCallbacks)
        val r = Runnable { setVisual(Visual.IDLE) }
        resetVisual = r
        handler.postDelayed(r, RESULT_FLASH_MS)
    }

    // ---------- tap -> one-shot read ----------

    private fun onTap() {
        val view = root ?: return
        if (busy) return
        busy = true
        resetVisual?.let(handler::removeCallbacks)
        setVisual(Visual.WORKING)

        awaitWindowFocus(view) { focused ->
            ClipxLog.d(
                TAG,
                "focus=$focused sdk=${Build.VERSION.SDK_INT} oem=${Build.MANUFACTURER}"
            )
            if (!focused) {
                makeNonFocusable()
                finish(
                    Visual.ERROR,
                    "Couldn't read the clipboard from here. Open Clipx and try again."
                )
                return@awaitWindowFocus
            }
            readWithRetry(0) { items, accessDenied ->
                makeNonFocusable() // give focus straight back to the app underneath
                when {
                    accessDenied -> finish(Visual.ERROR, "Android blocked clipboard access.")
                    items.isEmpty() -> finish(Visual.ERROR, "Clipboard is empty")
                    else -> scope.launch {
                        val result = platform.sendItemsOnce(items)
                        handler.post {
                            when (result) {
                                is AndroidClipboardPlatform.OneShotResult.Sent ->
                                    finish(Visual.SUCCESS, "Sent to your devices")

                                is AndroidClipboardPlatform.OneShotResult.AlreadySent ->
                                    finish(Visual.SUCCESS, "Already sent")

                                is AndroidClipboardPlatform.OneShotResult.Unsupported ->
                                    finish(Visual.ERROR, "That clipboard content can't be sent")

                                is AndroidClipboardPlatform.OneShotResult.Failed ->
                                    finish(Visual.ERROR, result.message)
                            }
                        }
                    }
                }
            }
        }
    }

    private fun finish(state: Visual, message: String) {
        busy = false
        toast(message)
        flashThenIdle(state)
    }

    /**
     * A denied read returns an empty clip instead of throwing. hasPrimaryClip() needs no access,
     * so "has a clip but the read was empty" means denied (or not ready yet, hence the retries).
     */
    private fun readWithRetry(attempt: Int, done: (List<SystemClipboardItem>, Boolean) -> Unit) {
        val items = runCatching { AndroidClipboardPlatform.readPrimaryClipboard(context) }
            .getOrDefault(emptyList())
        val hasClip = runCatching { clipboard.hasPrimaryClip() }.getOrDefault(false)
        if (items.isEmpty() && hasClip && attempt < MAX_READ_ATTEMPTS) {
            handler.postDelayed({ readWithRetry(attempt + 1, done) }, READ_RETRY_DELAY_MS)
            return
        }
        done(items, items.isEmpty() && hasClip)
    }

    // ---------- focus ----------

    private fun flagsFor(focusable: Boolean): Int {
        val base = WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
        return if (focusable) {
            base or WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM // keeps keyboard from flickering
        } else {
            base or WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
        }
    }

    private fun awaitWindowFocus(view: View, onResult: (Boolean) -> Unit) {
        cancelFocusWait()
        var settled = false
        val listener = ViewTreeObserver.OnWindowFocusChangeListener { hasFocus ->
            if (hasFocus && !settled) {
                settled = true
                cancelFocusWait()
                onResult(true)
            }
        }
        focusListener = listener
        view.viewTreeObserver.addOnWindowFocusChangeListener(listener)
        val timeout = Runnable {
            if (!settled) {
                settled = true
                cancelFocusWait()
                onResult(false)
            }
        }
        focusTimeout = timeout
        handler.postDelayed(timeout, FOCUS_TIMEOUT_MS)
        applyFlags(focusable = true)
    }

    private fun cancelFocusWait() {
        focusTimeout?.let(handler::removeCallbacks)
        focusTimeout = null
        focusListener?.let { l ->
            root?.viewTreeObserver?.takeIf { it.isAlive }?.removeOnWindowFocusChangeListener(l)
        }
        focusListener = null
    }

    private fun makeNonFocusable() = applyFlags(focusable = false)

    private fun applyFlags(focusable: Boolean) {
        val lp = params ?: return
        val view = root ?: return
        lp.flags = flagsFor(focusable)
        runCatching { windowManager.updateViewLayout(view, lp) }
    }

    // ---------- position / drag ----------

    private fun screenBounds(): Pair<Int, Int> =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val b = windowManager.maximumWindowMetrics.bounds
            b.width() to b.height()
        } else {
            val dm = context.resources.displayMetrics
            dm.widthPixels to dm.heightPixels
        }

    private fun placeFromSavedPosition(lp: WindowManager.LayoutParams) {
        val (w, h) = screenBounds()
        val saved = FloatingButtonPrefs.position(context)
        lp.x = if (saved.dockRight) w - sizePx - marginPx else marginPx
        lp.y = (saved.yFraction * (h - sizePx)).toInt().coerceIn(0, (h - sizePx).coerceAtLeast(0))
    }

    private fun settleToEdge() {
        val lp = params ?: return
        val view = root ?: return
        val (w, h) = screenBounds()
        val dockRight = lp.x + sizePx / 2 > w / 2
        val targetX = if (dockRight) w - sizePx - marginPx else marginPx
        lp.y = lp.y.coerceIn(0, (h - sizePx).coerceAtLeast(0))
        FloatingButtonPrefs.savePosition(
            context,
            FloatingButtonPrefs.Position(dockRight, lp.y.toFloat() / (h - sizePx).coerceAtLeast(1)),
        )
        settleAnimator?.cancel()
        settleAnimator = ValueAnimator.ofInt(lp.x, targetX).apply {
            duration = 160
            addUpdateListener {
                lp.x = it.animatedValue as Int
                runCatching { windowManager.updateViewLayout(view, lp) }
            }
            start()
        }
    }

    private inner class DragTouchListener : View.OnTouchListener {
        private var longPressed = false
        private val longPressRunnable = Runnable {
            if (!dragging && !busy) {
                longPressed = true
                root?.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                openApp()
            }
        }
        private var downRawX = 0f
        private var downRawY = 0f
        private var startX = 0
        private var startY = 0
        private var dragging = false

        override fun onTouch(v: View, e: MotionEvent): Boolean {
            val lp = params ?: return false
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    settleAnimator?.cancel()
                    downRawX = e.rawX; downRawY = e.rawY
                    startX = lp.x; startY = lp.y
                    dragging = false
                    longPressed = false
                    handler.postDelayed(
                        longPressRunnable,
                        ViewConfiguration.getLongPressTimeout().toLong()
                    )
                    return true
                }

                MotionEvent.ACTION_MOVE -> {
                    val dx = e.rawX - downRawX
                    val dy = e.rawY - downRawY
                    if (!dragging && hypot(dx, dy) > touchSlop) {
                        dragging = true
                        handler.removeCallbacks(longPressRunnable)
                    }
                    if (dragging) {
                        val (w, h) = screenBounds()
                        lp.x = (startX + dx).toInt().coerceIn(0, (w - sizePx).coerceAtLeast(0))
                        lp.y = (startY + dy).toInt().coerceIn(0, (h - sizePx).coerceAtLeast(0))
                        runCatching { windowManager.updateViewLayout(v, lp) }
                        showRemoveTarget()
                        trackRemoveTarget(lp.x, lp.y)
                    }
                    return true
                }

                MotionEvent.ACTION_UP -> {
                    handler.removeCallbacks(longPressRunnable)
                    val remove = overTarget
                    hideRemoveTarget()
                    if (remove) handler.post { turnOff() }
                    else if (dragging) settleToEdge()
                    else if (!longPressed) v.performClick()
                    return true
                }

                MotionEvent.ACTION_CANCEL -> {
                    handler.removeCallbacks(longPressRunnable)
                    hideRemoveTarget()
                    if (dragging) settleToEdge()
                    return true
                }
            }
            return false
        }
    }

    private fun toast(message: String) {
        Toast.makeText(context.applicationContext, message, Toast.LENGTH_SHORT).show()
    }

    private fun openApp() {
        runCatching {
            context.startActivity(
                Intent(context, MainActivity::class.java).apply {
                    addFlags(
                        Intent.FLAG_ACTIVITY_NEW_TASK or
                                Intent.FLAG_ACTIVITY_SINGLE_TOP or
                                Intent.FLAG_ACTIVITY_CLEAR_TOP
                    )
                }
            )
        }
    }

    private companion object {
        const val TAG = "ClipxFloating"
        const val BUTTON_DP = 52
        const val EDGE_MARGIN_DP = 4
        const val IDLE_ALPHA = 0.88f
        const val FOCUS_TIMEOUT_MS = 500L
        const val READ_RETRY_DELAY_MS = 80L
        const val MAX_READ_ATTEMPTS = 3
        const val RESULT_FLASH_MS = 1200L
        const val RING_IDLE = 0xFFFFFFFF.toInt()
        const val RING_WORKING = 0xFF3B82F6.toInt()
        const val RING_SUCCESS = 0xFF2E9E5B.toInt()
        const val RING_ERROR = 0xFFD64545.toInt()
    }
}