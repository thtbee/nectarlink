// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.media.AudioManager
import app.nectarlink.android.BuildConfig
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What the helper runs for the app: the app's own commands and nothing else. */
class InputServerCommandsTest {
    @Test
    fun olderAndroidWorkProfileMustBeOwnedActiveAndUnlocked() {
        val users = """
            Users:
              UserInfo{10:Work:30} serialNo=10
                State: RUNNING_UNLOCKED
              UserInfo{11:Paused work:b0} serialNo=11
                State: RUNNING_UNLOCKED
              UserInfo{12:Locked work:30} serialNo=12
                State: RUNNING_LOCKED
              UserInfo{13:Another user's work:30} serialNo=13
                State: RUNNING_UNLOCKED
              UserInfo{14:Unknown parent:30} serialNo=14
                State: RUNNING_UNLOCKED
              UserInfo{15:Conflicting parent:30} serialNo=15 parentId=20
                State: RUNNING_UNLOCKED
              UserInfo{16:Secondary user:10} serialNo=16
                State: RUNNING_UNLOCKED
        """.trimIndent()
        val parents = mapOf(10 to 0, 11 to 0, 12 to 0, 13 to 20, 15 to 0, 16 to 0)
        assertEquals(
            listOf(HelperApps.OwnedProfile(10, "work")),
            HelperApps.parseOwnedSecondaryProfiles(users, ownerUserId = 0, profileParentId = parents::get),
        )
    }

