package xyz.spikers.plaivo

import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

val SLEEP_MINUTES = listOf(15, 30, 45, 60, 90)

fun fmtSleep(minutes: Int) = "$minutes minutes"

sealed interface Sleep {
    val label: String

    data class After(val minutes: Int, val deadline: Long) : Sleep {
        override val label
            get() = fmtSleep(minutes)
    }

    data object EpisodeEnd : Sleep {
        override val label = "End of episode"
    }
}

object SleepTimer {
    var mode by mutableStateOf<Sleep?>(null)

    fun start(minutes: Int) {
        mode = Sleep.After(minutes, SystemClock.elapsedRealtime() + minutes * MINUTE_MS)
    }

    fun restart() {
        (mode as? Sleep.After)?.let { start(it.minutes) }
    }

    fun leftMs(): Long? = (mode as? Sleep.After)?.let { it.deadline - SystemClock.elapsedRealtime() }

    fun playerOpened() {
        if ((leftMs() ?: 0) <= 0) mode = null
    }
}
