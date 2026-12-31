// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.elevated.InputServer.PKG

/**
 * The phone's apps for the PC, as the shell sees them: the launchable ones of the
 * main user's other profiles (`APPS`) and every app of the main user (`ALLAPPS`).
 * Profiles that are locked, paused or meant to stay hidden are left out.
 */
internal object HelperApps {
    internal const val MAX_APP_USER = 100_000

    internal data class OwnedProfile(val userId: Int, val kind: String)

    internal data class SecondaryAppList(val ownerUserId: Int, val apps: Set<Pair<Int, String>>)

    @Volatile internal var lastSecondaryAppList: SecondaryAppList? = null
        private set

    private const val FLAG_GUEST = 0x00000004
    private const val FLAG_MANAGED_PROFILE = 0x00000020
    private const val FLAG_DISABLED = 0x00000040
    private const val FLAG_QUIET_MODE = 0x00000080
    private const val FLAG_PROFILE = 0x00001000
    // Honor MagicOS / Huawei EMUI App Twin flag (`CLONED_PROFILE` on a `full.SECONDARY` user with `parentId=0`, #896).
    private const val FLAG_CLONED_PROFILE = 0x04000000

    internal fun parseAppWindowUser(arg: String?): Int? =
        arg?.toIntOrNull()?.takeIf { it in 0..MAX_APP_USER }

    internal fun isExcludedProfileType(userType: String): Boolean {
        if (userType.isEmpty()) return false
        if (userType.startsWith("android.os.usertype.full.")) return true
        val upper = userType.uppercase(java.util.Locale.ROOT)
        return upper == "PRIVATE" ||
            upper.endsWith(".PRIVATE") ||
            "SECURE_FOLDER" in upper ||
            "SECUREFOLDER" in upper ||
            "KNOX" in upper
    }

    /**
     * Samsung Knox / Secure Folder containers historically allocate user IDs starting at 150
     * (keeping AOSP work/clone `10..`, Samsung Dual Messenger `95`, Huawei App Twin `128`,
     * and Xiaomi/OnePlus `999` untouched). Fail closed even if a build uses generic `MANAGED`
     * flags/types without a real Samsung capture.
     */
    internal fun isExcludedProfileId(userId: Int): Boolean = userId in 150..160

    private val EXCLUDED_PROFILE_NAMES = setOf(
        "secure folder",
        "securefolder",
        "knox",
        "private space",
        "安全文件夹",
        "安全資料夾",
        "보안 폴더",
        "sicherer ordner",
        "dossier sécurisé",
        "carpeta segura",
        "pasta segura",
        "folder aman",
        "セキュリティフォルダ",
        "защищённая папка",
        "защищенная папка",
    )

    internal fun isExcludedProfileName(name: String): Boolean {
        val normalized = name.trim().lowercase(java.util.Locale.ROOT)
        if (normalized.isEmpty()) return false
        return EXCLUDED_PROFILE_NAMES.any { it in normalized }
    }

    /**
     * Evaluates Samsung Secure Folder exclusion fail-closed:
     * - Always excludes known Secure Folder user IDs ([isExcludedProfileId]).
     * - On Samsung devices, trusts `SemPersonaManager.isSecureFolderId` when available,
     *   and fails closed (excludes) for managed/work profiles if reflection fails or returns null
     *   so an unrecognized One UI build never exposes an open Secure Folder as a work profile.
     */
    internal fun shouldExcludeSamsungProfile(
        userId: Int,
        kind: String,
        isSamsungDevice: Boolean,
        reflectionResult: Boolean?,
    ): Boolean {
        if (isExcludedProfileId(userId)) return true
        if (reflectionResult == true) return true
        if (isSamsungDevice && reflectionResult == null && kind == "work") return true
        return false
    }

