package app.tether.phone

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import app.tether.phone.link.HelperAnswer
import app.tether.phone.ui.settings.HelperSaid
import app.tether.phone.ui.settings.WakeTile
import app.tether.phone.ui.settings.helperSaid
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** "Wake through another computer" in Settings. */
@RunWith(RobolectricTestRunner::class)
class WakeTileTest {
    @get:Rule val compose = createComposeRule()

    private var kept by mutableStateOf("")
    private var said by mutableStateOf<HelperSaid?>(null)
    private val saved = mutableListOf<String>()

    private fun tile() = compose.setContent {
        TetherTheme(dark = true) { WakeTile(kept, said) { saved += it; kept = it } }
    }

    private fun enter(text: String) = compose.onNodeWithTag("Address Tether Wake shows").performTextReplacement(text)

    private fun says(part: String) = compose.onNodeWithText(part, substring = true).assertExists()

    @Test
    fun a_pasted_address_is_kept_short_and_an_empty_field_turns_it_off() {
        tile()
        compose.onNodeWithText("Save").assertIsNotEnabled()
        enter("http://100.101.102.103:47830/")
        compose.onNodeWithText("Save").assertIsEnabled().performClick()
        compose.onNodeWithText("100.101.102.103").assertExists()
        compose.onNodeWithText("Save").assertIsNotEnabled()
        enter("  ")
        compose.onNodeWithText("Save").performClick()
        assertEquals(listOf("100.101.102.103", ""), saved)
    }

    @Test
    fun a_wrong_entry_is_said_and_not_kept() {
        tile()
        enter("192.168.1.10")
        compose.onNodeWithText("Save").performClick()
        says("Enter the address as Tether Wake shows it")
        enter("laptop")
        compose.onNodeWithText("Enter the address as Tether Wake shows it", substring = true).assertDoesNotExist()
        compose.onNodeWithText("Save").performClick()
        assertEquals(listOf("laptop"), saved)
    }

    @Test
    fun it_says_what_came_of_asking() {
        kept = "laptop"
        tile()
        fun now(next: HelperSaid) {
            compose.runOnIdle { said = next }
            compose.waitForIdle()
        }
        now(HelperSaid.Asking)
        says("Asking…")
        now(helperSaid(HelperAnswer.Wakes("MY-PC"), "My-PC"))
        says("Found. It wakes MY-PC.")
        compose.onNodeWithText("Save").assertIsNotEnabled()
        now(helperSaid(HelperAnswer.Wakes("Office-PC"), "My-PC"))
        says("Saved, but it wakes Office-PC. This phone is paired with My-PC.")
        now(helperSaid(HelperAnswer.Strange, "My-PC"))
        says("not Tether Wake")
        now(helperSaid(HelperAnswer.NotReached, "My-PC"))
        says("Turn Tailscale on, here and on that computer")
        // With Tailscale switched on meanwhile, it can be asked again as it is.
        compose.onNodeWithText("Check").assertIsEnabled().performClick()
        assertEquals(listOf("laptop"), saved)
        // Words about the old address do not stand under a new one.
        enter("laptop2")
        compose.onNodeWithText("not reached", substring = true).assertDoesNotExist()
        compose.onNodeWithText("Save").assertIsEnabled()
    }
}
