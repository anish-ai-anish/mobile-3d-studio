package com.mobile3dstudio

import android.app.Activity
import android.content.res.Configuration
import android.opengl.GLSurfaceView
import android.os.Bundle
import android.util.Log
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10
import kotlin.math.hypot

/**
 * Mobile 3D Studio host activity.
 *
 * Goals:
 *  - never crash on launch: native library loading is guarded and every native call is wrapped;
 *  - usable with touch (one-finger orbit, two-finger pinch zoom + pan, tap-friendly buttons);
 *  - usable with a mouse (left-drag orbit, right/middle-drag pan, wheel zoom, hover safe);
 *  - usable with a keyboard (arrow keys orbit, +/- zoom, R reset, Space pause spin, focusable UI);
 *  - Android 10 (API 29) / Redmi 9 Prime friendly: GL ES 3, configChanges, soft-input safe.
 */
class MainActivity : Activity() {

    private lateinit var surfaceView: GLSurfaceView
    private lateinit var spinButton: Button
    private var spinning = true

    // --- touch / mouse tracking state (UI thread only) ---
    private var lastX = 0f
    private var lastY = 0f
    private var lastPinchDist = -1f
    private var lastPinchMidX = 0f
    private var lastPinchMidY = 0f

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val root = FrameLayout(this).apply {
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
            fitsSystemWindows = true
            isFocusable = true
            isFocusableInTouchMode = true
        }

        surfaceView = GLSurfaceView(this).apply {
            setEGLContextClientVersion(3)
            preserveEGLContextOnPause = false
            setRenderer(NativeRenderer())
            renderMode = GLSurfaceView.RENDERMODE_CONTINUOUSLY
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
            // Make the viewport usable with touch AND hardware mouse/keyboard.
            isFocusable = true
            isFocusableInTouchMode = true
            isClickable = true
            isLongClickable = false
            setOnTouchListener { v, event -> handlePointer(v, event) }
            setOnGenericMotionListener { _, event -> handleGenericMotion(event) }
            setOnHoverListener { _, _ -> true }
            setOnKeyListener { _, keyCode, event -> handleKey(keyCode, event) }
        }

        root.addView(surfaceView)

