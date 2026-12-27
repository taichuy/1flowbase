package com.flowbase.mobile

import android.content.ComponentCallbacks2.*

enum class Pressure { NONE, MODERATE, HIGH, CRITICAL }

/** Main-thread state survives port replacement and renderer loss. */
@Suppress("DEPRECATION")
class HostState {
    var foreground = false
    var settingsVisible = false
    val running get() = foreground && !settingsVisible
    var seq = 0L
    var resumeSeq = 0L
    var networkSeq = 0L; private set
    private var handle: Long? = null
    val online get() = if (networkSeq == 0L) null else handle != null
    var pressure = Pressure.NONE; private set
    var pressureSeq = 0L; private set

    fun network(next: Long?): Boolean {
        if (networkSeq != 0L && next == handle) return false
        handle = next
        networkSeq++
        return true
    }
    fun lost(id: Long) = handle == id && network(null)

    fun trim(level: Int) {
        val requested = when (level) {
            TRIM_MEMORY_RUNNING_MODERATE -> Pressure.MODERATE
            TRIM_MEMORY_RUNNING_LOW, TRIM_MEMORY_BACKGROUND -> Pressure.HIGH
            TRIM_MEMORY_RUNNING_CRITICAL, TRIM_MEMORY_MODERATE, TRIM_MEMORY_COMPLETE -> Pressure.CRITICAL
            else -> return // UI_HIDDEN describes visibility, not pressure.
        }
        pressure = maxOf(pressure, requested)
        pressureSeq++
    }
    fun ack(id: Long) { if (id == pressureSeq) pressure = Pressure.NONE }
}
