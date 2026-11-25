// SPDX-License-Identifier: GPL-3.0-or-later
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

/** The ABIs the Rust core is built for (`nectarlink.abis`): devices and the x86_64 emulator by default. */
val rustAbis: List<String> =
    (findProperty("nectarlink.abis") as String?)?.split(",")?.map(String::trim) ?: listOf("arm64-v8a", "x86_64")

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
            if (parts.size == 1) parts[0] else "${parts[0]}-r${parts[1]}"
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
    signingConfigs {
        if (keystore != null) {
            create("release") {
                storeFile = keystore
                storePassword = System.getenv("NECTARLINK_KEYSTORE_PASSWORD")
                keyAlias = "nectarlink"
                keyPassword = System.getenv("NECTARLINK_KEYSTORE_PASSWORD")
            }
        }
    }

    // Three builds of the same app (same ID):
    // - `github`, everything, updated from GitHub releases;
    // - `play`, for Google Play, without what Play doesn't allow (src/play/AndroidManifest.xml,
    //   BuildConfig.PLAY): no self-update, no installing APKs, no donation links;
    // - `fdroid`, for F-Droid: all features and permissions of `github`, without the
    //   built-in self-updater (F-Droid updates it).
    flavorDimensions += "store"
    productFlavors {
        create("github") {
            dimension = "store"
            isDefault = true
            buildConfigField("boolean", "PLAY", "false")
        }
        create("play") {
            dimension = "store"
            buildConfigField("boolean", "PLAY", "true")
        }
        create("fdroid") {
            dimension = "store"
            buildConfigField("boolean", "PLAY", "false")
        }
    }

    // Omit Google's encrypted Signing Block dependency metadata (required by F-Droid).
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    // Play's bundle: every language stays in the base (the in-app language picker
    // switches to any of them), and the native symbols go with it for Play's crash reports.
    bundle {
        language {
            enableSplit = false
        }
    }

    buildTypes {
        release {
            signingConfig = if (keystore != null) signingConfigs.getByName("release") else signingConfigs.getByName("debug")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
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

/** Builds the Rust core into `<outputDir>/<abi>/libnectarlink_ffi.so`. */
abstract class CargoNdkBuild : DefaultTask() {
    @get:Inject abstract val exec: ExecOperations
    @get:Input abstract val abis: ListProperty<String>
    @get:InputDirectory @get:PathSensitive(PathSensitivity.RELATIVE) abstract val crates: DirectoryProperty
    @get:InputFile @get:PathSensitive(PathSensitivity.NONE) abstract val lockFile: RegularFileProperty
    @get:Internal abstract val workspace: DirectoryProperty
    @get:Internal abstract val ndk: DirectoryProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun build() {
        exec.exec {
            workingDir = workspace.get().asFile
            environment("ANDROID_NDK_HOME", ndk.get().asFile.absolutePath)
            commandLine(
                buildList {
                    addAll(listOf("cargo", "ndk", "--platform", "26", "-o", outputDir.get().asFile.path))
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

/** Generates the Kotlin bindings from a built core library. */
abstract class UniffiBindgen : DefaultTask() {
    @get:Inject abstract val exec: ExecOperations
    @get:InputFile @get:PathSensitive(PathSensitivity.NONE) abstract val library: RegularFileProperty
    @get:Internal abstract val workspace: DirectoryProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun generate() {
        exec.exec {
            workingDir = workspace.get().asFile
            commandLine(
                "cargo", "run", "--quiet", "--locked", "-p", "nectarlink-ffi", "--features", "bindgen",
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

androidComponents {
    onVariants { variant ->
        val suffix = variant.name.replaceFirstChar(Char::uppercase)
        val cargo = tasks.register<CargoNdkBuild>("cargoNdkBuild$suffix") {
            description = "Builds the Rust core for Android."
            abis.set(rustAbis)
            crates.set(workspaceDir.dir("core"))
            lockFile.set(workspaceDir.file("Cargo.lock"))
            workspace.set(workspaceDir)
            ndk.set(androidComponents.sdkComponents.ndkDirectory)
        }
        val bindgen = tasks.register<UniffiBindgen>("uniffiBindgen$suffix") {
            description = "Generates the Kotlin bindings for the Rust core."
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
    implementation(libs.compose.ui.tooling.preview)
    debugImplementation(libs.compose.ui.tooling)
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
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
    androidTestImplementation(libs.androidx.test.runner)
}