        val controls = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            isFocusable = false
            layoutParams = FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL,
            ).apply { bottomMargin = dp(16) }
            setPadding(dp(8), dp(8), dp(8), dp(8))
        }

        val resetButton = makeButton(label = "Reset view", description = "Reset camera") { safeResetCamera() }
        spinButton = makeButton(label = "Pause spin", description = "Pause automatic rotation") { toggleSpin() }

        controls.addView(resetButton)
        controls.addView(View(this).apply { layoutParams = LinearLayout.LayoutParams(dp(8), 1) })
        controls.addView(spinButton)

        root.addView(controls)
        setContentView(root)

        applyWindowInsets(root)
        root.post { surfaceView.requestFocus() }
    }

    // ---------------- input: touch + mouse ----------------

    private fun handlePointer(v: View, e: MotionEvent): Boolean {
        val count = e.pointerCount
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                v.parent?.requestDisallowInterceptTouchEvent(true)
                lastX = e.x
                lastY = e.y
                lastPinchDist = -1f
                v.requestFocus()
                return true
            }

            MotionEvent.ACTION_POINTER_DOWN -> {
                if (count >= 2) {
                    lastPinchDist = pinchDist(e)
                    lastPinchMidX = pinchMidX(e)
                    lastPinchMidY = pinchMidY(e)
                }
                return true
            }

            MotionEvent.ACTION_MOVE -> {
                if (count >= 2) {
                    val d = pinchDist(e)
                    val mx = pinchMidX(e)
                    val my = pinchMidY(e)
                    if (lastPinchDist > 0.001f) {
                        if (d > 0.001f) safeZoom(d / lastPinchDist)            // spread -> zoom in
                        safePan(mx - lastPinchMidX, my - lastPinchMidY)        // two-finger pan
                    }
                    lastPinchDist = d
                    lastPinchMidX = mx
                    lastPinchMidY = my
                } else {
                    val x = e.x
                    val y = e.y
                    val dx = x - lastX
                    val dy = y - lastY
                    lastX = x
                    lastY = y
                    if (isMousePan(e)) safePan(dx, dy)                         // right/middle mouse drag
                    else safeOrbit(dx, dy)                                     // one-finger / left-drag orbit
                }
                return true
            }

            MotionEvent.ACTION_POINTER_UP -> {
                lastPinchDist = -1f
                // keep single-pointer tracking smooth after a pinch
                if (count >= 1) {
                    val upIndex = e.actionIndex
                    val remaining = if (upIndex == 0 && count >= 2) 1 else 0
                    lastX = e.getX(remaining)
                    lastY = e.getY(remaining)
                }
                return true
            }

            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                lastPinchDist = -1f
                v.parent?.requestDisallowInterceptTouchEvent(false)
                return true
            }
        }
        return true
    }

    private fun handleGenericMotion(e: MotionEvent): Boolean {
        // Mouse wheel / trackpad scroll -> zoom. Safe no-op for sources that don't send it.
        if (e.actionMasked == MotionEvent.ACTION_SCROLL) {
            val vscroll = e.getAxisValue(MotionEvent.AXIS_SCROLL)
            val hscroll = e.getAxisValue(MotionEvent.AXIS_HSCROLL)
            val factor = 1.0f + vscroll * 0.10f + hscroll * 0.05f
            safeZoom(factor)
            return true
        }
        // Mouse hover / movement must never crash; just consume.
        return true
    }

    // ---------------- input: keyboard ----------------

    private fun handleKey(keyCode: Int, event: KeyEvent): Boolean {
        if (event.action != KeyEvent.ACTION_DOWN) return false
        when (keyCode) {
            KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_A -> { safeOrbit(KEY_STEP, 0f); return true }
            KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_D -> { safeOrbit(-KEY_STEP, 0f); return true }
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_W -> { safeOrbit(0f, KEY_STEP); return true }
            KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_S -> { safeOrbit(0f, -KEY_STEP); return true }

            KeyEvent.KEYCODE_EQUALS, KeyEvent.KEYCODE_PLUS, KeyEvent.KEYCODE_NUMPAD_ADD,
            KeyEvent.KEYCODE_ZOOM_IN, KeyEvent.KEYCODE_PAGE_UP -> { safeZoom(1.12f); return true }

            KeyEvent.KEYCODE_MINUS, KeyEvent.KEYCODE_NUMPAD_SUBTRACT,
            KeyEvent.KEYCODE_ZOOM_OUT, KeyEvent.KEYCODE_PAGE_DOWN -> { safeZoom(1f / 1.12f); return true }

            KeyEvent.KEYCODE_R, KeyEvent.KEYCODE_MOVE_HOME, KeyEvent.KEYCODE_ESCAPE -> { safeResetCamera(); return true }
            KeyEvent.KEYCODE_SPACE -> { toggleSpin(); return true }
        }
        return false
    }

    // ---------------- safe native calls ----------------

    private fun safeOrbit(dx: Float, dy: Float) {
        if (!nativeLoaded || !::surfaceView.isInitialized) return
        try {
            nativeOrbit(dx * ORBIT_SENS, dy * ORBIT_SENS)
        } catch (t: Throwable) { Log.e(TAG, "nativeOrbit failed", t) }
    }

    private fun safePan(dxPx: Float, dyPx: Float) {
        if (!nativeLoaded || !::surfaceView.isInitialized) return
        val span = surfaceView.width.coerceAtLeast(1).coerceAtLeast(surfaceView.height).toFloat()
        try {
            nativePan(dxPx / span, dyPx / span)
        } catch (t: Throwable) { Log.e(TAG, "nativePan failed", t) }
    }

    private fun safeZoom(factor: Float) {
        if (!nativeLoaded || !factor.isFinite() || factor <= 0f) return
        val clamped = factor.coerceIn(0.25f, 4.0f)
        try { nativeZoom(clamped) } catch (t: Throwable) { Log.e(TAG, "nativeZoom failed", t) }
    }

    private fun safeResetCamera() {
        if (!nativeLoaded) return
        try { nativeResetCamera() } catch (t: Throwable) { Log.e(TAG, "nativeResetCamera failed", t) }
    }

    private fun safeSetSpinning(on: Boolean) {
        if (!nativeLoaded) return
        try { nativeSetSpinning(on) } catch (t: Throwable) { Log.e(TAG, "nativeSetSpinning failed", t) }
    }

    private fun toggleSpin() {
        spinning = !spinning
        safeSetSpinning(spinning)
        if (::spinButton.isInitialized) {
            spinButton.text = if (spinning) "Pause spin" else "Resume spin"
            spinButton.contentDescription = if (spinning) "Pause automatic rotation" else "Resume automatic rotation"
        }
    }

    // ---------------- lifecycle ----------------

    override fun onResume() {
        super.onResume()
        if (::surfaceView.isInitialized) surfaceView.onResume()
        safeSetSpinning(spinning)
    }

    override fun onPause() {
        if (::surfaceView.isInitialized) surfaceView.onPause()
        super.onPause()
    }

    override fun onDestroy() {
        if (::surfaceView.isInitialized) surfaceView.onPause()
        super.onDestroy()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        // We declare configChanges; nothing to rebuild. Re-apply focus + insets.
        if (::surfaceView.isInitialized) surfaceView.requestFocus()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && ::surfaceView.isInitialized) surfaceView.requestFocus()
    }

    // ---------------- helpers ----------------

    @Suppress("DEPRECATION")
    private fun applyWindowInsets(root: View) {
        try {
            root.setOnApplyWindowInsetsListener { v, insets ->
                v.setPadding(
                    insets.systemWindowInsetLeft,
                    insets.systemWindowInsetTop,
                    insets.systemWindowInsetRight,
                    insets.systemWindowInsetBottom,
                )
                insets
            }
            root.requestApplyInsets()
        } catch (t: Throwable) {
            Log.w(TAG, "window insets unavailable", t)
        }
    }

    private fun makeButton(label: String, description: String, onClick: () -> Unit): Button =
        Button(this).apply {
            text = label
            contentDescription = description
            isFocusable = true
            isFocusableInTouchMode = false
            isClickable = true
            minWidth = dp(96)
            minHeight = dp(48)                 // >= 48dp touch target
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            )
            setOnClickListener { onClick() }
        }

    private fun dp(value: Int): Int = (resources.displayMetrics.density * value + 0.5f).toInt()

    // ---------------- mouse helpers ----------------

    private fun isMousePan(e: MotionEvent): Boolean {
        val buttons = e.buttonState
        return (buttons and MotionEvent.BUTTON_SECONDARY) != 0 ||
            (buttons and MotionEvent.BUTTON_TERTIARY) != 0
    }

    private fun pinchDist(e: MotionEvent): Float {
        if (e.pointerCount < 2) return 0f
        val dx = e.getX(0) - e.getX(1)
        val dy = e.getY(0) - e.getY(1)
        return hypot(dx.toDouble(), dy.toDouble()).toFloat()
    }

    private fun pinchMidX(e: MotionEvent): Float =
        if (e.pointerCount >= 2) (e.getX(0) + e.getX(1)) / 2f else e.x

    private fun pinchMidY(e: MotionEvent): Float =
        if (e.pointerCount >= 2) (e.getY(0) + e.getY(1)) / 2f else e.y

    // ---------------- native renderer ----------------

    private class NativeRenderer : GLSurfaceView.Renderer {
        override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) = nativeSurfaceCreatedSafe()
        override fun onSurfaceChanged(gl: GL10?, width: Int, height: Int) = nativeSurfaceChangedSafe(width, height)
        override fun onDrawFrame(gl: GL10?) = nativeDrawFrameSafe()

        private fun nativeSurfaceCreatedSafe() {
            if (!nativeLoaded) return
            try { nativeSurfaceCreated() } catch (t: Throwable) { Log.e(TAG, "nativeSurfaceCreated failed", t) }
        }

        private fun nativeSurfaceChangedSafe(width: Int, height: Int) {
            if (!nativeLoaded) return
            try { nativeSurfaceChanged(width, height) } catch (t: Throwable) { Log.e(TAG, "nativeSurfaceChanged failed", t) }
        }

        private fun nativeDrawFrameSafe() {
            if (!nativeLoaded) return
            try { nativeDrawFrame() } catch (t: Throwable) { Log.e(TAG, "nativeDrawFrame failed", t) }
        }
    }

    companion object {
        private const val TAG = "Mobile3DStudio"

        // sensitivities
        private const val ORBIT_SENS = 0.008f
        private const val KEY_STEP = 32f

        @JvmStatic var nativeLoaded: Boolean = false
            private set

        init {
            nativeLoaded = try {
                System.loadLibrary("studio_renderer")
                true
            } catch (t: Throwable) {
                // Crash-hardening: a missing/incompatible native lib must NOT crash the app.
                Log.e(TAG, "Unable to load native library 'studio_renderer'", t)
                false
            }
        }

        // core renderer
        @JvmStatic private external fun nativeSurfaceCreated()
        @JvmStatic private external fun nativeSurfaceChanged(width: Int, height: Int)
        @JvmStatic private external fun nativeDrawFrame()

        // input-driven camera (added; safe no-ops if native unavailable)
        @JvmStatic private external fun nativeOrbit(dx: Float, dy: Float)
        @JvmStatic private external fun nativeZoom(factor: Float)
        @JvmStatic private external fun nativePan(dx: Float, dy: Float)
        @JvmStatic private external fun nativeResetCamera()
        @JvmStatic private external fun nativeSetSpinning(on: Boolean)

        // expose safe variants for instance use
        @JvmStatic fun isNativeLoaded(): Boolean = nativeLoaded
    }
}
