// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.companion

import android.companion.CompanionDeviceService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Build
import android.os.IBinder
import android.os.Parcel
import androidx.test.filters.SdkSuppress
import androidx.test.platform.app.InstrumentationRegistry
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A paired PC coming near, told to the service the way Android 12 does it: both methods
 * are abstract there, and a missing one crashed the app (#959, #960).
 */
@SdkSuppress(minSdkVersion = Build.VERSION_CODES.S, maxSdkVersion = Build.VERSION_CODES.S_V2)
class PcCompanionServiceDeviceTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext

    /** Calls the service as the system does; the binder's class isn't public. */
    private fun tell(service: IBinder, transaction: Int) {
        val data = Parcel.obtain()
        try {
            data.writeInterfaceToken("android.companion.ICompanionDeviceService")
            data.writeString("02:00:5E:10:00:01")
            assertTrue("no such call", service.transact(transaction, data, null, IBinder.FLAG_ONEWAY))
        } finally {
            data.recycle()
        }
        // It's passed on to the main thread, where a missing method would end the app.
        instrumentation.waitForIdleSync()
    }

    @Test
    fun aPcComingNearAndLeavingDoesNotCrash() {
        val bound = LinkedBlockingQueue<IBinder>()
        val connection = object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName, service: IBinder) {
                bound.add(service)
            }

            override fun onServiceDisconnected(name: ComponentName) = Unit
        }
        val intent = Intent(context, PcCompanionService::class.java).setAction(CompanionDeviceService.SERVICE_INTERFACE)
        try {
            assertTrue("the service can't be bound", context.bindService(intent, connection, Context.BIND_AUTO_CREATE))
            val service = bound.poll(10, TimeUnit.SECONDS)
            assertNotNull("the service didn't start", service)
            tell(service!!, IBinder.FIRST_CALL_TRANSACTION) // onDeviceAppeared
            tell(service, IBinder.FIRST_CALL_TRANSACTION + 1) // onDeviceDisappeared
        } finally {
            context.unbindService(connection)
        }
    }
}
