package xyz.spikers.plaivo

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusEventModifierNode
import androidx.compose.ui.focus.FocusProperties
import androidx.compose.ui.focus.FocusPropertiesModifierNode
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.FocusRequesterModifierNode
import androidx.compose.ui.focus.FocusState
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.requestFocus
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.TraversableNode
import androidx.compose.ui.node.findNearestAncestor
import androidx.compose.ui.platform.InspectorInfo

data class KeptFocus(val tracked: Modifier.(String, Int) -> Modifier, val restore: Modifier)

val enterAcross = setOf(FocusDirection.Up, FocusDirection.Down, FocusDirection.Enter)
val enterFromSide = setOf(FocusDirection.Left, FocusDirection.Right)

@Composable
fun keepFocus(
    keys: List<String>,
    fallback: FocusRequester? = null,
    restoreFrom: Set<FocusDirection> = emptySet(),
): KeptFocus {
    val latestKeys = rememberUpdatedState(keys)
    val last = rememberSaveable { mutableStateOf<String?>(null) }
    val keeper = remember { FocusKeeper(latestKeys, last) }
    LaunchedEffect(keys) { keeper.settle(keys, fallback) }
    // focusRestorer() matches by compositeKeyHash, which picks the wrong card once a lazy row is recomposed
    val restore =
        remember(restoreFrom, fallback) {
            Modifier.focusProperties {
                onEnter = { if (requestedFocusDirection in restoreFrom) keeper.restore(fallback) }
            }
        }
    return KeptFocus(keeper.tracked, restore)
}

private class FocusKeeper(private val keys: State<List<String>>, private val last: MutableState<String?>) {
    private val requesters = HashMap<String, FocusRequester>()
    private var focused: Pair<String, Int>? = null

    fun restore(fallback: FocusRequester?) {
        if (last.value?.let(requesters::get)?.requestFocus() != true) fallback?.requestFocus()
    }

    val tracked: Modifier.(String, Int) -> Modifier = { key, index ->
        focusRequester(requesters.getOrPut(key) { FocusRequester() }).then(Tracked(key, index, this@FocusKeeper))
    }

    fun onFocus(key: String, index: Int, hasFocus: Boolean) {
        if (hasFocus) {
            focused = key to index
            last.value = key
        } else if (focused?.first == key && key in keys.value) focused = null
    }

    suspend fun settle(keys: List<String>, fallback: FocusRequester?) {
        requesters.keys.retainAll(keys.toSet())
        val (_, index) = focused?.takeIf { it.first !in keys } ?: return
        focused = null
        val next = keys.getOrNull(index.coerceAtMost(keys.lastIndex))
        // a card that is new in this list is only composed when the list is laid out
        if (next != null && next !in requesters) withFrameNanos {}
        if (requesters[next]?.requestFocus() != true) fallback?.requestFocus()
    }
}

private data class Tracked(val key: String, val index: Int, val keeper: FocusKeeper) :
    ModifierNodeElement<TrackedNode>() {
    override fun create() = TrackedNode(key, index, keeper)

    override fun InspectorInfo.inspectableProperties() {
        name = "tracked"
        properties["key"] = key
        properties["index"] = index
    }

    override fun update(node: TrackedNode) {
        node.key = key
        node.index = index
        node.keeper = keeper
    }
}

private class TrackedNode(var key: String, var index: Int, var keeper: FocusKeeper) :
    Modifier.Node(), FocusEventModifierNode {
    override fun onFocusEvent(focusState: FocusState) = keeper.onFocus(key, index, focusState.hasFocus)
}

fun Modifier.restoreFromSide() = this then SideEntryElement

fun Modifier.sideEntryTarget() = this then SideTargetElement

private object SideEntryKey

private data object SideEntryElement : ModifierNodeElement<SideEntryNode>() {
    override fun create() = SideEntryNode()

    override fun InspectorInfo.inspectableProperties() {
        name = "restoreFromSide"
    }

    override fun update(node: SideEntryNode) = Unit
}

private class SideEntryNode :
    Modifier.Node(), FocusPropertiesModifierNode, FocusRequesterModifierNode, TraversableNode {
    override val traverseKey = SideEntryKey
    var last: SideTargetNode? = null

    override fun applyFocusProperties(focusProperties: FocusProperties) {
        focusProperties.onEnter = {
            if (requestedFocusDirection in enterFromSide && last?.requestFocus() != true)
                this@SideEntryNode.requestFocus()
        }
    }
}

private data object SideTargetElement : ModifierNodeElement<SideTargetNode>() {
    override fun create() = SideTargetNode()

    override fun InspectorInfo.inspectableProperties() {
        name = "sideEntryTarget"
    }

    override fun update(node: SideTargetNode) = Unit
}

private class SideTargetNode : Modifier.Node(), FocusEventModifierNode, FocusRequesterModifierNode {
    private var page: SideEntryNode? = null

    override fun onFocusEvent(focusState: FocusState) {
        if (!focusState.hasFocus) return
        page = findNearestAncestor(SideEntryKey) as? SideEntryNode
        page?.last = this
    }

    override fun onDetach() {
        if (page?.last === this) page?.last = null
        page = null
    }
}
