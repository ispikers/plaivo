@file:OptIn(UnstableApi::class)

package xyz.spikers.plaivo

import androidx.annotation.OptIn
import androidx.media3.common.ForwardingSimpleBasePlayer
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture

private val FORWARDED =
    intArrayOf(
        Player.COMMAND_GET_AUDIO_ATTRIBUTES,
        Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
        Player.COMMAND_GET_METADATA,
        Player.COMMAND_GET_TIMELINE,
        Player.COMMAND_PLAY_PAUSE,
        Player.COMMAND_SEEK_BACK,
        Player.COMMAND_SEEK_FORWARD,
        Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM,
        Player.COMMAND_STOP,
    )

class SessionPlayer(private val activity: PlayerActivity) : ForwardingSimpleBasePlayer(activity.exo) {
    private val step = activity.prefs.seekLarge.toLong() * 1000

    fun queueChanged() = invalidateState()

    override fun getState(): State {
        val state = super.getState()
        val commands = Player.Commands.Builder()
        FORWARDED.forEach { commands.addIf(it, state.availableCommands.contains(it)) }
        commands.addIf(Player.COMMAND_SEEK_TO_NEXT, activity.neighbor(1) != null)
        commands.addIf(Player.COMMAND_SEEK_TO_PREVIOUS, activity.neighbor(-1) != null)
        return state
            .buildUpon()
            .setAvailableCommands(commands.build())
            .setSeekBackIncrementMs(step)
            .setSeekForwardIncrementMs(step)
            .build()
    }

    override fun handleSetPlayWhenReady(playWhenReady: Boolean) = done { activity.setPlaying(playWhenReady) }

    override fun handleStop() = done { activity.finish() }

    override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int) = done {
        when (seekCommand) {
            Player.COMMAND_SEEK_TO_NEXT -> activity.playNeighbor(1)
            Player.COMMAND_SEEK_TO_PREVIOUS -> activity.playNeighbor(-1)
            Player.COMMAND_SEEK_BACK -> activity.seekBy(-step)
            Player.COMMAND_SEEK_FORWARD -> activity.seekBy(step)
            else -> activity.jumpTo(positionMs.coerceAtLeast(0))
        }
    }

    private inline fun done(action: () -> Unit): ListenableFuture<*> {
        action()
        return Futures.immediateVoidFuture()
    }
}
