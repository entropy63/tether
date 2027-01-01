package app.tether.phone

import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import app.tether.phone.link.Answer
import app.tether.phone.link.LinkCode
import app.tether.phone.ui.setup.PairState
import app.tether.phone.ui.setup.PairingController
import app.tether.phone.ui.setup.PairingFlow
import app.tether.phone.ui.setup.Permission
import app.tether.phone.ui.theme.TetherTheme
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Scan, ask, wait: what reaches the core, and when. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class PairingFlowTest {
    @get:Rule val compose = createComposeRule()

    private val sent = mutableListOf<String>()
    private var abandoned = 0
    private var answer = CompletableDeferred<Answer<Unit>?>()
    private val controller = PairingController(
        CoroutineScope(Dispatchers.Unconfined),
        {
            sent += it
            answer.await()
        },
        { abandoned++ },
    )
    private val code = codeFor("Office-PC")

    private fun show(current: String? = null) {
        compose.setContent {
            TetherTheme(dark = true) {
                PairingFlow(controller, current, Permission.Allowed, Permission.Allowed, {}, {})
            }
        }
    }

    private fun scan(text: String = code) {
        compose.runOnUiThread { controller.scanned(text) }
        compose.waitForIdle()
    }

    @Test
    fun nothing_is_sent_before_the_yes() {
        show()
        scan()
        compose.onNodeWithText("Pair with Office-PC?").assertExists()
        assertEquals(emptyList<String>(), sent)
        compose.onNodeWithTag("confirm").performClick()
        compose.onNodeWithText("Now press Allow where the code is shown.").assertExists()
        compose.onNodeWithText("Office-PC").assertExists()
        assertEquals(listOf(code), sent)
        answer.complete(Answer.Ok(Unit))
        compose.waitForIdle()
        assertEquals(PairState.Paired, controller.state.value)
    }

    @Test
    fun saying_no_sends_nothing_and_the_camera_does_not_ask_again() {
        show(current = "My-PC")
        scan()
        compose.onNodeWithText("Replace My-PC with Office-PC?").assertExists()
        compose.onNodeWithText("Cancel").performClick()
        scan()
        compose.onNodeWithText("Replace My-PC with Office-PC?").assertDoesNotExist()
        assertEquals(emptyList<String>(), sent)
        compose.onNodeWithText("Try again").performScrollTo().performClick()
        scan()
        compose.onNodeWithText("Replace My-PC with Office-PC?").assertExists()
    }

    @Test
    fun waiting_can_be_cancelled_and_a_late_yes_is_ignored() {
        show()
        scan()
        compose.onNodeWithTag("confirm").performClick()
        compose.onNodeWithText("Cancel").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(1, abandoned)
        answer.complete(Answer.Ok(Unit))
        compose.waitForIdle()
        assertTrue(controller.state.value is PairState.Failed)
    }

    @Test
    fun declined_is_explained() {
        show()
        scan()
        compose.onNodeWithTag("confirm").performClick()
        answer.complete(Answer.Error(LinkCode.Declined))
        compose.waitForIdle()
        compose.onNodeWithText("This phone was not allowed", substring = true).assertExists()
    }
}