    @android.annotation.SuppressLint("PrivateApi")
    private fun isSamsungSecureFolder(userId: Int, kind: String): Boolean {
        val isSamsung = android.os.Build.MANUFACTURER.equals("samsung", ignoreCase = true)
        val reflected: Boolean? = if (isSamsung) {
            runCatching {
                Class.forName("com.samsung.android.knox.SemPersonaManager")
                    .getMethod("isSecureFolderId", Int::class.javaPrimitiveType)
                    .invoke(null, userId) as? Boolean
            }.getOrNull()
        } else {
            false
        }
        return shouldExcludeSamsungProfile(userId, kind, isSamsung, reflected)
    }

    internal fun parseOwnedSecondaryProfiles(
        dumpsysUserOutput: String,
        ownerUserId: Int = 0,
        profileParentId: (Int) -> Int? = { null },
    ): List<OwnedProfile> {
        val header = Regex("""UserInfo\{(\d+):([^:]*):([0-9a-fA-F]+)\}""")
        val parentRegex = Regex("""\bparentId=(-?\d+)\b""")
        val typeRegex = Regex("""(?:^|\s)Type:\s*([^\s,]+)""")
        val flagsLineRegex = Regex("""(?:^|\s)Flags:\s*-?\d+\s*\(([^)]*)\)""")
        val stateRegex = Regex("""(?:^|\s)State:\s*([A-Z0-9_]+)""")
        val lines = dumpsysUserOutput.lines()
        val profiles = ArrayList<OwnedProfile>()
        val seen = HashSet<Int>()

        var i = 0
        while (i < lines.size) {
            val line = lines[i]
            val match = header.find(line)
            if (match == null) {
                i++
                continue
            }
            val userId = match.groupValues[1].toIntOrNull()
            val profileName = match.groupValues[2]
            val headerFlags = match.groupValues[3].toIntOrNull(16) ?: 0
            val parentId = parentRegex.find(line)?.groupValues?.get(1)?.toIntOrNull()
            val headerUnusable = line.contains("<removing>") ||
                line.contains("<partial>") ||
                line.contains("<pre-created>")
            val block = ArrayList<String>()
            i++
            while (i < lines.size && header.find(lines[i]) == null) {
                val sub = lines[i]
                if (sub.isNotBlank() && !sub.startsWith("    ")) break
                block += sub
                i++
            }
            if (userId == null || userId == ownerUserId || userId !in 1..MAX_APP_USER || userId in seen) continue
            if (isExcludedProfileId(userId) || isExcludedProfileName(profileName)) continue
            if (headerUnusable || (parentId != null && parentId != ownerUserId)) continue
            if ((headerFlags and (FLAG_GUEST or FLAG_DISABLED or FLAG_QUIET_MODE)) != 0) continue

            val text = block.joinToString("\n")
            val userType = typeRegex.find(text)?.groupValues?.get(1).orEmpty()
            val flagsNames = flagsLineRegex.find(text)?.groupValues?.get(1).orEmpty()
            if (Regex("""\b(GUEST|DISABLED|QUIET_MODE|PRIVATE_PROFILE|SECURE_FOLDER|KNOX|KNOX_WORKSPACE)\b""").containsMatchIn(flagsNames)) continue

            val isClonedProfile = (headerFlags and FLAG_CLONED_PROFILE) != 0 ||
                Regex("""\bCLONED_PROFILE\b""").containsMatchIn(flagsNames)
            val isManagedProfile = userType == "android.os.usertype.profile.MANAGED" ||
                (headerFlags and FLAG_MANAGED_PROFILE) != 0 ||
                Regex("""\bMANAGED_PROFILE\b""").containsMatchIn(flagsNames)
            if ((headerFlags and FLAG_PROFILE) == 0 && !isClonedProfile && !isManagedProfile) continue
            if (isExcludedProfileType(userType) &&
                !(isClonedProfile && userType == "android.os.usertype.full.SECONDARY")
            ) continue

            val state = stateRegex.find(text)?.groupValues?.get(1)
            if (state != "RUNNING_UNLOCKED") continue

            // Older Android releases omit parentId and predate FLAG_PROFILE. For a
            // managed profile, ask UserManager directly when the dump omits its parent.
            if (parentId == null && (!isManagedProfile || profileParentId(userId) != ownerUserId)) continue
            val kind = if (isManagedProfile) "work" else "clone"
            seen += userId
            profiles += OwnedProfile(userId, kind)
        }
        return profiles
    }

