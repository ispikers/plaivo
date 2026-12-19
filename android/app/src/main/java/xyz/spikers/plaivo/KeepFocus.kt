package xyz.spikers.plaivo

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged

data class KeptFocus(val item: Modifier.(String, Int) -> Modifier, val restore: Modifier)

val enterAcross = setOf(FocusDirection.Up, FocusDirection.Down, FocusDirection.Enter)
val enterFromSide = setOf(FocusDirection.Left, FocusDirection.Right)

@Composable
fun keepFocus(
    keys: List<String>,
    fallback: FocusRequester? = null,
    restoreFrom: Set<FocusDirection> = emptySet(),
): KeptFocus {
    val latestKeys by rememberUpdatedState(keys)
    val requesters = remember { mutableMapOf<String, FocusRequester>() }
    var focused by remember { mutableStateOf<Pair<String, Int>?>(null) }
    var last by rememberSaveable { mutableStateOf<String?>(null) }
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
    // focusRestorer() matches by compositeKeyHash, which picks the wrong card once a lazy row is recomposed
    val restore =
        remember(restoreFrom) {
            Modifier.focusProperties {
                onEnter = {
                    if (requestedFocusDirection in restoreFrom)
                        last?.let(requesters::get)?.let { runCatching { it.requestFocus() } }
                }
            }
        }
    return KeptFocus(
        { key, index ->
            focusRequester(requesters.getOrPut(key) { FocusRequester() }).onFocusChanged {
                if (it.hasFocus) {
                    focused = key to index
                    last = key
                } else if (focused?.first == key && key in latestKeys) focused = null
            }
        },
        restore,
    )
}
