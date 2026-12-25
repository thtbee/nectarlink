// SPDX-License-Identifier: GPL-3.0-or-later
import java.util.Properties
import javax.inject.Inject

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// The version comes from the workspace (Cargo.toml), like the PC app's.
val appVersion: String = rootProject.file("../Cargo.toml").readLines()
    .first { it.startsWith("version = ") }
    .substringAfter('"').substringBefore('"')
/**
 * Every build must have a larger code than the last one it updates. 1.2.3 → 10203999,
 * and its nightlies 1.2.3-nightly.N → 10203000 + N, between the release before and
 * their own release, so a nightly install moves to the release when it's out.
 */
val appVersionCode: Int = run {
    // A canary (`+canary.<commit>`) is its nightly's code: it installs over that
    // nightly and other canaries, and the next nightly still updates it. One
    // built before the first nightly after a release is nightly 0.
    val plain = appVersion.substringBefore('+')
    val first = if (appVersion.substringAfter('+', "").startsWith("canary.")) 0 else 1
    val (major, minor, patch) = plain.substringBefore('-').split('.').map(String::toInt)
    require(major <= 213 && minor <= 99 && patch <= 99) { "version $appVersion doesn't fit an Android version code" }
    val pre = plain.substringAfter('-', "")
    val build = when {
        pre.isEmpty() -> 999
        pre.startsWith("nightly.") -> pre.removePrefix("nightly.").toInt()
            .also { require(it in first..998) { "nightly number $it must be $first to 998" } }
        else -> error("only releases and nightlies get an Android version code, not $appVersion")
    }
    major * 10_000_000 + minor * 100_000 + patch * 1_000 + build
}

// F-Droid's update checker reads the version from android/app/version.properties, since
// it can't run this file (android/fdroid/app.nectarlink.yml). .github/scripts/set-version.sh
// writes both; a release that says otherwise there stops here, before it's tagged.
if ('-' !in appVersion && '+' !in appVersion) {
    val written = Properties().apply { file("version.properties").reader().use { load(it) } }
    require(written.getProperty("versionName") == appVersion && written.getProperty("versionCode") == appVersionCode.toString()) {
        "android/app/version.properties says ${written.getProperty("versionName")} (${written.getProperty("versionCode")}), " +
            "Cargo.toml $appVersion ($appVersionCode): run .github/scripts/set-version.sh $appVersion"
    }
}

/**
 * The cargo to build the core with: the one on PATH, or else rustup's in
 * ~/.cargo/bin (F-Droid's build server installs Rust there, in a shell Gradle
 * doesn't inherit). `nectarlink.cargo` names another.
 */
val cargoCommand: String = (findProperty("nectarlink.cargo") as String?) ?: run {
    val onPath = System.getenv("PATH").orEmpty().split(File.pathSeparator)
        .any { dir -> File(dir, "cargo").canExecute() || File(dir, "cargo.exe").canExecute() }
    val rustup = File(System.getProperty("user.home"), ".cargo/bin/cargo")
    if (!onPath && rustup.canExecute()) rustup.path else "cargo"
}

/** The ABIs the Rust core is built for (`nectarlink.abis`): devices and the x86_64 emulator by default. */
val rustAbis: List<String> =
    (findProperty("nectarlink.abis") as String?)?.split(",")?.map(String::trim) ?: listOf("arm64-v8a", "x86_64")

/**
 * Whether the Play build keeps Assist on demand and Pause for banking apps
 * (`nectarlink.play.bankingPause`, on by default). Off is the fallback if Play's
 * review objects to them; the other builds always keep them.
 */
val playBankingPause: Boolean = (findProperty("nectarlink.play.bankingPause") as String?)?.toBooleanStrict() ?: true

