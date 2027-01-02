import javax.inject.Inject

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.compose.compiler)
}

// The shared Rust core lives at the repository root, above android/.
val repoRoot: File = rootProject.projectDir.parentFile
val emulatorAbi = providers.gradleProperty("emulatorAbi").map { it.toBoolean() }.getOrElse(false)
val keystorePath: String? = System.getenv("TETHER_KEYSTORE")?.takeIf { it.isNotBlank() }
val keystorePasswordFile: String? = System.getenv("TETHER_KEYSTORE_PASSWORD_FILE")?.takeIf { it.isNotBlank() }
// CI only: run the instrumented test against the minified release build, the one that
// gets installed. It is then signed with the throwaway debug key.
val testRelease = providers.gradleProperty("testRelease").map { it.toBoolean() }.getOrElse(false)
// A small test of photos with the phone's camera, as an app of its own beside Tether: docs/camera.md.
val photoTrial = providers.gradleProperty("photoTrial").map { it.toBoolean() }.getOrElse(false)

android {
    namespace = "app.tether.phone"
    // Compose 1.13 needs the 37.1 SDK; the app still targets API 37.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    buildToolsVersion = "37.0.0"
    ndkVersion = "29.0.14206865"

    defaultConfig {
        applicationId = "app.tether.phone"
        minSdk = 31
        targetSdk = 37
        versionCode = 30
        versionName = "0.18.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk {
            abiFilters += "arm64-v8a"
            if (emulatorAbi) abiFilters += "x86_64"
        }
    }

    androidResources {
        localeFilters += "en"
    }

    signingConfigs {
        if (keystorePath != null && keystorePasswordFile != null) {
            create("release") {
                val password = File(keystorePasswordFile).readText().trim()
                storeFile = File(keystorePath)
                storePassword = password
                keyAlias = "tether"
                keyPassword = password
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release")
                ?: if (testRelease) signingConfigs.getByName("debug") else null
        }
    }

    if (testRelease) {
        testBuildType = "release"
        // The test APK uses the app's own copies of the libraries, so R8 must leave
        // those in. The rule that matters, for the native library, stays the shipped one.
        buildTypes.getByName("release").proguardFile("proguard-test-release.pro")
        defaultConfig.testProguardFile("proguard-test-apk.pro")
        // The empty activity UI tests draw into, not exported.
        sourceSets.getByName("release").manifest.srcFile("src/debug/AndroidManifest.xml")
    }

    if (photoTrial) {
        buildTypes.getByName("debug").applicationIdSuffix = ".phototest"
        sourceSets.getByName("debug").apply {
            manifest.srcFile("src/trial/AndroidManifest.xml")
            kotlin.directories.add("src/trial/kotlin")
        }
        sourceSets.getByName("test").kotlin.directories.add("src/testTrial/kotlin")
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions {
        unitTests {
            isIncludeAndroidResources = true
            all { test ->
                test.systemProperty("robolectric.graphicsMode", "NATIVE")
                test.systemProperty("roborazzi.test.record", "true")
                test.systemProperty(
                    "tether.shots",
                    providers.gradleProperty("shotDir").getOrElse(layout.buildDirectory.dir("screenshots").get().asFile.path),
                )
                test.maxHeapSize = "2g"
            }
        }
    }

    lint {
        abortOnError = true
        warningsAsErrors = false
        checkDependencies = false
        // Phones only: arm64 is the one ABI that ships (x86_64 is for the CI emulator).
        disable += "ChromeOsAbiSupport"
    }
}

/** Builds libtether_jni.so for each Android ABI with cargo-ndk. The output is never committed. */
abstract class CargoNdkTask @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:Input abstract val abis: ListProperty<String>
    @get:Internal abstract val workspace: DirectoryProperty
    @get:Internal abstract val ndk: DirectoryProperty
    @get:Internal abstract val cargoTarget: DirectoryProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    init {
        // Cargo does its own change detection across the whole workspace.
        outputs.upToDateWhen { false }
    }

    @TaskAction
    fun build() {
        val out = outputDir.get().asFile
        out.deleteRecursively()
        out.mkdirs()
        exec.exec {
            workingDir = workspace.get().asFile
            environment("ANDROID_NDK_HOME", ndk.get().asFile.path)
            val command = mutableListOf("cargo", "ndk", "--platform", "31")
            abis.get().forEach { command += listOf("--target", it) }
            command += listOf("--output-dir", out.path)
            command += listOf("build", "--release", "--locked", "-p", "tether-jni")
            command += listOf("--target-dir", cargoTarget.get().asFile.path)
            commandLine(command)
        }
    }
}

