package xyz.spikers.plaivo

import android.app.Application
import android.content.res.Configuration
import android.util.Log
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.plaivo_ffi.InternalException
import uniffi.plaivo_ffi.Plaivo
import uniffi.plaivo_ffi.PlaivoException
import uniffi.plaivo_ffi.Settings

class App : Application() {
    val core: Plaivo by lazy { Plaivo(filesDir.absolutePath, cacheDir.resolve("core").absolutePath) }

    override fun onCreate() {
        super.onCreate()
        instance = this
        Palette.systemDark = resources.configuration.night
        Palette.theme = core.settings().theme
        DownloadQueue.start(this)
        Watch.start()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        Palette.systemDark = newConfig.night
    }

    companion object {
        lateinit var instance: App
    }
}

val core: Plaivo
    get() = App.instance.core

private val Configuration.night
    get() = (uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES

val background =
    CoroutineScope(
        SupervisorJob() +
            Dispatchers.IO +
            CoroutineExceptionHandler { _, e -> Log.e("Plaivo", "background task failed", e) }
    )

private val settingsWriter = Dispatchers.IO.limitedParallelism(1)
private val settingsLock = Any()
private var pendingSettings: Settings? = null

fun editSettings(change: (Settings) -> Settings): Settings =
    synchronized(settingsLock) {
        val next = change(pendingSettings ?: core.settings())
        pendingSettings = next
        Palette.theme = next.theme
        background.launch(settingsWriter) {
            if (synchronized(settingsLock) { pendingSettings !== next }) return@launch
            core.setSettings(next)
            synchronized(settingsLock) { if (pendingSettings === next) pendingSettings = null }
        }
        next
    }

suspend fun settingsApplied() = withContext(settingsWriter) {}

suspend fun <T> io(block: () -> T): T =
    withContext(Dispatchers.IO) {
        try {
            block()
        } catch (e: InternalException) {
            Log.e("Plaivo", "core panicked", e)
            throw PlaivoException.Failed(e.message.orEmpty())
        }
    }