android {
    namespace = "app.nectarlink.android"
    // 37.1: Compose 1.13 needs it to build against; targetSdk stays 37.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "app.nectarlink"
        minSdk = 26
        targetSdk = 37
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        versionCode = appVersionCode
        versionName = appVersion
        // Only those ABIs go into the APK. JNA, Conscrypt and others bring native
        // libraries for more (x86, mips), which can't run the app without the core.
        ndk { abiFilters += rustAbis }
    }

    // Only the languages the app offers (res/xml/locales_config.xml) go into the APK: a
    // translation still in progress stays out, so a phone in that language never shows
    // it half done (docs/translating.md).
    val offeredLocales = Regex("android:name=\"([^\"]+)\"")
        .findAll(file("src/main/res/xml/locales_config.xml").readText())
        .map { match ->
            val parts = match.groupValues[1].split('-')
            // Android looks for Indonesian's texts under its old code.
            val language = if (parts[0] == "id") "in" else parts[0]
            if (parts.size == 1) language else "$language-r${parts[1]}"
        }
        .toList()
    androidResources {
        localeFilters += offeredLocales
    }

    // Release builds are signed with the project's key when CI provides it
    // (NECTARLINK_KEYSTORE: a .jks file; NECTARLINK_KEYSTORE_PASSWORD).
    // Without it, a local release build is signed with the debug key so it can be
    // installed over a debug build for testing. Never publish such a build: the
    // release workflow refuses to run without the key and verifies the signature.
    val keystore = System.getenv("NECTARLINK_KEYSTORE")?.let(::file)?.takeIf { it.exists() }
    // The Google Play bundle is signed with the upload key Play Console registers
    // (NECTARLINK_PLAY_UPLOAD_KEYSTORE, its password in NECTARLINK_PLAY_UPLOAD_KEYSTORE_PASSWORD,
    // alias `upload`); Play re-signs it with the app's own key (Play App Signing). Without
    // it the bundle is left unsigned, which is what CI builds to look at.
    val playUploadKeystore = System.getenv("NECTARLINK_PLAY_UPLOAD_KEYSTORE")?.let(::file)?.takeIf { it.exists() }
    signingConfigs {
        if (keystore != null) {
            create("release") {
                storeFile = keystore
                storePassword = System.getenv("NECTARLINK_KEYSTORE_PASSWORD")
                keyAlias = "nectarlink"
                keyPassword = System.getenv("NECTARLINK_KEYSTORE_PASSWORD")
            }
        }
        if (playUploadKeystore != null) {
            create("playUpload") {
                storeFile = playUploadKeystore
                storePassword = System.getenv("NECTARLINK_PLAY_UPLOAD_KEYSTORE_PASSWORD")
                keyAlias = "upload"
                keyPassword = System.getenv("NECTARLINK_PLAY_UPLOAD_KEYSTORE_PASSWORD")
            }
        }
    }

    // Three builds of the same app (same ID), told apart by `BuildConfig.STORE`
    // (docs/technical/app-stores.md):
    // - `github`: everything, and it updates itself from GitHub releases. The
    //   default, and what the release workflow publishes.
    // - `play`: for Google Play, without what Play doesn't allow
    //   (src/play/AndroidManifest.xml, `BuildConfig.PLAY`): no self-update, no
    //   installing APKs, no All files access, no donation or GitHub links, and
    //   disclosures before Android's prompts.
    // - `fdroid`: for F-Droid, the GitHub build without its self-updater: F-Droid
    //   builds it from source, signs it and updates it.
    // Signing is per build (a build type's signing config would win over these),
    // so a debug build of any of them is still signed with the debug key.
    flavorDimensions += "store"
    productFlavors {
        create("github") {
            dimension = "store"
            isDefault = true
            buildConfigField("String", "STORE", "\"github\"")
            buildConfigField("boolean", "PLAY", "false")
            buildConfigField("String", "STORE_PAGE", "\"\"")
            buildConfigField("boolean", "SERVICES_ADDON", "true")
            buildConfigField("boolean", "BANKING_PAUSE", "true")
            buildConfigField("boolean", "BANKING_PAUSE_OTHER_ACCESSIBILITY", "true")
            buildConfigField("boolean", "DAILY_COUNT_DEFAULT", "true")
            proguardFiles("proguard-services.pro")
            signingConfig = when {
                providers.gradleProperty("nectarlink.unsigned").orNull == "true" -> null
                keystore != null -> signingConfigs.getByName("release")
                else -> signingConfigs.getByName("debug")
            }
        }
        create("play") {
            dimension = "store"
            buildConfigField("String", "STORE", "\"play\"")
            buildConfigField("boolean", "PLAY", "true")
            buildConfigField("String", "STORE_PAGE", "\"market://details?id=app.nectarlink\"")
            // Nectarlink Services is a separate app: the Play build doesn't look for it.
            buildConfigField("boolean", "SERVICES_ADDON", "false")
            buildConfigField("boolean", "BANKING_PAUSE", playBankingPause.toString())
            buildConfigField("boolean", "BANKING_PAUSE_OTHER_ACCESSIBILITY", "false")
            buildConfigField("boolean", "DAILY_COUNT_DEFAULT", "false")
            signingConfig = if (playUploadKeystore != null) signingConfigs.getByName("playUpload") else null
        }
        create("fdroid") {
            dimension = "store"
            buildConfigField("String", "STORE", "\"fdroid\"")
            buildConfigField("boolean", "PLAY", "false")
            buildConfigField("String", "STORE_PAGE", "\"https://f-droid.org/packages/app.nectarlink/\"")
            buildConfigField("boolean", "SERVICES_ADDON", "true")
            buildConfigField("boolean", "BANKING_PAUSE", "true")
            buildConfigField("boolean", "BANKING_PAUSE_OTHER_ACCESSIBILITY", "true")
            // F-Droid users expect nothing sent unasked: the daily count starts off there.
            buildConfigField("boolean", "DAILY_COUNT_DEFAULT", "false")
            proguardFiles("proguard-services.pro")
            // F-Droid signs what it builds: unsigned unless our own key is there.
            signingConfig = if (keystore != null) signingConfigs.getByName("release") else null
        }
    }
    for (flavor in listOf("github", "fdroid")) {
        sourceSets.getByName(flavor).apply {
            kotlin.srcDir("src/servicesAddon/kotlin")
            aidl.srcDir("src/servicesAddon/aidl")
        }
        sourceSets.getByName("test${flavor.replaceFirstChar { it.uppercase() }}").kotlin.srcDir("src/testServicesAddon/kotlin")
    }
    // Play and F-Droid update the app themselves, so both builds share the
    // update card that shows nothing (src/storeUpdates).
    for (store in listOf("play", "fdroid")) {
        sourceSets.getByName(store).kotlin.srcDir("src/storeUpdates/kotlin")
    }
    // The Play build without Assist on demand and Pause for banking apps
    // (-Pnectarlink.play.bankingPause=false), ready in case Play's review objects
    // to them: its manifest also drops what only they use.
    if (!playBankingPause) {
        sourceSets.getByName("play").manifest.srcFile("src/play/without-banking-pause/AndroidManifest.xml")
    }

    // Play's bundle: every language stays in the base (the in-app language picker
    // switches to any of them).
    bundle {
        language {
            enableSplit = false
        }
    }

    // Google's encrypted list of dependencies is for Play, which reads it from the
    // bundle; F-Droid refuses APKs that carry it, and no APK needs it.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = true
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            // The native symbols go into Play's bundle for its crash reports (APKs are unchanged).
            ndk {
                debugSymbolLevel = "SYMBOL_TABLE"
            }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        resources {
            // Data files of BouncyCastle (from libadb-android) for its post-quantum
            // signatures and certificate path checks, about 1.3 MB. Neither is used,
            // and R8 removes their classes, but not their files.
            excludes += listOf("org/bouncycastle/pqc/**", "org/bouncycastle/x509/**")
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
        aidl = true
    }

    // Robolectric's Compose tests (Settings' navigation, search and its card at the top)
    // render real screens, so they need the app's resources.
    testOptions {
        unitTests {
            isIncludeAndroidResources = true
            // A failing test shows its whole stack trace in CI's log.
            all { test ->
                test.testLogging {
                    events("failed")
                    exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL
                }
            }
        }
    }

}

