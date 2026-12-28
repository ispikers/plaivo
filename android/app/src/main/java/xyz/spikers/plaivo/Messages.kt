package xyz.spikers.plaivo

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Text
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.delay

private val TOAST_FOR = 8.seconds

class ToastMessage(val text: String)

data class NoticeMessage(val title: String, val text: String)

object Messages {
    var toast by mutableStateOf<ToastMessage?>(null)
        private set

    var notice by mutableStateOf<NoticeMessage?>(null)
        private set

    fun toast(text: String?) {
        if (!text.isNullOrEmpty() && Watch.appVisible) toast = ToastMessage(text)
    }

    fun notice(title: String, text: String) {
        notice = NoticeMessage(title, text)
    }

    fun dismiss(message: ToastMessage) {
        if (toast === message) toast = null
    }

    fun dismissNotice() {
        notice = null
    }
}

@Composable
fun ToastHost(modifier: Modifier = Modifier, alignment: Alignment = Alignment.BottomCenter) {
    val message = Messages.toast
    LaunchedEffect(message) {
        if (message != null) {
            delay(TOAST_FOR)
            Messages.dismiss(message)
        }
    }
    val shape = RoundedCornerShape(12.dp)
    Box(modifier.fillMaxSize().safeDrawingPadding().padding(24.dp), contentAlignment = alignment) {
        Box(Modifier.semantics { liveRegion = LiveRegionMode.Polite }) {
            if (message != null)
                Text(
                    message.text,
                    Modifier.widthIn(max = 560.dp)
                        .shadow(16.dp, shape)
                        .background(Palette.surface, shape)
                        .border(1.dp, Palette.outline, shape)
                        .then(if (LocalTouch.current) Modifier.clickable { Messages.dismiss(message) } else Modifier)
                        .padding(horizontal = 16.dp, vertical = 12.dp),
                    color = Palette.text,
                    fontSize = 14.sp,
                )
        }
    }
}

@Composable
fun NoticeHost() {
    val notice = Messages.notice ?: return
    if (LocalActivity.current?.isFinishing == true) return
    ChoiceModal(notice.title, Messages::dismissNotice) { first ->
        Text(notice.text, color = Palette.muted)
        if (LocalTouch.current) PrimaryButton("OK", true, Messages::dismissNotice)
        else ActionButton("OK", Messages::dismissNotice, Modifier.focusRequester(first))
    }
}
