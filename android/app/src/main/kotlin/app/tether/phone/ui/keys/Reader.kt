package app.tether.phone.ui.keys

import android.view.View
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.node.RootForTest
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull

/**
 * Where a screen reader is on the page of [view], and a way to lead it on when that goes: Compose has
 * none, and the focus of the keyboard, which it has, belongs to the field that is typed into.
 */
internal class Reader(private val view: View) {
    private val root get() = (view as? RootForTest)?.semanticsOwner?.rootSemanticsNode

    /** By touch only: without one there is nothing to look for. */
    private val here
        get() = view.context.getSystemService(AccessibilityManager::class.java).isTouchExplorationEnabled

    private fun find(tag: String, from: SemanticsNode? = root): SemanticsNode? = when {
        from == null -> null
        from.config.getOrNull(SemanticsProperties.TestTag) == tag -> from
        else -> from.children.firstNotNullOfOrNull { find(tag, it) }
    }

    private fun holds(node: SemanticsNode): Boolean =
        view.accessibilityNodeProvider?.createAccessibilityNodeInfo(node.id)?.isAccessibilityFocused == true ||
            node.children.any(::holds)

    /** On what is called [tag], or on something in it. */
    fun isOn(tag: String): Boolean =
        here && Snapshot.withoutReadObservation { find(tag)?.let(::holds) == true }

    fun goTo(tag: String) {
        val node = find(tag) ?: return
        view.accessibilityNodeProvider?.performAction(node.id, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null)
    }
}