composeCompiler {
    stabilityConfigurationFiles.add(project.layout.projectDirectory.file("compose_stability.conf"))
}

// ---- The Rust core (nectarlink-ffi) ----
//
// Built with cargo-ndk for the ABIs in `nectarlink.abis` (default: devices
// and the x86_64 emulator), then UniFFI generates the Kotlin bindings from
// the built library. Both are registered as generated sources, so AGP runs
// them when needed. Rust is always built in release: debug builds of the
// core are large and slow.

/** PATH for the tasks that run cargo (an object, so the task classes below can use it). */
object CargoPath {
    /**
     * PATH with the folder of [cargo] first, when it's a full path (rustup's in
     * ~/.cargo/bin, on F-Droid's build server): what cargo starts by name, cargo-ndk,
     * rustc and build scripts, is found there too. Null for a cargo found on PATH.
     */
    fun forCargo(cargo: String): String? =
        File(cargo).takeIf { it.isAbsolute }?.parentFile?.let { it.path + File.pathSeparator + System.getenv("PATH").orEmpty() }
}

/**
 * Builds the Rust core into `<outputDir>/<abi>/libnectarlink_ffi.so`, or copies
 * it from [prebuilt] when it was built before.
 */
abstract class CargoNdkBuild : DefaultTask() {
    @get:Inject abstract val exec: ExecOperations
    @get:Input abstract val cargoBinary: Property<String>
    @get:Input abstract val abis: ListProperty<String>
    @get:Optional @get:InputDirectory @get:PathSensitive(PathSensitivity.RELATIVE) abstract val prebuilt: DirectoryProperty
    @get:InputDirectory @get:PathSensitive(PathSensitivity.RELATIVE) abstract val crates: DirectoryProperty
    @get:InputFile @get:PathSensitive(PathSensitivity.NONE) abstract val lockFile: RegularFileProperty
    @get:Internal abstract val workspace: DirectoryProperty
    @get:Internal abstract val ndk: DirectoryProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun build() {
        if (prebuilt.isPresent) {
            for (abi in abis.get()) {
                val from = prebuilt.get().dir(abi).asFile
                check(from.resolve("libnectarlink_ffi.so").isFile) { "no libnectarlink_ffi.so in $from" }
                from.copyRecursively(outputDir.get().dir(abi).asFile, overwrite = true)
            }
            return
        }
        exec.exec {
            workingDir = workspace.get().asFile
            environment("ANDROID_NDK_HOME", ndk.get().asFile.absolutePath)
            CargoPath.forCargo(cargoBinary.get())?.let { environment("PATH", it) }
            commandLine(
                buildList {
                    addAll(listOf(cargoBinary.get(), "ndk", "--platform", "26", "-o", outputDir.get().asFile.path))
                    abis.get().forEach { addAll(listOf("-t", it)) }
                    addAll(listOf("build", "--profile", "android", "--locked", "-p", "nectarlink-ffi"))
                },
            )
        }
        // Cargo also builds the dependencies that declare a cdylib (iroh, iroh-relay)
        // as shared libraries, and cargo-ndk copies them here. The core links them
        // statically and nothing loads them, so they stay out of the APK.
        outputDir.get().asFile.walk()
            .filter { it.isFile && it.extension == "so" && it.name != "libnectarlink_ffi.so" && it.name != "libc++_shared.so" }
            .forEach { it.delete() }
    }
}