    @Test
    fun theAppsOwnCommandsRun() {
        assertTrue(HelperAllowedCommands.isAllowedCommand("svc wifi enable"))
        assertTrue(HelperAllowedCommands.isAllowedCommand("hotspot on"))
        assertTrue(HelperAllowedCommands.isAllowedCommand("settings put system screen_brightness 128"))
        // #1447: automatic brightness, and the ring, notification and alarm volumes only.
        for (on in listOf(true, false)) assertTrue(HelperAllowedCommands.isAllowedCommand(HelperAllowedCommands.autoBrightnessCommand(on)))
        assertFalse(HelperAllowedCommands.isAllowedCommand("settings put system screen_brightness_mode 2"))
        for (stream in listOf(AudioManager.STREAM_RING, AudioManager.STREAM_NOTIFICATION, AudioManager.STREAM_ALARM)) {
            assertTrue(HelperAllowedCommands.isAllowedCommand(HelperAllowedCommands.volumeCommand(stream, 7)))
        }
        assertFalse(HelperAllowedCommands.isAllowedCommand(HelperAllowedCommands.volumeCommand(AudioManager.STREAM_VOICE_CALL, 3)))
        assertFalse(HelperAllowedCommands.isAllowedCommand("media volume --stream 2 --set 7; reboot"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("media volume --stream 2 --set -1"))
        assertTrue(HelperAllowedCommands.isAllowedCommand("settings put system accelerometer_rotation 0"))
        assertTrue(HelperAllowedCommands.isAllowedCommand("settings put system user_rotation 1"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("settings put system user_rotation 4"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("settings put system accelerometer_rotation 1; reboot"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("settings put system user_rotation 1 && reboot"))
    }

    @Test
    fun notificationAccessTurnsOffAndOnForItsOwnUserAndNothingElse() {
        // #1625: the line the app sends, for the personal user and a work profile.
        for (user in listOf(0, 10)) {
            val line = HelperAllowedCommands.listenerReconnectCommand(user)
            assertTrue(HelperAllowedCommands.isAllowedCommand(line))
            assertEquals(user, HelperAllowedCommands.listenerReconnectUser(line))
        }
        assertNull(HelperAllowedCommands.listenerReconnectUser("notification-listener reconnect "))
        assertNull(HelperAllowedCommands.listenerReconnectUser("notification-listener reconnect -1"))
        assertNull(HelperAllowedCommands.listenerReconnectUser("notification-listener reconnect 0; reboot"))
        assertNull(HelperAllowedCommands.listenerReconnectUser("notification-listener reconnect 0 com.other/.Listener"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("notification-listener reconnect 0 && reboot"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("cmd notification allow_listener com.other/.Listener"))

        // Off, then on, for NectarLink's own listener and that user only.
        val component = "${BuildConfig.APPLICATION_ID}/${app.nectarlink.android.notifications.NotificationListener::class.java.name}"
        assertEquals(HelperAllowedCommands.LISTENER, app.nectarlink.android.notifications.NotificationListener::class.java.name)
        assertEquals(
            listOf(
                listOf("cmd", "notification", "disallow_listener", component, "10"),
                listOf("cmd", "notification", "allow_listener", component, "10"),
            ),
            HelperAllowedCommands.listenerReconnectCommands(10).map { it.toList() },
        )
    }

    @Test
    fun locationTurnsOnAndOffAndNothingElse() {
        // Both ways for each, as the app picks one by Android version (#746).
        for (on in listOf(true, false)) {
            val commands = HelperAllowedCommands.locationCommands(on)
            assertEquals(2, commands.size)
            commands.forEach { assertTrue(it, HelperAllowedCommands.isAllowedCommand(it)) }
        }
        assertEquals("cmd location set-location-enabled true", HelperAllowedCommands.locationCommands(true)[0])
        assertEquals("settings put secure location_mode 0", HelperAllowedCommands.locationCommands(false)[1])
        // Only on and off: no other location mode, other secure settings or anything appended.
        assertFalse(HelperAllowedCommands.isAllowedCommand("settings put secure location_mode 1"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("settings put secure location_providers_allowed +gps"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("cmd location set-location-enabled true --user 10"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("cmd location set-location-enabled true; reboot"))
    }

    @Test
    fun uninstallingIsNeverOneOfThePlainCommands() {
        // Without a user, `pm uninstall` takes an app's clone and work copy too: only
        // manageAnswer removes apps, for the main user.
        assertFalse(HelperAllowedCommands.isAllowedCommand("pm uninstall com.example.app"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("pm uninstall --user 0 com.example.app"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("pm uninstall app.nectarlink"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("pm uninstall "))
    }

    @Test
    fun theGooglePlayBuildLeavesOutWhatPlayWouldReadAsWorkingAroundAndroid() {
        val pkg = BuildConfig.APPLICATION_ID
        val github = InputServer.startGrants(play = false, sdk = 35).map { it.toList() }
        val play = InputServer.startGrants(play = true, sdk = 35).map { it.toList() }
        val sensitive = listOf("appops", "set", pkg, "RECEIVE_SENSITIVE_NOTIFICATIONS", "allow")
        val secure = listOf("pm", "grant", pkg, "android.permission.WRITE_SECURE_SETTINGS")
        // The GitHub and F-Droid builds grant both; the Play build's code can't grant the first at all.
        assertEquals(!BuildConfig.PLAY, sensitive in github)
        assertTrue(secure in github)
        // Play: no self-grant of Android 15's sensitive-notification access, and the secure
        // settings only through the app, once the user turned on what writes them.
        assertFalse(sensitive in play)
        assertFalse(secure in play)
        // It sets one a GitHub build granted before back to Android's rule instead.
        val reset = listOf("appops", "set", pkg, "android:receive_sensitive_notifications", "default")
        assertTrue(reset in play)
        assertFalse(reset in github)
        // Sharing the screen without Android's prompt: allowed outside Play, set back to
        // Android's rule in the Play build on every Android, so a GitHub build's goes too.
        val projectMedia = listOf("appops", "set", pkg, "PROJECT_MEDIA", "allow")
        val projectMediaReset = listOf("appops", "set", pkg, "PROJECT_MEDIA", "default")
        assertEquals(projectMediaReset, InputServer.PROJECT_MEDIA_RESET.toList())
        assertTrue(projectMedia in github)
        assertFalse(projectMediaReset in github)
        assertFalse(projectMedia in play)
        assertTrue(projectMediaReset in play)
        for (sdk in listOf(26, 30, 34)) {
            val older = InputServer.startGrants(play = true, sdk = sdk).map { it.toList() }
            assertTrue(projectMediaReset in older)
            assertFalse(projectMedia in older)
        }
        assertEquals(
            github.filterNot { it == sensitive || it == secure || it == projectMedia },
            play.filterNot { it == reset || it == projectMediaReset },
        )
        // Before Android 15 there's nothing sensitive to grant or reset in either.
        assertFalse(sensitive in InputServer.startGrants(play = false, sdk = 34).map { it.toList() })
        assertFalse(reset in InputServer.startGrants(play = true, sdk = 34).map { it.toList() })
        // The one secure-settings grant the Play build's app may ask the helper for later,
        // and giving it back once nothing needs it.
        assertEquals(BuildConfig.PLAY, HelperAllowedCommands.isAllowedCommand(HelperAllowedCommands.SECURE_SETTINGS_GRANT))
        assertEquals(secure.joinToString(" "), HelperAllowedCommands.SECURE_SETTINGS_GRANT)
        assertEquals(BuildConfig.PLAY, HelperAllowedCommands.isAllowedCommand(HelperAllowedCommands.SECURE_SETTINGS_REVOKE))
        assertEquals("pm revoke $pkg android.permission.WRITE_SECURE_SETTINGS", HelperAllowedCommands.SECURE_SETTINGS_REVOKE)
    }

    /** The Play build doesn't write the phone's messages as the shell: not read, unread or deleted. */
    @Test
    fun thePlayBuildDoesntWriteThePhonesMessages() {
        if (!BuildConfig.PLAY) return
        assertFalse(Elevated.markSmsRead(42))
        assertFalse(Elevated.markSmsUnread(mms = false, id = 7))
        assertFalse(Elevated.deleteSms(42, emptyList(), before = 1_000L))
    }

    @Test
    fun aPcStartsTheCameraOrMicrophoneWithoutATapOnlyOutsidePlay() {
        assertEquals(!BuildConfig.PLAY, HelperAllowedCommands.isAllowedCommand(app.nectarlink.android.service.PcAutoStart.OPEN_COMMAND))
        assertEquals(!BuildConfig.PLAY, app.nectarlink.android.service.PcAutoStart.available)
    }

    @Test
    fun markingTextsReadAllowsTheWriteOnlyForTheChange() {
        val commands = HelperSms.smsReadCommands(42, "ignore").map { it.toList() }
        assertEquals(
            listOf(
                listOf("appops", "set", "com.android.shell", "WRITE_SMS", "allow"),
                listOf(
                    "content", "update", "--uri", "content://sms/inbox",
                    "--bind", "read:i:1", "--bind", "seen:i:1",
                    "--where", "thread_id=42 AND read=0",
                ),
                listOf(
                    "content", "update", "--uri", "content://mms/inbox",
                    "--bind", "read:i:1", "--bind", "seen:i:1",
                    "--where", "thread_id=42 AND read=0",
                ),
                listOf("appops", "set", "com.android.shell", "WRITE_SMS", "ignore"),
            ),
            commands,
        )
    }

    @Test
    fun markingATextUnreadChangesThatOneMessageAndPutsTheModeBack() {
        val allow = listOf("appops", "set", "com.android.shell", "WRITE_SMS", "allow")
        val back = listOf("appops", "set", "com.android.shell", "WRITE_SMS", "ignore")
        assertEquals(
            listOf(
                allow,
                listOf("content", "update", "--uri", "content://sms/42", "--bind", "read:i:0"),
                back,
            ),
            HelperSms.smsUnreadCommands(false, 42, "ignore").map { it.toList() },
        )
        assertEquals(
            "content://mms/7",
            HelperSms.smsUnreadCommands(true, 7, "ignore")[1][3],
        )
        assertEquals(
            listOf("content", "query", "--uri", "content://sms/42", "--projection", "read"),
            HelperSms.smsUnreadCheck(false, 42).toList(),
        )
        assertEquals(0, HelperSms.parseReadFlag("Row: 0 read=0\n"))
        assertEquals(1, HelperSms.parseReadFlag("Row: 0 read=1\n"))
        assertNull(HelperSms.parseReadFlag("No result found.\n"))
        assertNull(HelperSms.parseReadFlag("Error while accessing provider:sms\n"))
    }

    @Test
    fun deletingAConversationIsScopedToItsNumberInBothStoresAndToTheDateThePcShowed() {
        val upto = HelperSms.SmsDeleteTarget.Upto(1_700_000_123_456)
        // The texts' dates keep their milliseconds while the conversation's is rounded down to
        // the second, so the bound is the end of that second; the picture messages' are in seconds.
        assertEquals(
            listOf(
                listOf("appops", "set", "com.android.shell", "WRITE_SMS", "allow"),
                listOf("content", "delete", "--uri", "content://sms", "--where", "thread_id=42 AND date<=1700000123999"),
                listOf("content", "delete", "--uri", "content://mms", "--where", "thread_id=42 AND date<=1700000123"),
                listOf("appops", "set", "com.android.shell", "WRITE_SMS", "ignore"),
            ),
            HelperSms.smsDeleteCommands(42, upto, "ignore").map { it.toList() },
        )
        assertEquals(
            listOf(
                listOf("content", "query", "--uri", "content://sms", "--projection", "_id", "--where", "thread_id=42 AND date<=1700000123999"),
                listOf("content", "query", "--uri", "content://mms", "--projection", "_id", "--where", "thread_id=42 AND date<=1700000123"),
            ),
            HelperSms.smsDeleteChecks(42, upto).map { it.toList() },
        )
    }

    @Test
    fun theNewestTextIsInsideTheBoundEvenWhenTheConversationsDateIsRoundedDown() {
        // The conversation list says 12:00:00.000; its newest text is dated 12:00:00.734.
        val listed = 1_700_000_000_000L
        val newest = listed + 734
        assertTrue(newest <= HelperSms.smsDateBound("sms", listed))
        // A text a second later, which the PC never showed, stays.
        assertTrue(listed + 1_000 > HelperSms.smsDateBound("sms", listed))
        // A bound already in milliseconds (the newest message the open conversation showed) keeps its second.
        assertEquals(1_700_000_000_999L, HelperSms.smsDateBound("sms", newest))
        assertEquals(1_700_000_000L, HelperSms.smsDateBound("mms", newest))
    }

    @Test
    fun deletingMessagesNamesOnlyThoseNumbersAndOnlyTheStoresTheyAreIn() {
        val ids = HelperSms.SmsDeleteTarget.Only(HelperSms.parseSmsIds("sms:5,sms:6,mms:7")!!)
        assertEquals(
            listOf(
                listOf("appops", "set", "com.android.shell", "WRITE_SMS", "allow"),
                listOf("content", "delete", "--uri", "content://sms", "--where", "thread_id=42 AND _id IN (5,6)"),
                listOf("content", "delete", "--uri", "content://mms", "--where", "thread_id=42 AND _id IN (7)"),
                listOf("appops", "set", "com.android.shell", "WRITE_SMS", "default"),
            ),
            HelperSms.smsDeleteCommands(42, ids, "default").map { it.toList() },
        )
        val onlyPictures = HelperSms.SmsDeleteTarget.Only(HelperSms.parseSmsIds("mms:7")!!)
        assertEquals(
            listOf(listOf("content", "delete", "--uri", "content://mms", "--where", "thread_id=42 AND _id IN (7)")),
            HelperSms.smsDeleteCommands(42, onlyPictures, "default").map { it.toList() }.drop(1).dropLast(1),
        )
        assertEquals(
            listOf(listOf("content", "query", "--uri", "content://mms", "--projection", "_id", "--where", "thread_id=42 AND _id IN (7)")),
            HelperSms.smsDeleteChecks(42, onlyPictures).map { it.toList() },
        )
    }

    @Test
    fun anythingButNumbersIsRefusedBeforeAShellSeesIt() {
        for (bad in listOf("", "5", "sms:", "sms:x", "sms:5,", "sms:5;reboot", "sms:5 OR 1=1", "sms:-1", "sms:0", "wap:5", "sms:1234567890123456789")) {
            assertNull(bad, HelperSms.parseSmsIds(bad))
        }
        val unread = HelperSms.parseSmsUnreadRequest("3 mms 9")!!
        assertEquals(Triple(3L, true, 9L), Triple(unread.seq, unread.mms, unread.id))
        for (bad in listOf("", "3 mms", "3 sms 9 9", "x sms 9", "3 wap 9", "3 sms 0", "3 sms 9;reboot", "3 sms -9")) {
            assertNull(bad, HelperSms.parseSmsUnreadRequest(bad))
        }
        val bounded = HelperSms.parseSmsDeleteRequest("4 42 @1700000123456")!!
        assertEquals(Pair(4L, 42L), Pair(bounded.seq, bounded.thread))
        assertEquals(1_700_000_123_456L, (bounded.target as HelperSms.SmsDeleteTarget.Upto).before)
        val some = HelperSms.parseSmsDeleteRequest("4 42 sms:5,mms:6")!!.target as HelperSms.SmsDeleteTarget.Only
        assertEquals(listOf(5L), some.ids.sms)
        assertEquals(listOf(6L), some.ids.mms)
        // A conversation without its date, or a list that doesn't parse, deletes nothing.
        for (bad in listOf("", "4", "4 42", "4 0 @5", "4 x @5", "4 42 sms:5;reboot", "4 42 5", "4 42 sms:5 sms:6", "4 42 @", "4 42 @0", "4 42 @-5", "4 42 @x", "4 42 @5;reboot", "4 42 @5 sms:1")) {
            assertNull(bad, HelperSms.parseSmsDeleteRequest(bad))
        }
    }

    @Test
    fun aClipboardWriteTheAppWaitsOnCarriesItsNumber() {
        // As the app sends it: text, no HTML (two spaces), not sensitive.
        assertEquals(Pair(7L, "aGk=  0"), HelperClipboard.parseClipboardWrite("7 aGk=  0"))
        assertEquals(Pair(8L, "aGk= PGI+aGk8L2I+ 1"), HelperClipboard.parseClipboardWrite("8 aGk= PGI+aGk8L2I+ 1"))
        for (bad in listOf("", "7", "7 ", "x aGk=  0", "-7 aGk=  0", " 7 aGk=  0", "1234567890123456789 aGk=  0")) {
            assertNull(bad, HelperClipboard.parseClipboardWrite(bad))
        }
    }

    @Test
    fun aClipboardWriteOnlyTookWhenItReadsBack() {
        assertTrue(HelperClipboard.clipboardTook("hello", "hello"))
        // Windows line ends read back as they were written, or as Android's.
        assertTrue(HelperClipboard.clipboardTook("a\r\nb", "a\nb"))
        // The shell can't read the clipboard: setPrimaryClip took it, nothing says otherwise.
        assertTrue(HelperClipboard.clipboardTook("hello", null))
        // The phone kept what was there before, or nothing with text (#1049).
        assertFalse(HelperClipboard.clipboardTook("hello", "an older copy"))
        assertFalse(HelperClipboard.clipboardTook("hello", ""))
    }

    @Test
    fun aClipboardReadCarriesItsSequenceAndRoundTripsThroughTheAppParser() {
        assertEquals(12L, HelperClipboard.parseClipboardRead("12"))
        assertEquals(12L, HelperClipboard.parseClipboardRead(" 12 "))
        for (bad in listOf("", " ", "x", "-1", "12 34", "1234567890123456789")) {
            assertNull(bad, HelperClipboard.parseClipboardRead(bad))
        }

        val emptyLine = HelperClipboard.formatClipboardReadReply(
            seq = 3L,
            text = null,
            html = null,
            sensitive = false,
            own = false,
            timestampMs = 0L,
        )
        assertEquals(Pair(3L, Elevated.ClipboardRead.Empty), Elevated.parseClipboardReadReply(emptyLine))

        val blankLine = HelperClipboard.formatClipboardReadReply(
            seq = 4L,
            text = "  \n ",
            html = null,
            sensitive = false,
            own = false,
            timestampMs = 5_000L,
        )
        assertEquals(Pair(4L, Elevated.ClipboardRead.Empty), Elevated.parseClipboardReadReply(blankLine))

        val richLine = HelperClipboard.formatClipboardReadReply(
            seq = 5L,
            text = "你好, world",
            html = "<b>你好</b>",
            sensitive = false,
            own = false,
            timestampMs = 1_700_000_123_456L,
        )
        assertEquals(
            Pair(
                5L,
                Elevated.ClipboardRead.Clip(
                    text = "你好, world",
                    html = "<b>你好</b>",
                    sensitive = false,
                    own = false,
                    timestampMs = 1_700_000_123_456L,
                ),
            ),
            Elevated.parseClipboardReadReply(richLine),
        )

        val sensitiveOwnLine = HelperClipboard.formatClipboardReadReply(
            seq = 6L,
            text = "secret",
            html = null,
            sensitive = true,
            own = true,
            timestampMs = -5L,
        )
        assertEquals(
            Pair(
                6L,
                Elevated.ClipboardRead.Clip(
                    text = "secret",
                    html = null,
                    sensitive = true,
                    own = true,
                    timestampMs = 0L,
                ),
            ),
            Elevated.parseClipboardReadReply(sensitiveOwnLine),
        )

        for (malformed in listOf("", "SW 1 ok", "CR\t1", "CR\tx\tempty", "CR\t1\tclip\tshort", "CR\t1\tclip\t!!!notb64!!!\t\t0\t0\t1")) {
            assertNull(malformed, Elevated.parseClipboardReadReply(malformed))
        }
    }

    @Test
    fun noRowsAreOnlyCountedFromARealResult() {
        assertEquals(0, HelperSms.parseRowCount("No result found.\n"))
        assertEquals(2, HelperSms.parseRowCount("Row: 0 _id=5\nRow: 1 _id=6\n"))
        assertNull(HelperSms.parseRowCount(""))
        assertNull(HelperSms.parseRowCount("Error while accessing provider:sms\n"))
    }

    @Test
    fun theWriteModeIsPutBackToWhatItWas() {
        assertEquals("ignore", HelperSms.parseAppOpMode("WRITE_SMS: ignore\n"))
        assertEquals("allow", HelperSms.parseAppOpMode("WRITE_SMS: allow; time=+3d2h ago\n"))
        assertEquals("default", HelperSms.parseAppOpMode("No operations.\n"))
        assertNull(HelperSms.parseAppOpMode(""))
        assertNull(HelperSms.parseAppOpMode("WRITE_SMS: reboot"))
    }

    @Test
    fun secondaryUserProfilesAndClonedAppLinesParseCleanly() {
        // Captured from `adb shell dumpsys user` on Xiaomi Redmi Note 9 Pro (Android 12 / MIUI 14, XSpace user 999).
        val xiaomiDumpsys = """
            Current user: 0

            Users:
              UserInfo{0:Owner:c13} serialNo=0 isPrimary=true
                Type: android.os.usertype.full.SYSTEM
                Flags: 3091 (ADMIN|FULL|INITIALIZED|PRIMARY|SYSTEM)
                State: RUNNING_UNLOCKED
                Created: <unknown>
                Last logged in: +7d12h58m52s750ms ago
                Last logged in fingerprint: Redmi/joyeuse_id/joyeuse:12/SKQ1.211019.001/V14.0.1.0.SJZIDXM:user/release-keys
                Start time: +7d12h59m4s263ms ago
                Unlock time: +7d12h58m52s422ms ago
                Has profile owner: false
                Restrictions:
                  none
                Device policy global restrictions:
                  null
                Device policy local restrictions:
                  none
                Effective restrictions:
                  none
                Ignore errors preparing storage: false
              UserInfo{999:XSpace:801010} serialNo=10 isPrimary=false parentId=0
                Type: android.os.usertype.profile.CLONE
                Flags: 8392720 (INITIALIZED|PROFILE|800000)
                State: RUNNING_UNLOCKED
                Created: +490d11h19m52s137ms ago
                Last logged in: +7d12h58m50s971ms ago
                Last logged in fingerprint: Redmi/joyeuse_id/joyeuse:12/SKQ1.211019.001/V14.0.1.0.SJZIDXM:user/release-keys
                Start time: +7d12h58m55s813ms ago
                Unlock time: +7d12h58m50s218ms ago
                Has profile owner: false
                Restrictions:
                  none
                Device policy global restrictions:
                  null
                Device policy local restrictions:
                  none
                Effective restrictions:
                  none
                Ignore errors preparing storage: false

            Device properties:
              Device owner id:-10000
              Started users state: [0=RUNNING_UNLOCKED, 999=RUNNING_UNLOCKED]
              Max users: 4 (limit reached: false)
        """.trimIndent()
        assertEquals(
            listOf(HelperApps.OwnedProfile(999, "clone")),
            HelperApps.parseOwnedSecondaryProfiles(xiaomiDumpsys, ownerUserId = 0),
        )

        // AOSP UserManagerService.dumpUserLocked profile coverage (Work, Quiet Mode, Private Space, Clone, Locked, Secondary, Guest).
        val aospDumpsys = """
            Users:
              UserInfo{0:Owner:4c13} serialNo=0 isPrimary=true
                Type: android.os.usertype.full.SYSTEM
                Flags: 19475 (ADMIN|FULL|INITIALIZED|MAIN|PRIMARY|SYSTEM)
                State: RUNNING_UNLOCKED
              UserInfo{10:Work profile:1030} serialNo=10 isPrimary=false parentId=0
                Type: android.os.usertype.profile.MANAGED
                Flags: 4144 (INITIALIZED|MANAGED_PROFILE|PROFILE)
                State: RUNNING_UNLOCKED
              UserInfo{11:QuietWork:10b0} serialNo=11 isPrimary=false parentId=0
                Type: android.os.usertype.profile.MANAGED
                Flags: 4272 (INITIALIZED|MANAGED_PROFILE|PROFILE|QUIET_MODE)
                State: RUNNING_UNLOCKED
              UserInfo{12:Private space:10001010} serialNo=12 isPrimary=false parentId=0
                Type: android.os.usertype.profile.PRIVATE
                Flags: 268439568 (INITIALIZED|PRIVATE_PROFILE|PROFILE)
                State: RUNNING_UNLOCKED
              UserInfo{13:Clone:20001010} serialNo=13 isPrimary=false parentId=0
                Type: android.os.usertype.profile.CLONE
                Flags: 536875024 (INITIALIZED|PROFILE)
                State: RUNNING_UNLOCKED
              UserInfo{14:LockedClone:20001010} serialNo=14 isPrimary=false parentId=0
                Type: android.os.usertype.profile.CLONE
                Flags: 536875024 (INITIALIZED|PROFILE)
                State: RUNNING_LOCKED
              UserInfo{15:RemovingWork:1030} serialNo=15 isPrimary=false parentId=0 <removing>
                Type: android.os.usertype.profile.MANAGED
                Flags: 4144 (INITIALIZED|MANAGED_PROFILE|PROFILE)
                State: RUNNING_UNLOCKED
              UserInfo{150:Secure Folder:10021030} serialNo=150 isPrimary=false parentId=0
                Type: com.samsung.android.knox.usertype.SECURE_FOLDER
                Flags: 268570672 (INITIALIZED|MANAGED_PROFILE|PROFILE)
                State: RUNNING_UNLOCKED
              UserInfo{151:Secure Folder Legacy:10021030} serialNo=151 isPrimary=false parentId=0
                Type: android.os.usertype.profile.MANAGED
                Flags: 268570672 (INITIALIZED|MANAGED_PROFILE|PROFILE|SECURE_FOLDER)
                State: RUNNING_UNLOCKED
              UserInfo{152:Knox Workspace:10021030} serialNo=152 isPrimary=false parentId=0
                Type: android.os.usertype.profile.SECURE_FOLDER
                Flags: 268570672 (INITIALIZED|PROFILE|KNOX)
                State: RUNNING_UNLOCKED
              UserInfo{16:Alice:412} serialNo=16 isPrimary=false
                Type: android.os.usertype.full.SECONDARY
                Flags: 1042 (ADMIN|FULL|INITIALIZED)
                State: RUNNING_UNLOCKED
              UserInfo{17:Guest:404} serialNo=17 isPrimary=false
                Type: android.os.usertype.full.GUEST
                Flags: 1028 (FULL|GUEST)
                State: RUNNING_UNLOCKED
              UserInfo{100001:OutOfRange:1010} serialNo=100001 isPrimary=false parentId=0
                Type: android.os.usertype.profile.CLONE
                Flags: 4112 (INITIALIZED|PROFILE)
                State: RUNNING_UNLOCKED
        """.trimIndent()
        assertEquals(
            listOf(
                HelperApps.OwnedProfile(10, "work"),
                HelperApps.OwnedProfile(13, "clone"),
            ),
            HelperApps.parseOwnedSecondaryProfiles(aospDumpsys, ownerUserId = 0),
        )
        assertTrue(HelperApps.isExcludedProfileType("android.os.usertype.profile.PRIVATE"))
        assertTrue(HelperApps.isExcludedProfileType("com.samsung.android.knox.usertype.SECURE_FOLDER"))
        assertTrue(HelperApps.isExcludedProfileType("android.os.usertype.profile.SECURE_FOLDER"))
        assertFalse(HelperApps.isExcludedProfileType("android.os.usertype.profile.MANAGED"))
        assertFalse(HelperApps.isExcludedProfileType("android.os.usertype.profile.CLONE"))

        // Generic One UI / Knox Secure Folder fallback when type & flags are generic MANAGED_PROFILE.
        val samsungFallbackDumpsys = """
            Users:
              UserInfo{10:Work:10001030} serialNo=10 isPrimary=false parentId=0
                Type: android.os.usertype.profile.MANAGED
                Flags: 4144 (INITIALIZED|MANAGED_PROFILE|PROFILE)
                State: RUNNING_UNLOCKED
              UserInfo{95:DualApp:20001010} serialNo=95 isPrimary=false parentId=0
                Type: android.os.usertype.profile.CLONE
                Flags: 4112 (INITIALIZED|PROFILE)
                State: RUNNING_UNLOCKED
              UserInfo{128:AppTwin:20001010} serialNo=128 isPrimary=false parentId=0
                Type: android.os.usertype.profile.CLONE
                Flags: 4112 (INITIALIZED|PROFILE)
                State: RUNNING_UNLOCKED
              UserInfo{150:Work profile:10000030} serialNo=150 isPrimary=false parentId=0
                Type: android.os.usertype.profile.MANAGED
                Flags: 4144 (INITIALIZED|MANAGED_PROFILE|PROFILE)
                State: RUNNING_UNLOCKED
              UserInfo{12:Secure Folder:10000030} serialNo=12 isPrimary=false parentId=0
                Type: android.os.usertype.profile.MANAGED
                Flags: 4144 (INITIALIZED|MANAGED_PROFILE|PROFILE)
                State: RUNNING_UNLOCKED
              UserInfo{13:安全文件夹:10000030} serialNo=13 isPrimary=false parentId=0
                Type: android.os.usertype.profile.MANAGED
                Flags: 4144 (INITIALIZED|MANAGED_PROFILE|PROFILE)
                State: RUNNING_UNLOCKED
        """.trimIndent()
        assertEquals(
            listOf(
                HelperApps.OwnedProfile(10, "work"),
                HelperApps.OwnedProfile(95, "clone"),
                HelperApps.OwnedProfile(128, "clone"),
            ),
            HelperApps.parseOwnedSecondaryProfiles(samsungFallbackDumpsys, ownerUserId = 0),
        )
        assertTrue(HelperApps.shouldExcludeSamsungProfile(150, "work", isSamsungDevice = false, reflectionResult = false))
        assertTrue(HelperApps.shouldExcludeSamsungProfile(10, "work", isSamsungDevice = true, reflectionResult = null))
        assertFalse(HelperApps.shouldExcludeSamsungProfile(10, "work", isSamsungDevice = true, reflectionResult = false))
        assertFalse(HelperApps.shouldExcludeSamsungProfile(95, "clone", isSamsungDevice = true, reflectionResult = null))
        assertFalse(HelperApps.shouldExcludeSamsungProfile(10, "work", isSamsungDevice = false, reflectionResult = false))
        assertEquals(
            emptyList<HelperApps.OwnedProfile>(),
            HelperApps.parseOwnedSecondaryProfiles("  UserInfo{0:Owner:c13} serialNo=0 isPrimary=true\n    State: RUNNING_UNLOCKED"),
        )

        // Captured from Honor MagicOS (HONOR MLY-AN00, Android 17, #896/#1152): App Twin uses
        // `android.os.usertype.full.SECONDARY` with `parentId=0` and `CLONED_PROFILE` (0x04000000) without `FLAG_PROFILE`.
        val honorAppTwinDumpsys = """
            Users:
              UserInfo{0:Owner:4c13} serialNo=0 isPrimary=true
                Type: android.os.usertype.full.SYSTEM
                Flags: 19475 (ADMIN|FULL|INITIALIZED|MAIN|PRIMARY|SYSTEM)
                State: RUNNING_UNLOCKED
              UserInfo{128:分身应用:4000410} serialNo=10 isPrimary=false parentId=0
                Type: android.os.usertype.full.SECONDARY
                Flags: 67109904 (CLONED_PROFILE|FULL|INITIALIZED)
                State: RUNNING_UNLOCKED
              UserInfo{129:LockedTwin:4000410} serialNo=11 isPrimary=false parentId=0
                Type: android.os.usertype.full.SECONDARY
                Flags: 67109904 (CLONED_PROFILE|FULL|INITIALIZED)
                State: RUNNING_LOCKED
              UserInfo{130:UnownedTwin:4000410} serialNo=12 isPrimary=false
                Type: android.os.usertype.full.SECONDARY
                Flags: 67109904 (CLONED_PROFILE|FULL|INITIALIZED)
                State: RUNNING_UNLOCKED
              UserInfo{131:FullNonClone:410} serialNo=13 isPrimary=false parentId=0
                Type: android.os.usertype.full.SECONDARY
                Flags: 1040 (FULL|INITIALIZED)
                State: RUNNING_UNLOCKED
              UserInfo{132:GuestTwin:4000404} serialNo=14 isPrimary=false parentId=0
                Type: android.os.usertype.full.GUEST
                Flags: 67109892 (CLONED_PROFILE|FULL|GUEST)
                State: RUNNING_UNLOCKED
        """.trimIndent()
        assertEquals(
            listOf(HelperApps.OwnedProfile(128, "clone")),
            HelperApps.parseOwnedSecondaryProfiles(honorAppTwinDumpsys, ownerUserId = 0),
        )

        // Captured from `adb shell cmd package query-activities --brief -a android.intent.action.MAIN -c android.intent.category.LAUNCHER --user 999`.
        val activities = """
            1 activities found:
              Activity #0:
                priority=0 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=false
                com.whatsapp/.Main
        """.trimIndent()
        assertEquals(
            listOf("com.whatsapp"),
            HelperApps.parseQueryActivitiesPackages(activities),
        )

        assertEquals(0, HelperApps.parseAppWindowUser("0"))
        assertEquals(999, HelperApps.parseAppWindowUser("999"))
        assertNull(HelperApps.parseAppWindowUser("-1"))
        assertNull(HelperApps.parseAppWindowUser("100001"))
        assertNull(HelperApps.parseAppWindowUser("abc"))

        assertEquals(
            Elevated.SecondaryUserApp(10, "work", "com.slack", "Slack"),
            Elevated.parseSecondaryAppLine("10\twork\tcom.slack\tSlack"),
        )
        assertEquals(
            Elevated.SecondaryUserApp(999, "clone", "com.whatsapp", "WhatsApp"),
            Elevated.parseSecondaryAppLine("999\tclone\tcom.whatsapp\tWhatsApp"),
        )
        assertEquals(
            Elevated.SecondaryUserApp(128, "clone", "com.tencent.mm", ""),
            Elevated.parseSecondaryAppLine("128\tclone\tcom.tencent.mm\t"),
        )
        assertNull(Elevated.parseSecondaryAppLine("10\tprivate\tcom.slack\tSlack"))
        assertNull(Elevated.parseSecondaryAppLine("0\twork\tcom.whatsapp\tOwner"))
        assertNull(Elevated.parseSecondaryAppLine("999\tclone\tnot a package\tBad"))
    }

    @Test
    fun anythingElseIsRefused() {
        assertFalse(HelperAllowedCommands.isAllowedCommand("settings put system screen_brightness 256"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("settings put global adb_enabled 1"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("reboot"))
        assertFalse(HelperAllowedCommands.isAllowedCommand(""))
    }

    @Test
    fun aPcsRequestForAnAppRunsItsOneCommandAndSaysHowItWent() {
        val ran = mutableListOf<List<String>>()
        fun answer(request: String, exitCode: Int = 0, output: String = "") =
            InputServer.manageAnswer(request, play = false) { command -> ran += command; exitCode to output }

        assertEquals(InputServer.MANAGE_DONE, answer("MANAGE clear_data com.example.chat", output = "Success\n"))
        assertEquals(listOf("pm", "clear", "--user", "0", "com.example.chat"), ran.single())
        assertEquals(
            InputServer.MANAGE_DONE,
            answer("MANAGE off com.example.chat", output = "Package com.example.chat new state: disabled-user\n"),
        )
        assertEquals(InputServer.MANAGE_FAILED, answer("MANAGE clear_data com.example.chat", output = "Failed\n"))
        assertEquals(InputServer.MANAGE_FAILED, answer("MANAGE force_stop com.example.chat", exitCode = 255))
        // A command that didn't finish in time.
        assertEquals(InputServer.MANAGE_FAILED, InputServer.manageAnswer("MANAGE on com.example.chat", play = false) { null })

        // The helper checks again: nothing runs for these.
        ran.clear()
        for (request in listOf(
            "MANAGE off com.android.shell",
            "MANAGE clear_data app.nectarlink.android",
            "MANAGE off sn.nectarlink.services",
            "MANAGE clear_cache com.example.chat",
            "MANAGE remove com.android.systemui",
            "MANAGE remove_keep_data app.nectarlink.android",
            "MANAGE off com.example.chat --user 10",
            "MANAGE off com.example.chat;reboot",
            "MANAGE off",
            "MANAGE  off com.example.chat",
            "MANAGEoff com.example.chat",
        )) {
            assertEquals(request, InputServer.MANAGE_REFUSED, answer(request, output = "Success\n"))
        }
        assertTrue(ran.isEmpty())
        // App info opens for a protected app too: it changes nothing.
        assertEquals(InputServer.MANAGE_DONE, answer("MANAGE info com.android.settings"))

        // Removing, keeping the data or not, and restoring (#762): each its one command.
        ran.clear()
        assertEquals(InputServer.MANAGE_DONE, answer("MANAGE remove com.example.bloat", output = "Success\n"))
        assertEquals(InputServer.MANAGE_DONE, answer("MANAGE remove_keep_data com.example.chat", output = "Success\n"))
        assertEquals(
            InputServer.MANAGE_DONE,
            answer("MANAGE restore com.example.bloat", output = "Package com.example.bloat installed for user: 0\n"),
        )
        assertEquals(
            listOf(
                listOf("pm", "uninstall", "--user", "0", "com.example.bloat"),
                listOf("pm", "uninstall", "-k", "--user", "0", "com.example.chat"),
                listOf("cmd", "package", "install-existing", "--user", "0", "com.example.bloat"),
            ),
            ran,
        )
        assertEquals(
            InputServer.MANAGE_FAILED,
            answer("MANAGE remove com.example.bloat", exitCode = 1, output = "Failure [DELETE_FAILED_INTERNAL_ERROR]\n"),
        )
    }

    /** The Play build: a PC doesn't stop, clear or turn off other apps (#762 is GitHub and F-Droid only). */
    @Test
    fun thePlayBuildsHelperRefusesToLookAfterApps() {
        val ran = mutableListOf<List<String>>()
        for (request in listOf("MANAGE force_stop com.example.chat", "MANAGE clear_data com.example.chat", "MANAGE off com.example.chat", "MANAGE info com.example.chat")) {
            assertEquals(request, InputServer.MANAGE_REFUSED, InputServer.manageAnswer(request, play = true) { command -> ran += command; 0 to "Success\n" })
        }
        assertTrue(ran.isEmpty())
    }

    @Test
    fun theAppReadsTheHelpersAnswer() {
        assertEquals(Elevated.ManageReply.DONE, Elevated.parseManageReply(InputServer.MANAGE_DONE))
        assertEquals(Elevated.ManageReply.DONE, Elevated.parseManageReply("OK\r"))
        assertEquals(Elevated.ManageReply.REFUSED, Elevated.parseManageReply(InputServer.MANAGE_REFUSED))
        assertEquals(Elevated.ManageReply.FAILED, Elevated.parseManageReply(InputServer.MANAGE_FAILED))
        // The helper went away before answering.
        assertEquals(Elevated.ManageReply.FAILED, Elevated.parseManageReply(null))
        assertEquals(Elevated.ManageReply.FAILED, Elevated.parseManageReply("OKAY"))
    }

    @Test
    fun aPcsRequestsForAppsAreNotGeneralCommands() {
        assertFalse(HelperAllowedCommands.isAllowedCommand("pm disable-user --user 0 com.example.chat"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("pm clear --user 0 com.example.chat"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("am force-stop --user 0 com.example.chat"))
        assertFalse(HelperAllowedCommands.isAllowedCommand("pm enable --user 0 com.example.chat"))
    }

    @Test
    fun shellContentUriValidationBlocksUnsafeSchemesAuthoritiesAndOwnProvider() {
        val pkg = "app.nectarlink"
        assertTrue(HelperClipboard.isSafeShellContentUri("content://media/external/images/media/42", "content", "media", pkg))
        assertTrue(
            HelperClipboard.isSafeShellContentUri(
                "content://com.android.chrome.FileProvider/images/pic.png",
                "content",
                "com.android.chrome.FileProvider",
                pkg,
            ),
        )
        assertTrue(
            HelperClipboard.isSafeShellContentUri(
                "content://10@com.example.app.provider/img/1",
                "content",
                "10@com.example.app.provider",
                pkg,
            ),
        )
        assertFalse(HelperClipboard.isSafeShellContentUri("file:///sdcard/a.png", "file", "", pkg))
        assertFalse(HelperClipboard.isSafeShellContentUri("content://sms/inbox", "content", "sms", pkg))
        assertFalse(HelperClipboard.isSafeShellContentUri("content://0@contacts/people/1", "content", "0@contacts", pkg))
        assertFalse(HelperClipboard.isSafeShellContentUri("content://app.nectarlink.files/clipboard/Image.png", "content", "app.nectarlink.files", pkg))
        assertFalse(HelperClipboard.isSafeShellContentUri("content://0@app.nectarlink.files/received/a.jpg", "content", "0@app.nectarlink.files", pkg))
        assertFalse(HelperClipboard.isSafeShellContentUri("content://app.nectarlink.shizuku/x", "content", "app.nectarlink.shizuku", pkg))
        assertFalse(HelperClipboard.isSafeShellContentUri("-uri", "content", "media", pkg))
        assertFalse(HelperClipboard.isSafeShellContentUri("content://media/a\nb", "content", "media", pkg))
        assertFalse(HelperClipboard.isSafeShellContentUri("", "content", "media", pkg))
    }

    @Test
    fun contentGetTypeAndImageClipMimeResolutionAvoidsUnnecessaryProbing() {
        assertEquals("image/png", HelperClipboard.parseContentGetType("Result: image/png\n"))
        assertEquals("image/jpeg", HelperClipboard.parseContentGetType("  Result: IMAGE/JPEG\r\n"))
        assertNull(HelperClipboard.parseContentGetType("Result: null\n"))
        assertNull(HelperClipboard.parseContentGetType("No result found.\n"))
        assertNull(HelperClipboard.parseContentGetType("Error while accessing provider\n"))

        var probed = 0
        // Specific image MIME in ClipDescription resolves immediately without spawning content gettype.
        assertEquals("image/webp", HelperClipboard.resolveImageClipMime(listOf("image/webp")) { probed++; "image/png" })
        assertEquals(0, probed)

        // Specific non-image MIME returns null immediately without probing.
        assertNull(HelperClipboard.resolveImageClipMime(listOf("application/pdf")) { probed++; "image/png" })
        assertNull(HelperClipboard.resolveImageClipMime(listOf("text/plain")) { probed++; "image/png" })
        assertEquals(0, probed)

        // Wildcard image/* probes to refine or reject non-image provider types.
        assertEquals("image/png", HelperClipboard.resolveImageClipMime(listOf("image/*")) { probed++; "image/png" })
        assertEquals(1, probed)
        assertNull(HelperClipboard.resolveImageClipMime(listOf("image/*")) { probed++; "application/pdf" })
        assertEquals("image/*", HelperClipboard.resolveImageClipMime(listOf("image/*")) { probed++; null })

        // Empty or generic */* / text/uri-list descriptions probe and accept only image/*.
        assertEquals("image/jpeg", HelperClipboard.resolveImageClipMime(emptyList()) { "image/jpeg" })
        assertEquals("image/png", HelperClipboard.resolveImageClipMime(listOf("*/*")) { "image/png" })
        assertNull(HelperClipboard.resolveImageClipMime(listOf("application/octet-stream")) { "application/zip" })
        assertEquals("image/png", HelperClipboard.resolveImageClipMime(listOf("text/uri-list")) { "image/png" })
        assertNull(HelperClipboard.resolveImageClipMime(listOf("text/uri-list")) { "application/pdf" })
        assertNull(HelperClipboard.resolveImageClipMime(listOf("text/uri-list")) { null })

        // Mixed descriptions with a concrete MIME type keep the fast path without probing.
        var mixedProbes = 0
        assertEquals(
            "image/jpeg",
            HelperClipboard.resolveImageClipMime(listOf("text/uri-list", "image/jpeg")) { mixedProbes++; "image/png" },
        )
        assertNull(
            HelperClipboard.resolveImageClipMime(listOf("application/pdf", "text/uri-list")) { mixedProbes++; "image/png" },
        )
        assertEquals(0, mixedProbes)
    }

    @Test
    fun readStreamCappedStopsOnceLimitIsExceeded() {
        assertEquals(
            HelperClipboard.ReadBytesResult.Empty,
            HelperClipboard.readStreamCapped(java.io.ByteArrayInputStream(ByteArray(0)), 16),
        )
        val exact = ByteArray(16) { it.toByte() }
        val ok = HelperClipboard.readStreamCapped(java.io.ByteArrayInputStream(exact), 16) as HelperClipboard.ReadBytesResult.Ok
        assertEquals(exact.toList(), ok.bytes.toList())

        val tooBig = ByteArray(17) { 1 }
        assertEquals(
            HelperClipboard.ReadBytesResult.TooLarge,
            HelperClipboard.readStreamCapped(java.io.ByteArrayInputStream(tooBig), 16),
        )
    }

    @Test
    fun clipboardImageControlLinesRoundTripThroughElevatedParser() {
        val uri = "content://com.android.chrome.FileProvider/images/photo.png"
        val readyLine = HelperClipboard.formatClipboardImageNotice(
            imgSeq = 7L,
            mime = "image/png",
            size = 123_456L,
            uri = uri,
            timestampMs = 1_700_000_000_000L,
        )
        assertEquals(
            Elevated.ClipboardImageEvent.Ready(
                seq = 7L,
                mime = "image/png",
                size = 123_456L,
                uri = uri,
                timestampMs = 1_700_000_000_000L,
            ),
            Elevated.parseClipboardImageEvent(readyLine),
        )

        val largeLine = HelperClipboard.formatClipboardImageTooLarge(uri, 1_700_000_001_000L)
        assertEquals(
            Elevated.ClipboardImageEvent.TooLarge(uri, 1_700_000_001_000L),
            Elevated.parseClipboardImageEvent(largeLine),
        )

        // Malformed, non-image, zero-size, or over-cap notices are rejected.
        val b64Uri = java.util.Base64.getEncoder().encodeToString(uri.toByteArray(Charsets.UTF_8))
        assertNull(Elevated.parseClipboardImageEvent("CLIPIMG\t0\timage/png\t10\t$b64Uri\t1000"))
        assertNull(Elevated.parseClipboardImageEvent("CLIPIMG\t1\tapplication/pdf\t10\t$b64Uri\t1000"))
        assertNull(Elevated.parseClipboardImageEvent("CLIPIMG\t1\timage/png\t0\t$b64Uri\t1000"))
        assertNull(
            Elevated.parseClipboardImageEvent(
                "CLIPIMG\t1\timage/png\t${HelperClipboard.MAX_AUTO_CLIP_IMAGE_BYTES + 1L}\t$b64Uri\t1000",
            ),
        )
        assertNull(Elevated.parseClipboardImageEvent("CLIPIMG\t1\timage/png\t10\t!!!bad-b64!!!\t1000"))
        assertNull(Elevated.parseClipboardImageEvent("CLIPIMG_LARGE\t!!!bad-b64!!!\t1000"))
    }
}
