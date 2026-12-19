package xyz.spikers.plaivo.baselineprofile

import android.os.SystemClock
import androidx.benchmark.macro.MacrobenchmarkScope
import androidx.benchmark.macro.junit4.BaselineProfileRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.Until
import java.util.regex.Pattern
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

private const val PACKAGE = "xyz.spikers.plaivo"
private const val LOAD_MS = 30_000L
private const val SETTLE_MS = 2_000L
private const val OPEN_MS = 10_000L
private const val CARD_TRIES = 8

private val rails = By.res("rails")
private val detail = By.res("detail")
private val player = By.res(PACKAGE, "exo_content_frame")
private val detailOrPlayer = By.res(Pattern.compile("detail|$PACKAGE:id/exo_content_frame"))
private val focusedCard = rails.hasDescendant(By.focused(true))

@RunWith(AndroidJUnit4::class)
class BaselineProfileGenerator {
    @get:Rule val rule = BaselineProfileRule()

    @Test fun startup() = rule.collect(PACKAGE, includeInStartupProfile = true) { openHome() }

    @Test
    fun browseAndPlay() =
        rule.collect(PACKAGE) {
            openHome()
            repeat(2) { press { pressDPadDown() } }
            repeat(3) { press { pressDPadRight() } }
            press { pressDPadUp() }
            openTitle()
            if (device.hasObject(detail)) {
                check(device.wait(Until.hasObject(detail.hasDescendant(By.focused(true))), LOAD_MS)) {
                    "The detail page took no focus"
                }
                device.pressDPadCenter()
                check(device.wait(Until.hasObject(player), LOAD_MS)) {
                    "Play on the detail page did not open the player"
                }
                watch()
                leavePlayer(detail)
                repeat(4) { press { pressDPadDown() } }
                press { pressDPadRight() }
                device.pressBack()
            } else {
                watch()
                leavePlayer(rails)
            }
            device.wait(Until.hasObject(rails), LOAD_MS)
        }
}

private fun MacrobenchmarkScope.openHome() {
    killProcess()
    startActivityAndWait()
    check(device.wait(Until.hasObject(focusedCard), LOAD_MS)) {
        "Home did not load: sign in to a reachable server in Plaivo on this device first"
    }
    val deadline = SystemClock.uptimeMillis() + LOAD_MS
    while (device.waitForWindowUpdate(PACKAGE, SETTLE_MS)) {
        check(SystemClock.uptimeMillis() < deadline) { "Home kept changing for ${LOAD_MS / 1000} s" }
    }
    check(device.hasObject(focusedCard)) { "Home lost focus while it loaded" }
}

private fun MacrobenchmarkScope.openTitle() {
    repeat(CARD_TRIES) {
        check(device.hasObject(focusedCard)) { "Focus left the Home rows" }
        device.pressDPadCenter()
        if (device.wait(Until.hasObject(detailOrPlayer), OPEN_MS)) return
        device.pressBack()
        check(device.wait(Until.hasObject(focusedCard), LOAD_MS)) { "Back did not return focus to the Home rows" }
        press { pressDPadDown() }
    }
    error("None of $CARD_TRIES Home cards opened a detail page or the player")
}

private fun MacrobenchmarkScope.watch() {
    device.waitForIdle(SETTLE_MS)
    press { pressDPadDown() }
    repeat(2) { press { pressDPadRight() } }
    press { pressDPadLeft() }
    device.waitForIdle(SETTLE_MS)
}

private fun MacrobenchmarkScope.leavePlayer(underneath: BySelector) {
    repeat(3) {
        device.pressBack()
        if (device.wait(Until.hasObject(underneath), SETTLE_MS)) return
    }
    error("Back did not close the player")
}

private inline fun MacrobenchmarkScope.press(action: UiDevice.() -> Boolean) {
    device.action()
    device.waitForIdle()
}