val cargoNdk = tasks.register<CargoNdkTask>("cargoNdk") {
    description = "Build the shared Rust core for Android."
    abis.set(if (emulatorAbi) listOf("arm64-v8a", "x86_64") else listOf("arm64-v8a"))
    workspace.set(repoRoot)
    ndk.set(androidComponents.sdkComponents.ndkDirectory)
    cargoTarget.set(layout.buildDirectory.dir("rust-android"))
    outputDir.set(layout.buildDirectory.dir("generated/rustJniLibs"))
}

androidComponents {
    onVariants { variant ->
        variant.sources.jniLibs?.addGeneratedSourceDirectory(cargoNdk, CargoNdkTask::outputDir)
    }
}

// With -PhostNativeTest=true the unit tests also load the real core built for this
// machine and talk to the pretend PCs (crates/tether-link/examples/fake-pc.rs and, for
// clipboard sync, crates/tether-jni/examples/fake-sync-pc.rs).
if (providers.gradleProperty("hostNativeTest").map { it.toBoolean() }.getOrElse(false)) {
    val hostTarget = layout.buildDirectory.dir("rust-host").get().asFile
    val cargoHost = tasks.register<Exec>("cargoHost") {
        description = "Build the core and the pretend PC for this machine."
        workingDir = repoRoot
        commandLine(
            "cargo", "build", "--locked", "--lib", "--example", "fake-pc", "--example", "fake-sync-pc",
            "-p", "tether-jni", "-p", "tether-link", "--target-dir", hostTarget.path,
        )
    }
    tasks.withType<Test>().configureEach {
        dependsOn(cargoHost)
        systemProperty("java.library.path", File(hostTarget, "debug").path)
        // The Android plugin puts Gradle's own library path before that folder. On Windows this
        // is the PATH, where one stray quote hides every folder after it: ours is given again, alone.
        if (File.separatorChar == '\\') {
            jvmArgumentProviders.add { listOf("-Djava.library.path=${File(hostTarget, "debug").path}") }
        }
        systemProperty("tether.fakePc", File(hostTarget, "debug/examples/fake-pc").path)
        systemProperty("tether.fakeSyncPc", File(hostTarget, "debug/examples/fake-sync-pc").path)
    }
}

dependencies {
    val bom = platform(libs.compose.bom)
    implementation(bom)
    implementation(libs.compose.ui)
    implementation(libs.compose.foundation)
    implementation(libs.compose.material3)
    implementation(libs.activity.compose)
    implementation(libs.core)
    implementation(libs.lifecycle.runtime.compose)
    implementation(libs.camera.camera2)
    implementation(libs.camera.lifecycle)
    implementation(libs.camera.view)
    implementation(libs.coroutines.android)
    implementation(libs.serialization.json)
    implementation(libs.zxing.core)

    debugImplementation(libs.compose.ui.test.manifest)
    if (testRelease) "releaseImplementation"(libs.compose.ui.test.manifest)

    testImplementation(bom)
    testImplementation(libs.junit)
    testImplementation(libs.coroutines.test)
    testImplementation(libs.robolectric)
    testImplementation(libs.roborazzi)
    testImplementation(libs.roborazzi.compose)
    testImplementation(libs.compose.ui.test.junit4)

    androidTestImplementation(bom)
    androidTestImplementation(libs.compose.ui.test.junit4)
    androidTestImplementation(libs.test.runner)
    androidTestImplementation(libs.test.rules)
    androidTestImplementation(libs.test.ext.junit)
}