    internal fun parseQueryActivitiesPackages(output: String): List<String> =
        Regex("""([A-Za-z][A-Za-z0-9_]*(?:\.[A-Za-z][A-Za-z0-9_]*)+)/[^\s}]+""")
            .findAll(output)
            .map { it.groupValues[1] }
            .distinct()
            .toList()

    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun managedProfileParentId(userId: Int): Int? = runCatching {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, "user") as? android.os.IBinder ?: return@runCatching null
        val manager = Class.forName("android.os.IUserManager\$Stub")
            .getMethod("asInterface", android.os.IBinder::class.java)
            .invoke(null, binder) ?: return@runCatching null
        val parent = Class.forName("android.os.IUserManager")
            .getMethod("getProfileParent", Int::class.javaPrimitiveType)
            .invoke(manager, userId) ?: return@runCatching null
        parent.javaClass.getField("id").getInt(parent)
    }.getOrNull()

    internal fun activeSecondaryProfiles(ownerUserId: Int): List<OwnedProfile> {
        val usersText = runCatching {
            val proc = Runtime.getRuntime().exec(arrayOf("dumpsys", "user"))
            val text = proc.inputStream.bufferedReader().readText()
            proc.waitFor()
            text
        }.getOrDefault("")
        return parseOwnedSecondaryProfiles(usersText, ownerUserId, ::managedProfileParentId)
            .filterNot { isSamsungSecureFolder(it.userId, it.kind) }
    }

    /** What the helper knows of one of the main user's apps for `ALLAPPS` (#762). */
    internal data class ListedApp(
        val pkg: String,
        val label: String,
        val system: Boolean,
        val removed: Boolean,
        val off: Boolean,
        val noLauncher: Boolean,
    )

    /** Apps in an `ALLAPPS` answer, at most (the PC takes 2000). */
    internal const val MAX_ALL_APPS = 2000

    /**
     * One `ALLAPPS` line: `<pkg>\t<marks>\t<label>`, the marks a letter each
     * (`s` came with the phone, `r` removed for the user, `o` turned off, `n`
     * no home screen icon), or `-` for none.
     */
    internal fun allAppLine(app: ListedApp): String {
        val marks = buildString {
            if (app.system) append('s')
            if (app.removed) append('r')
            if (app.off) append('o')
            if (app.noLauncher) append('n')
        }.ifEmpty { "-" }
        val label = app.label.replace('\t', ' ').replace('\n', ' ').replace('\r', ' ').trim().take(100)
        return "${app.pkg}\t$marks\t$label"
    }

    /** Writes an `ALLAPPS` answer: a line for each of the main user's apps ([allAppLine]). */
    internal fun listAllApps(out: java.io.OutputStream) {
        val writer = java.io.OutputStreamWriter(out, Charsets.UTF_8)
        val apps = runCatching { allAppsViaBinder() }.getOrNull() ?: allAppsViaCmd()
        for (app in apps.take(MAX_ALL_APPS)) {
            if (!PACKAGE.matches(app.pkg)) continue
            writer.write(allAppLine(app))
            writer.write("\n")
        }
        writer.flush()
    }

    private const val FLAG_SYSTEM = 0x1
    private const val FLAG_INSTALLED = 0x00800000
    private const val MATCH_DISABLED_COMPONENTS = 0x200
    private const val MATCH_UNINSTALLED_PACKAGES = 0x2000

    /**
     * Every package of user 0 through the package manager's binder, as the
     * shell sees them: uninstalled ones still known to it included, with
     * labels from the shell's own package manager where the APK is there.
     */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun allAppsViaBinder(): List<ListedApp>? {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, "package") as? android.os.IBinder ?: return null
        val ipm = Class.forName("android.content.pm.IPackageManager\$Stub")
            .getMethod("asInterface", android.os.IBinder::class.java)
            .invoke(null, binder) ?: return null
        val method = ipm.javaClass.methods.firstOrNull {
            it.name == "getInstalledPackages" && it.parameterTypes.size == 2
        } ?: return null
        val wanted = MATCH_UNINSTALLED_PACKAGES or MATCH_DISABLED_COMPONENTS
        val flags: Any = if (method.parameterTypes[0] == Long::class.javaPrimitiveType) wanted.toLong() else wanted
        val slice = method.invoke(ipm, flags, 0) ?: return null
        val items = slice.javaClass.getMethod("getList").invoke(slice) as? List<*> ?: return null
        val launchable = launcherPackages()
        val pm = runCatching { ShellContext.get().packageManager }.getOrNull()
        return items.mapNotNull { item ->
            val info = item as? android.content.pm.PackageInfo ?: return@mapNotNull null
            val ai = info.applicationInfo ?: return@mapNotNull null
            val pkg = info.packageName ?: return@mapNotNull null
            val label = if (pm != null) runCatching { ai.loadLabel(pm).toString() }.getOrDefault("") else ""
            ListedApp(
                pkg = pkg,
                label = label.takeIf { it != pkg }.orEmpty(),
                system = (ai.flags and FLAG_SYSTEM) != 0,
                removed = (ai.flags and FLAG_INSTALLED) == 0,
                off = !ai.enabled,
                noLauncher = launchable != null && pkg !in launchable,
            )
        }.takeIf { it.isNotEmpty() }
    }

    /** The packages with a home screen icon for user 0, turned-off ones too; null when it can't be told. */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun launcherPackages(): Set<String>? = runCatching {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, "package") as? android.os.IBinder ?: return@runCatching null
        val ipm = Class.forName("android.content.pm.IPackageManager\$Stub")
            .getMethod("asInterface", android.os.IBinder::class.java)
            .invoke(null, binder) ?: return@runCatching null
        val method = ipm.javaClass.methods.firstOrNull {
            it.name == "queryIntentActivities" && it.parameterTypes.size == 4
        } ?: return@runCatching null
        val flags: Any = if (method.parameterTypes[2] == Long::class.javaPrimitiveType) {
            MATCH_DISABLED_COMPONENTS.toLong()
        } else {
            MATCH_DISABLED_COMPONENTS
        }
        val launcher = android.content.Intent(android.content.Intent.ACTION_MAIN)
            .addCategory(android.content.Intent.CATEGORY_LAUNCHER)
        val slice = method.invoke(ipm, launcher, null, flags, 0) ?: return@runCatching null
        val items = slice.javaClass.getMethod("getList").invoke(slice) as? List<*> ?: return@runCatching null
        items.mapNotNull { (it as? android.content.pm.ResolveInfo)?.activityInfo?.packageName }.toSet()
    }.getOrNull()

    /** The same from `pm list packages`, without labels, where the binder call isn't there. */
    private fun allAppsViaCmd(): List<ListedApp> {
        fun listed(vararg options: String): Set<String> = runCatching {
            val proc = Runtime.getRuntime().exec(arrayOf("pm", "list", "packages", *options, "--user", "0"))
            val text = proc.inputStream.bufferedReader().readText()
            proc.waitFor()
            parsePmPackages(text)
        }.getOrDefault(emptySet())
        val known = listed("-u")
        val installed = listed()
        val system = listed("-s", "-u")
        val off = listed("-d")
        val launchable = launcherPackages()
        return known.sorted().map { pkg ->
            ListedApp(
                pkg = pkg,
                label = "",
                system = pkg in system,
                removed = pkg !in installed,
                off = pkg in off,
                noLauncher = launchable != null && pkg !in launchable,
            )
        }
    }

    /** The packages in `pm list packages` output (`package:<name>` lines). */
    internal fun parsePmPackages(output: String): Set<String> =
        output.lineSequence()
            .map { it.trim() }
            .filter { it.startsWith("package:") }
            .map { it.removePrefix("package:") }
            .filter { PACKAGE.matches(it) }
            .toSet()

    /**
     * Lists `<userId>\t<kind>\t<pkg>\t<label>` lines for launchable apps in owned unlocked
     * secondary profiles. The label is empty where it's the app's own name, which the app
     * knows in its own language: one that's there is a name given to the clone (#1513), or
     * the only name of an app the owner doesn't have.
     */
    internal fun listSecondaryApps(out: java.io.OutputStream, ownerUserId: Int) {
        val allow = HashSet<Pair<Int, String>>()
        val writer = java.io.OutputStreamWriter(out, Charsets.UTF_8)
        val listed = activeSecondaryProfiles(ownerUserId).map { profile ->
            profile to (queryUserAppsViaBinder(profile.userId) ?: querySecondaryUserAppsViaCmd(profile.userId))
        }
        val cloned = listed.flatMapTo(HashSet()) { (_, apps) -> apps.map { it.first } }
        val own = if (cloned.isEmpty()) emptySet() else queryUserAppsViaBinder(ownerUserId, cloned).orEmpty().toSet()
        for ((profile, apps) in listed) {
            val seen = HashSet<String>()
            for ((pkg, label) in apps) {
                if (pkg == PKG || !PACKAGE.matches(pkg) || !seen.add(pkg)) continue
                allow += profile.userId to pkg
                val given = if ((pkg to label) in own) "" else label
                writer.write("${profile.userId}\t${profile.kind}\t$pkg\t$given\n")
            }
        }
        lastSecondaryAppList = SecondaryAppList(ownerUserId, allow)
        writer.flush()
    }

    /** Android user [userId]'s launcher entries as package and name, all or [only] some packages'; null when it can't be read. */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun queryUserAppsViaBinder(userId: Int, only: Set<String>? = null): List<Pair<String, String>>? = runCatching {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, "package") as? android.os.IBinder ?: return@runCatching null
        val ipm = Class.forName("android.content.pm.IPackageManager\$Stub")
            .getMethod("asInterface", android.os.IBinder::class.java)
            .invoke(null, binder) ?: return@runCatching null
        val method = ipm.javaClass.methods.firstOrNull {
            it.name == "queryIntentActivities" && it.parameterTypes.size == 4
        } ?: return@runCatching null
        val flags: Any = if (method.parameterTypes[2] == Long::class.javaPrimitiveType) 0L else 0
        val launcher = android.content.Intent(android.content.Intent.ACTION_MAIN)
            .addCategory(android.content.Intent.CATEGORY_LAUNCHER)
        val slice = method.invoke(ipm, launcher, null, flags, userId) ?: return@runCatching null
        val items = slice.javaClass.getMethod("getList").invoke(slice) as? List<*> ?: return@runCatching null
        val pm = runCatching { ShellContext.get().packageManager }.getOrNull()
        items.mapNotNull { item ->
            val info = item as? android.content.pm.ResolveInfo ?: return@mapNotNull null
            val pkg = info.activityInfo?.packageName ?: return@mapNotNull null
            if (only != null && pkg !in only) return@mapNotNull null
            val label = if (pm != null) {
                runCatching { info.loadLabel(pm).toString() }.getOrDefault("")
            } else {
                ""
            }
            val cleanLabel = label.replace('\t', ' ').replace('\n', ' ').replace('\r', ' ').trim().take(100)
            pkg to cleanLabel
        }
    }.getOrNull()?.takeIf { it.isNotEmpty() }

    private fun querySecondaryUserAppsViaCmd(userId: Int): List<Pair<String, String>> = runCatching {
        val proc = Runtime.getRuntime().exec(
            arrayOf(
                "cmd", "package", "query-activities", "--brief",
                "-a", android.content.Intent.ACTION_MAIN,
                "-c", android.content.Intent.CATEGORY_LAUNCHER,
                "--user", userId.toString(),
            ),
        )
        val text = proc.inputStream.bufferedReader().readText()
        proc.waitFor()
        parseQueryActivitiesPackages(text).map { it to "" }
    }.getOrDefault(emptyList())

    internal val PACKAGE = Regex("[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z][A-Za-z0-9_]*)+")
}