/** Generates the Kotlin bindings from a built core library, or copies them from [prebuilt]. */
abstract class UniffiBindgen : DefaultTask() {
    @get:Inject abstract val exec: ExecOperations
    @get:Input abstract val cargoBinary: Property<String>
    @get:InputFile @get:PathSensitive(PathSensitivity.NONE) abstract val library: RegularFileProperty
    @get:Optional @get:InputDirectory @get:PathSensitive(PathSensitivity.RELATIVE) abstract val prebuilt: DirectoryProperty
    @get:Internal abstract val workspace: DirectoryProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun generate() {
        if (prebuilt.isPresent) {
            val from = prebuilt.get().asFile
            check(from.walk().any { it.extension == "kt" }) { "no Kotlin bindings in $from" }
            from.copyRecursively(outputDir.get().asFile, overwrite = true)
            return
        }
        exec.exec {
            workingDir = workspace.get().asFile
            CargoPath.forCargo(cargoBinary.get())?.let { environment("PATH", it) }
            commandLine(
                cargoBinary.get(), "run", "--quiet", "--locked", "-p", "nectarlink-ffi", "--features", "bindgen",
                "--bin", "uniffi-bindgen", "--", "generate", "--library", library.get().asFile.path,
                "--language", "kotlin", "--no-format", "--out-dir", outputDir.get().asFile.path,
            )
        }
    }
}

// ---- Fonts ----
//
// The shared fonts in `assets/fonts` (with their licenses) are packaged as
// app assets under `fonts/`.

/** Copies the bundled fonts and their licenses into `<outputDir>/fonts`. */
abstract class BundleFonts : DefaultTask() {
    @get:Inject abstract val fs: FileSystemOperations
    @get:InputDirectory @get:PathSensitive(PathSensitivity.RELATIVE) abstract val fonts: DirectoryProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun copy() {
        fs.sync {
            from(fonts) { include("*.ttf", "OFL-*.txt") }
            into(outputDir.dir("fonts"))
        }
    }
}

val workspaceDir: Directory = rootProject.layout.projectDirectory.dir("..")

/**
 * A folder with the core already built (`nectarlink.prebuiltCore`, from the
 * repository's root): `jniLibs/<abi>/libnectarlink_ffi.so` and the bindings in
 * `kotlin/`. CI builds them once for all its Android jobs; without it, and in
 * every published build, Gradle builds them here.
 */
val prebuiltCore: Directory? = (findProperty("nectarlink.prebuiltCore") as String?)?.let { workspaceDir.dir(it) }

