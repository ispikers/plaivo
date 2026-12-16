package xyz.spikers.plaivo

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged

@Composable
fun keepFocus(keys: List<String>, fallback: FocusRequester? = null): Modifier.(String, Int) -> Modifier {
    val latestKeys by rememberUpdatedState(keys)
    val requesters = remember { mutableMapOf<String, FocusRequester>() }
    var focused by remember { mutableStateOf<Pair<String, Int>?>(null) }
    LaunchedEffect(keys) {
        requesters.keys.retainAll(keys.toSet())
        val (_, index) = focused?.takeIf { it.first !in keys } ?: return@LaunchedEffect
        focused = null
        val next = keys.getOrNull(index.coerceAtMost(keys.lastIndex))
        // a card that is new in this list is only composed when the list is laid out
        if (next != null && next !in requesters) withFrameNanos {}
        val target = requesters[next]
        if (target == null || runCatching { target.requestFocus() }.isFailure) runCatching { fallback?.requestFocus() }
    }
    return { key, index ->
        focusRequester(requesters.getOrPut(key) { FocusRequester() }).onFocusChanged {
            if (it.hasFocus) focused = key to index else if (focused?.first == key && key in latestKeys) focused = null
        }
    }
}
