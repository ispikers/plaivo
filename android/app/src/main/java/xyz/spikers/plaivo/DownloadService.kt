package xyz.spikers.plaivo

import android.Manifest
import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.launch
import uniffi.plaivo_ffi.Download
import uniffi.plaivo_ffi.DownloadState

class DownloadService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val list = DownloadQueue.entries.value
        val shown = Shown.of(list)
        val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
        val started = runCatching { ServiceCompat.startForeground(this, NOTIFICATION, notification(this, shown), type) }
        started.exceptionOrNull()?.let {
            blocked = true
            android.util.Log.w("Plaivo", "download service could not enter the foreground: $it")
            stopSelf()
            return START_NOT_STICKY
        }
        posted = shown
        running = this
        if (intent?.action == PAUSE) background.launch { core.pauseAllDownloads() } else if (!active(list)) stopSelf()
        return START_NOT_STICKY
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        blocked = true
        stopSelf()
    }

    override fun onDestroy() {
        running = null
        posted = null
        super.onDestroy()
    }

    private data class Shown(val title: String, val percent: Int?, val waiting: Int) {
        companion object {
            fun of(list: List<Download>): Shown {
                val current = list.firstOrNull { it.state == DownloadState.DOWNLOADING }
                return Shown(
                    current?.let { listOf(it.title, it.subtitle).filter(String::isNotEmpty).joinToString(" · ") }
                        ?: "Waiting to download",
                    current?.takeIf { it.total > 0uL }?.let { (it.bytes * 100uL / it.total).toInt() },
                    list.count { it.state == DownloadState.QUEUED },
                )
            }
        }
    }

    companion object {
        private const val CHANNEL = "downloads"
        private const val NOTIFICATION = 1
        private const val PAUSE = "pause"

        @Volatile private var running: DownloadService? = null

        @Volatile private var posted: Shown? = null

        @Volatile private var blocked = false

        private val pause by lazy {
            PendingIntent.getService(
                App.instance,
                0,
                Intent(App.instance, DownloadService::class.java).setAction(PAUSE),
                PendingIntent.FLAG_IMMUTABLE,
            )
        }

        private val open by lazy {
            PendingIntent.getActivity(
                App.instance,
                0,
                Intent(App.instance, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT),
                PendingIntent.FLAG_IMMUTABLE,
            )
        }

        fun unblock() {
            blocked = false
        }

        fun createChannel(context: Context) {
            NotificationManagerCompat.from(context)
                .createNotificationChannel(
                    NotificationChannelCompat.Builder(CHANNEL, NotificationManagerCompat.IMPORTANCE_LOW)
                        .setName("Downloads")
                        .build()
                )
        }

        fun sync(context: Context, list: List<Download>) {
            val service = running
            when {
                !active(list) -> service?.stopSelf()
                service == null ->
                    if (!blocked)
                        runCatching {
                                ContextCompat.startForegroundService(
                                    context,
                                    Intent(context, DownloadService::class.java),
                                )
                            }
                            .onFailure {
                                blocked = true
                                android.util.Log.w(
                                    "Plaivo",
                                    "download service not started until the app is opened again: $it",
                                )
                            }
                else -> post(context, Shown.of(list))
            }
        }

        private fun post(context: Context, shown: Shown) {
            val allowed =
                Build.VERSION.SDK_INT < 33 ||
                    ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
                        PackageManager.PERMISSION_GRANTED
            if (shown == posted || !allowed) return
            NotificationManagerCompat.from(context).notify(NOTIFICATION, notification(context, shown))
            posted = shown
        }

        private fun active(list: List<Download>) = list.any { it.state == DownloadState.DOWNLOADING || it.canRun }

        private fun notification(context: Context, shown: Shown): Notification =
            NotificationCompat.Builder(context, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_sys_download)
                .setContentTitle(shown.title)
                .setContentText(if (shown.waiting > 0) "${shown.waiting} more in the queue" else null)
                .setProgress(100, shown.percent ?: 0, shown.percent == null)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setSilent(true)
                .setContentIntent(open)
                .addAction(android.R.drawable.ic_media_pause, "Pause all", pause)
                .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
                .build()
    }
}
