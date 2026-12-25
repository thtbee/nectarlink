// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.diag

import android.app.ActivityManager.RunningAppProcessInfo
import android.app.ApplicationExitInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Locale

class CrashesTest {
    @Test
    fun signaturesMatchTheCores() {
        // nectarlink_core::diag::crash::signature(&["exception", "app.nectarlink.android.Foo.bar",
        // "java.lang.IllegalStateException"]), so a phone's records group with the core's.
        assertEquals(
            "b3af6c6e31db",
            Crashes.signature("exception", "app.nectarlink.android.Foo.bar", "java.lang.IllegalStateException"),
        )
    }

    @Test
    fun anExceptionKeepsWhereAndWhatButNotItsMessage() {
        val error = IllegalStateException("can't send to Mum: 0712345678")
        error.stackTrace = arrayOf(
            StackTraceElement("java.util.ArrayList", "get", "ArrayList.java", 10),
            StackTraceElement("app.nectarlink.android.sms.Sender", "send", "Sender.kt", 42),
            StackTraceElement("app.nectarlink.android.sms.Queue", "drain", "Queue.kt", 7),
        )
        val record = Crashes.exceptionRecord(error, "main", "0.1.6", 100)
        assertEquals("exception", record.kind)
        assertEquals("app.nectarlink.android.sms.Sender.send < app.nectarlink.android.sms.Queue.drain", record.location)
        assertEquals("java.lang.IllegalStateException", record.message)
        assertFalse(record.toString().contains("0712"))
    }

    @Test
    fun theSameBugKeepsItsSignatureWhenLinesMove() {
        fun crashAt(line: Int) = IllegalStateException().apply {
            stackTrace = arrayOf(StackTraceElement("app.nectarlink.android.X", "y", "X.kt", line))
        }
        assertEquals(
            Crashes.exceptionRecord(crashAt(10), null, "0.1.6", 1).sig,
            Crashes.exceptionRecord(crashAt(99), null, "0.1.7", 2).sig,
        )
    }

    @Test
    fun framesKeepTheirLinesAndTheRootCauseOutsideOurCode() {
        // As #907 looked: a lazy list's repeated key, thrown in Compose under one of our lambdas.
        val root = IllegalArgumentException("Key \"pc/desk/vlc\" was already used.")
        root.stackTrace = arrayOf(
            StackTraceElement("androidx.compose.ui.layout.LayoutNodeSubcompositionsState", "subcompose", "L.kt", 1499),
            StackTraceElement("androidx.compose.foundation.lazy.layout.LazyLayoutKt", "measure", "L.kt", 2017),
            StackTraceElement("androidx.compose.runtime.Recomposer", "run", "R.kt", 3),
            StackTraceElement("java.lang.reflect.Method", "invoke", null, -2),
        )
        val error = RuntimeException(root)
        error.stackTrace = arrayOf(
            StackTraceElement("app.nectarlink.android.ui.WhatsNewKt\$\$ExternalSyntheticLambda6", "invoke", "W.kt", 2020),
            StackTraceElement("app.nectarlink.android.core.Core\$remoteKey\$1", "invokeSuspend", "C.kt", 77),
        )
        val record = Crashes.exceptionRecord(error, "main", "0.1.6", 100, build = 10_617)
        assertEquals(
            "app.nectarlink.android.ui.WhatsNewKt\$\$ExternalSyntheticLambda6.invoke:2020 < " +
                "app.nectarlink.android.core.Core\$remoteKey\$1.invokeSuspend:77",
            record.frames,
        )
        assertEquals(
            "androidx.compose.ui.layout.LayoutNodeSubcompositionsState.subcompose:1499 < " +
                "androidx.compose.foundation.lazy.layout.LazyLayoutKt.measure:2017 < " +
                "androidx.compose.runtime.Recomposer.run:3",
            record.cause,
        )
        assertEquals(10_617L, record.build)
        assertFalse(record.toString().contains("vlc"))
        // The extra fields leave the signature as it was, so earlier reports still group.
        val plain = Crashes.Record(record.kind, record.location, record.message, record.thread, record.version, record.at)
        assertEquals(plain.sig, record.sig)
    }

    @Test
    fun framesWithoutALineSayOnlyWhere() {
        val frames = listOf(StackTraceElement("java.lang.Thread", "run", null, -2))
        assertEquals("java.lang.Thread.run", Crashes.framesWithLines(frames))
        assertEquals(null, Crashes.framesWithLines(emptyList()))
    }