androidComponents {
    onVariants { variant ->
        val suffix = variant.name.replaceFirstChar(Char::uppercase)
        val cargo = tasks.register<CargoNdkBuild>("cargoNdkBuild$suffix") {
            description = "Builds the Rust core for Android."
            cargoBinary.set(cargoCommand)
            inputs.files(workspaceDir.file("Cargo.toml"), workspaceDir.file("rust-toolchain.toml"))
                .withPathSensitivity(PathSensitivity.RELATIVE)
            inputs.dir(workspaceDir.dir("third_party/iroh-mdns-address-lookup"))
                .withPathSensitivity(PathSensitivity.RELATIVE)
            inputs.dir(workspaceDir.dir("third_party/swarm-discovery"))
                .withPathSensitivity(PathSensitivity.RELATIVE)
            inputs.dir(workspaceDir.dir("third_party/netwatch"))
                .withPathSensitivity(PathSensitivity.RELATIVE)
            inputs.dir(workspaceDir.dir("third_party/iroh"))
                .withPathSensitivity(PathSensitivity.RELATIVE)
            abis.set(rustAbis)
            if (prebuiltCore != null) prebuilt.set(prebuiltCore.dir("jniLibs"))
            crates.set(workspaceDir.dir("core"))
            lockFile.set(workspaceDir.file("Cargo.lock"))
            workspace.set(workspaceDir)
            ndk.set(androidComponents.sdkComponents.ndkDirectory)
            inputs.file(ndk.file("source.properties")).withPathSensitivity(PathSensitivity.ABSOLUTE)
        }
        val bindgen = tasks.register<UniffiBindgen>("uniffiBindgen$suffix") {
            description = "Generates the Kotlin bindings for the Rust core."
            cargoBinary.set(cargoCommand)
            inputs.files(workspaceDir.file("Cargo.toml"), workspaceDir.file("rust-toolchain.toml"))
                .withPathSensitivity(PathSensitivity.RELATIVE)
            inputs.dir(workspaceDir.dir("third_party/iroh-mdns-address-lookup"))
                .withPathSensitivity(PathSensitivity.RELATIVE)
            inputs.dir(workspaceDir.dir("third_party/swarm-discovery"))
                .withPathSensitivity(PathSensitivity.RELATIVE)
            inputs.dir(workspaceDir.dir("third_party/netwatch"))
                .withPathSensitivity(PathSensitivity.RELATIVE)
            inputs.dir(workspaceDir.dir("third_party/iroh"))
                .withPathSensitivity(PathSensitivity.RELATIVE)
            inputs.file(workspaceDir.file("Cargo.lock")).withPathSensitivity(PathSensitivity.NONE)
            inputs.dir(workspaceDir.dir("core/nectarlink-ffi")).withPathSensitivity(PathSensitivity.RELATIVE)
            if (prebuiltCore != null) prebuilt.set(prebuiltCore.dir("kotlin"))
            library.set(cargo.flatMap { it.outputDir.file("${rustAbis.first()}/libnectarlink_ffi.so") })
            workspace.set(workspaceDir)
        }
        val fonts = tasks.register<BundleFonts>("bundleFonts$suffix") {
            description = "Packages the shared fonts as assets."
            this.fonts.set(workspaceDir.dir("assets/fonts"))
        }
        variant.sources.jniLibs?.addGeneratedSourceDirectory(cargo, CargoNdkBuild::outputDir)
        variant.sources.java?.addGeneratedSourceDirectory(bindgen, UniffiBindgen::outputDir)
        variant.sources.assets?.addGeneratedSourceDirectory(fonts, BundleFonts::outputDir)
    }
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    debugImplementation(libs.compose.ui.tooling)
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel)
    implementation(libs.androidx.lifecycle.service)
    implementation(libs.androidx.lifecycle.process)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.camerax.camera2)
    implementation(libs.camerax.lifecycle)
    implementation(libs.camerax.view)
    implementation(libs.zxing.core)
    // Elevated: the phone's own wireless debugging (pairing and shell).
    implementation(libs.libadb.android)
    implementation(libs.conscrypt.android)
    // Or through Shizuku, when the user picks it (#110).
    implementation(libs.shizuku.api)
    implementation(libs.shizuku.provider)
    // UniFFI's Kotlin bindings call the core through JNA.
    implementation(libs.jna) { artifact { type = "aar" } }
    testImplementation(libs.junit)
    testImplementation(libs.org.json)
    testImplementation(libs.kotlinx.coroutines.test)
    // Compose UI tests that run on the JVM (Robolectric), with the activity they host in.
    testImplementation(platform(libs.compose.bom))
    testImplementation(libs.compose.ui.test.junit4)
    testImplementation(libs.robolectric)
    debugImplementation(libs.compose.ui.test.manifest)
    androidTestImplementation(libs.androidx.test.runner)
}