    @Test
    fun framesStopAtWholeFramesWithinTheLimit() {
        val long = "app.nectarlink.android." + "x".repeat(60)
        val frames = (1..3).map { StackTraceElement(long, "m", "X.kt", it) }
        assertEquals("$long.m:1 < $long.m:2", Crashes.framesWithLines(frames))
    }

    @Test
    fun aRecordFileCarriesTheNewFieldsAndReadsAsBefore() {
        val dir = java.nio.file.Files.createTempDirectory("crashes").toFile()
        try {
            val error = IllegalStateException().apply {
                stackTrace = arrayOf(StackTraceElement("app.nectarlink.android.X", "y", "X.kt", 12))
            }
            val record = Crashes.exceptionRecord(error, "main", "0.1.7", 100, build = 10_700)
            Crashes.save(dir, record)
            val json = org.json.JSONObject(dir.listFiles()!!.single().readText())
            assertEquals(record.sig, json.getString("sig"))
            assertEquals("app.nectarlink.android.X.y", json.getString("location"))
            assertEquals("app.nectarlink.android.X.y:12", json.getString("frames"))
            assertEquals("app.nectarlink.android.X.y:12", json.getString("cause"))
            assertEquals(10_700L, json.getLong("build"))
            assertFalse(json.has("memory"))
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun aCauseIsNamedToo() {
        val error = RuntimeException(IllegalArgumentException("x"))
        error.stackTrace = arrayOf(StackTraceElement("app.nectarlink.android.X", "y", "X.kt", 1))
        assertEquals(
            "java.lang.RuntimeException from java.lang.IllegalArgumentException",
            Crashes.exceptionRecord(error, null, "0.1.6", 1).message,
        )
    }

    @Test
    fun androidsExitReasonsMapToCrashesAndBackgroundKills() {
        val background = RunningAppProcessInfo.IMPORTANCE_CACHED
        val onScreen = RunningAppProcessInfo.IMPORTANCE_FOREGROUND
        assertEquals(Crashes.Outcome.Counted, Crashes.outcome(ApplicationExitInfo.REASON_CRASH, onScreen, 0))
        assertEquals(
            Crashes.Outcome.Crash("native", "<native>", "signal 11"),
            Crashes.outcome(ApplicationExitInfo.REASON_CRASH_NATIVE, onScreen, 11),
        )
        assertEquals(
            Crashes.Outcome.Crash("anr", "<main>", "not responding"),
            Crashes.outcome(ApplicationExitInfo.REASON_ANR, onScreen, 0),
        )
        assertEquals(Crashes.Outcome.BackgroundKill, Crashes.outcome(ApplicationExitInfo.REASON_LOW_MEMORY, background, 0))
        assertEquals(Crashes.Outcome.BackgroundKill, Crashes.outcome(ApplicationExitInfo.REASON_OTHER, background, 0))
        // Ended while on screen or as a foreground service: not a battery saver.
        assertEquals(Crashes.Outcome.Nothing, Crashes.outcome(ApplicationExitInfo.REASON_LOW_MEMORY, onScreen, 0))
        assertEquals(Crashes.Outcome.Nothing, Crashes.outcome(ApplicationExitInfo.REASON_USER_REQUESTED, background, 0))
    }

    @Test
    fun aPhoneEndingARunningConnectionIsToldFromTheUserAndFromIdleRuns() {
        val service = RunningAppProcessInfo.IMPORTANCE_FOREGROUND_SERVICE
        val onScreen = RunningAppProcessInfo.IMPORTANCE_FOREGROUND
        val idle = RunningAppProcessInfo.IMPORTANCE_CACHED
        // Makers' savers just kill it.
        assertTrue(Crashes.cutConnection(ApplicationExitInfo.REASON_SIGNALED, service, 9))
        assertTrue(Crashes.cutConnection(ApplicationExitInfo.REASON_OTHER, service, 0))
        assertTrue(Crashes.cutConnection(ApplicationExitInfo.REASON_LOW_MEMORY, service, 0))
        // Force stop, another signal, a crash.
        assertFalse(Crashes.cutConnection(ApplicationExitInfo.REASON_USER_REQUESTED, service, 0))
        assertFalse(Crashes.cutConnection(ApplicationExitInfo.REASON_SIGNALED, service, 15))
        assertFalse(Crashes.cutConnection(ApplicationExitInfo.REASON_CRASH, service, 0))
        // On screen, or with nothing to cut.
        assertFalse(Crashes.cutConnection(ApplicationExitInfo.REASON_SIGNALED, onScreen, 9))
        assertFalse(Crashes.cutConnection(ApplicationExitInfo.REASON_OTHER, idle, 0))
    }

    @Test
    fun onlyClosingsOfTheLastWeekCount() {
        val day = 24L * 3600 * 1000
        val now = 100 * day
        assertEquals(listOf(now - day), Crashes.recentClosings(listOf(now - 8 * day, now - day), now))
        val many = listOf(1L, 2, 3, 4).map { now - it * day }
        assertEquals("the newest", many.take(Crashes.OFTEN).reversed(), Crashes.recentClosings(many, now))
        // A clock set back.
        assertEquals(emptyList<Long>(), Crashes.recentClosings(listOf(now + day), now))
    }

    private class SystemGone : RuntimeException()

    @Test
    fun a_crash_from_androids_system_dying_is_not_kept() {
        val dead = SystemGone::class.java.name
        // As the phone wraps it: a RuntimeException caused by the system's death.
        assertTrue(Crashes.systemDying(RuntimeException(SystemGone()), dead))
        assertTrue(Crashes.systemDying(SystemGone(), dead))
        assertFalse(Crashes.systemDying(RuntimeException(IllegalStateException()), dead))
        assertFalse(Crashes.systemDying(IllegalStateException("android.os.DeadSystemException")))
    }

    @Test
    fun memoryFactsAreWholeMegabytesAndLeaveOutWhatCouldntBeRead() {
        val mb = 1024L * 1024L
        assertEquals(
            "max 256 MB, total 256 MB, free 0 MB, native 88 MB, binder proxies 6012, threads 143",
            Crashes.memoryFacts(256 * mb, 256 * mb, mb - 1, 88 * mb + 5, 6012, 143),
        )
        // A ROM that throws from the binder count, and no thread group.
        assertEquals(
            "max 512 MB, total 300 MB, free 12 MB, native 40 MB",
            Crashes.memoryFacts(512 * mb, 300 * mb, 12 * mb, 40 * mb, -1, -1),
        )
        assertEquals("", Crashes.memoryFacts(-1, -1, -1, -1, -1, -1))
    }

    @Test
    fun memoryNowReadsWhatItCanAndNeverThrows() {
        // Android's Debug isn't there in a unit test: those facts are left out, the rest stay.
        val facts = Crashes.memoryNow()!!
        assertTrue(facts, facts.startsWith("max "))
        assertTrue(facts, facts.contains("threads "))
        // Names and numbers, nothing else.
        assertTrue(facts, Regex("[a-z ]+ \\d+( MB)?(, [a-z ]+ \\d+( MB)?)*").matches(facts))
    }

    @Test
    fun runningOutOfMemoryIsFoundAsACauseToo() {
        assertTrue(Crashes.outOfMemory(OutOfMemoryError()))
        assertTrue(Crashes.outOfMemory(RuntimeException(IllegalStateException(OutOfMemoryError()))))
        assertFalse(Crashes.outOfMemory(StackOverflowError()))
        assertFalse(Crashes.outOfMemory(IllegalStateException("java.lang.OutOfMemoryError")))
    }

    @Test
    fun anOutOfMemoryRecordCarriesItsMemoryOutsideTheSignature() {
        val dir = java.nio.file.Files.createTempDirectory("crashes").toFile()
        try {
            val error = OutOfMemoryError("Failed to allocate a 24 byte allocation").apply {
                stackTrace = arrayOf(
                    StackTraceElement("android.os.BinderProxy", "getInstance", "BinderProxy.java", 1),
                    StackTraceElement("app.nectarlink.android.X", "y", "X.kt", 12),
                )
            }
            val plain = Crashes.exceptionRecord(error, "main", "0.1.7", 100)
            val record = plain.copy(memory = "max 256 MB, free 0 MB, binder proxies 6012")
            assertEquals(plain.sig, record.sig)
            Crashes.save(dir, record)
            val json = org.json.JSONObject(dir.listFiles()!!.single().readText())
            assertEquals("max 256 MB, free 0 MB, binder proxies 6012", json.getString("memory"))
            assertEquals("java.lang.OutOfMemoryError", json.getString("message"))
            assertFalse(json.toString().contains("24 byte"))
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun foregroundTimeoutNamesOnlyKnownServicesWithoutChangingTheSignature() {
        val timeout = IllegalStateException(
            "Context.startForegroundService() did not then call Service.startForeground(): " +
                "ServiceRecord{abc u0 app.nectarlink/.service.ConnectionService}",
        ).apply {
            stackTrace = arrayOf(
                StackTraceElement(
                    "android.app.ActivityThread",
                    "generateForegroundServiceDidNotStartInTimeException",
                    "ActivityThread.java",
                    2889,
                ),
            )
        }
        val plain = Crashes.exceptionRecord(timeout, "main", "0.1.7", 100)
        val withService = Crashes.exceptionRecord(
            timeout,
            "main",
            "0.1.7",
            100,
            timeoutClass = IllegalStateException::class.java.name,
        )
        assertEquals("ConnectionService", Crashes.foregroundTimeoutService(timeout, IllegalStateException::class.java.name))
        assertEquals(plain.sig, withService.sig)
        assertEquals(plain.location, withService.location)
        assertEquals(plain.message, withService.message)
        assertEquals(
            "service:ConnectionService < android.app.ActivityThread.generateForegroundServiceDidNotStartInTimeException:2889",
            withService.frames,
        )

        val unknown = IllegalStateException("Context.startForegroundService() for com.example/.SecretService user=alice")
        assertEquals(null, Crashes.foregroundTimeoutService(unknown, IllegalStateException::class.java.name))
        assertEquals(null, Crashes.foregroundTimeoutService(timeout))
    }

    @Test
    fun recordTimestampParsesAsciiAndLegacyUnicodeDigits() {
        assertEquals(1700000123L, Crashes.recordTimestamp("01700000123-abcdef012345.json"))
        // Legacy Arabic-Indic (U+0660..U+0669) and Extended Arabic-Indic (U+06F0..U+06F9) digits.
        assertEquals(103L, Crashes.recordTimestamp("\u0660\u0660\u0660\u0660\u0660\u0660\u0660\u0660\u0661\u0660\u0663-abcdef012345.json"))
        assertEquals(104L, Crashes.recordTimestamp("\u06F0\u06F0\u06F0\u06F0\u06F0\u06F0\u06F0\u06F0\u06F1\u06F0\u06F4-abcdef012345.json"))
        assertNull(Crashes.recordTimestamp("corrupt.json"))
        assertNull(Crashes.recordTimestamp("-abcdef012345.json"))
        assertNull(Crashes.recordTimestamp("12a45-abcdef012345.json"))
        assertNull(Crashes.recordTimestamp("99999999999999999999999999-abcdef012345.json"))
    }

    @Test
    fun saveUsesAsciiDigitsUnderArabicLocaleAndPrunesMixedLegacyNamesChronologically() {
        val dir = java.nio.file.Files.createTempDirectory("crashes-locale").toFile()
        val previousLocale = Locale.getDefault()
        try {
            // Seed legacy localized-digit filenames alongside an ASCII filename.
            val legacy100 = "\u0660\u0660\u0660\u0660\u0660\u0660\u0660\u0660\u0661\u0660\u0660-111111111111.json"
            val legacy101 = "\u0660\u0660\u0660\u0660\u0660\u0660\u0660\u0660\u0661\u0660\u0661-222222222222.json"
            val ascii102 = "00000000102-333333333333.json"
            val legacy103 = "\u0660\u0660\u0660\u0660\u0660\u0660\u0660\u0660\u0661\u0660\u0663-444444444444.json"
            val legacy104 = "\u06F0\u06F0\u06F0\u06F0\u06F0\u06F0\u06F0\u06F0\u06F1\u06F0\u06F4-555555555555.json"
            for (name in listOf(legacy100, legacy101, ascii102, legacy103, legacy104)) {
                dir.resolve(name).writeText("{}")
            }

            Locale.setDefault(Locale.forLanguageTag("ar-EG"))
            val record105 = Crashes.Record("exception", "app.nectarlink.A.b", "java.lang.IllegalStateException", "main", "0.1.7", at = 105L)
            val record106 = Crashes.Record("exception", "app.nectarlink.A.c", "java.lang.IllegalStateException", "main", "0.1.7", at = 106L)
            Crashes.save(dir, record105)
            Crashes.save(dir, record106)

            val expected105 = "00000000105-${record105.sig}.json"
            val expected106 = "00000000106-${record106.sig}.json"
            val kept = dir.listFiles()!!.map { it.name }.toSet()
            assertEquals(5, kept.size)
            assertEquals(setOf(ascii102, legacy103, legacy104, expected105, expected106), kept)
        } finally {
            Locale.setDefault(previousLocale)
            dir.deleteRecursively()
        }
    }
}
